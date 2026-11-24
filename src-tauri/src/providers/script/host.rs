//! 脚本可用的宿主 API。
//!
//! 设计原则：只暴露「打开 HID 通道 + 读写字��� + 睡眠」，不给文件、网络、进程、
//! 注册表等任何能力。脚本跑不通最多读不到电量，无法把机器搞坏。
//!
//! 句柄以整数 id 形式交给脚本，真实 `HANDLE` 留在宿主侧的表里 ——
//! `HANDLE` 不是 `Send`，放进 Rhai 的 `Dynamic` 会破坏 `sync` 模式的约束。

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::LazyLock;

use parking_lot::Mutex;
use rhai::{Array, Dynamic, Engine};

use crate::model::Transport;

/// 真实句柄持有者。`HANDLE` 本身不实现 `Send`，但句柄表只在同一轮轮询线程里
/// 读写，加锁即可保证不会跨线程同时使用。
struct RawHandle(windows::Win32::Foundation::HANDLE);
unsafe impl Send for RawHandle {}

static HANDLES: LazyLock<Mutex<HashMap<i64, RawHandle>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// 设备链路提示：脚本读到真实链路后记下来，供 `enumerate` 决定 transport。
/// 键为 `(vid << 16) | pid`。
static LINK_HINTS: LazyLock<Mutex<HashMap<u32, Transport>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn hint_key(vid: u16, pid: u16) -> u32 {
    ((vid as u32) << 16) | pid as u32
}

/// 查上一轮读到的链路。
pub fn link_hint(vid: u16, pid: u16) -> Option<Transport> {
    LINK_HINTS.lock().get(&hint_key(vid, pid)).copied()
}

/// 每轮读取前清空句柄表：脚本中途报错会漏掉 `hid_close`，不能让它累积。
pub fn reset_handles() {
    HANDLES.lock().clear();
}

fn get_handle(id: i64) -> Option<windows::Win32::Foundation::HANDLE> {
    HANDLES.lock().get(&id).map(|h| h.0)
}

fn to_bytes(arr: Array) -> Vec<u8> {
    arr.into_iter()
        .map(|d| d.as_int().unwrap_or(0) as u8)
        .collect()
}

fn to_array(bytes: Vec<u8>) -> Array {
    bytes.into_iter().map(|b| Dynamic::from(b as i64)).collect()
}

/// 把宿主能力注册进脚本引擎。
pub fn register(engine: &mut Engine) {
    engine.register_fn("hid_open", |path: &str| -> i64 {
        if path.is_empty() {
            return 0;
        }
        let Some(h) = crate::providers::hidio::open(path) else {
            return 0;
        };
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        HANDLES.lock().insert(id, RawHandle(h));
        id
    });

    engine.register_fn("hid_close", |id: i64| {
        // 表里的 RawHandle 被丢弃时由 Drop 关闭句柄
        HANDLES.lock().remove(&id);
    });

    engine.register_fn("hid_write", |id: i64, data: Array| -> bool {
        let Some(h) = get_handle(id) else {
            return false;
        };
        crate::providers::hidio::write(h, &to_bytes(data))
    });

    engine.register_fn("hid_read", |id: i64, len: i64, timeout_ms: i64| -> Array {
        let Some(h) = get_handle(id) else {
            return Array::new();
        };
        let n = len.clamp(1, 4096) as usize;
        let t = timeout_ms.clamp(0, 5000) as u32;
        match crate::providers::hidio::read(h, n, t) {
            Some(v) => to_array(v),
            None => Array::new(),
        }
    });

    engine.register_fn("hid_sleep", |ms: i64| {
        std::thread::sleep(std::time::Duration::from_millis(ms.clamp(0, 3000) as u64));
    });

    engine.register_fn("hid_note_link", |vid: i64, pid: i64, kind: &str| {
        let t = match kind {
            "usb" => Transport::Usb,
            "2.4g" => Transport::Wireless2g4,
            "bluetooth" => Transport::Bluetooth,
            "ble" => Transport::BluetoothLe,
            _ => return,
        };
        LINK_HINTS
            .lock()
            .insert(hint_key((vid & 0xFFFF) as u16, (pid & 0xFFFF) as u16), t);
    });

    // ---------- 蓝牙 GATT ----------
    // 无状态调用：每次重新打开设备。BLE 设备对象是 COM 对象，
    // 放进全局表会破坏 Send 约束；轮询间隔 10 秒，重开一次可以接受。

    engine.register_fn("ble_services", |address: &str| -> Array {
        match crate::providers::bleio::list_services(address) {
            Some(v) => v.into_iter().map(Dynamic::from).collect(),
            None => Array::new(),
        }
    });

    engine.register_fn("ble_chars", |address: &str, service: &str| -> Array {
        match crate::providers::bleio::list_characteristics(address, service) {
            Some(v) => v.into_iter().map(Dynamic::from).collect(),
            None => Array::new(),
        }
    });

    engine.register_fn(
        "ble_read",
        |address: &str, service: &str, characteristic: &str| -> Array {
            match crate::providers::bleio::read(address, service, characteristic) {
                Some(v) => to_array(v),
                None => Array::new(),
            }
        },
    );

    engine.register_fn(
        "ble_write",
        |address: &str, service: &str, characteristic: &str, data: Array| -> bool {
            crate::providers::bleio::write(address, service, characteristic, &to_bytes(data))
        },
    );
}

impl Drop for RawHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            crate::providers::hidio::close(self.0);
        }
    }
}
