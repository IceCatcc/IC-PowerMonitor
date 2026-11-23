//! ATK / VXE / VGN 无线外设适配器。
//!
//! 协议来自公开逆向结果（MIT）：
//! - <https://github.com/Fan4Metal/ATK_tray>
//! - <https://github.com/yszyszysz233/2.4G-battery-viewer>
//! - Linux `hid-pulsar` 驱动
//!
//! 走厂商私有 HID 通道（Report ID 0x08，17 字节 in/out）：
//! ```text
//! 发送 08 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 4A   (cmd=0x03 STATUS)
//! 回复 08 03 00 00 00 01 00 35 84 DA ...                    B6
//!              可用↑     ↑电量53  ↑电压 0x84DA
//! ```
//! 校验和 = `0x55 - sum(bytes[0..16])`。设备休眠时读不到回复，需用户动一下鼠标。

use std::collections::HashMap;
use std::sync::LazyLock;
use std::ffi::c_void;
use std::time::Duration;

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, DeviceKind, RawDevice, Transport};

/// 本适配器认领的厂商（ATK=373B，VXE/VGN=3554）
const VENDOR_IDS: [u16; 2] = [0x373B, 0x3554];

const REPORT_ID: u8 = 0x08;
/// nordic52（0xFF02，17 字节）：读电量命令
const CMD52_BATTERY: u8 = 0x04;
/// nordic54（0xFF05，64 字节帧，关键字段在前 8 字节，可用 17 字节短发）
const CMD54_READ: u8 = 0x72;
const SUB54_BATTERY: u8 = 0x07;
/// 充电状态查询（应答 `[7]` 非 0 表示在充）
const SUB54_CHARGING: u8 = 0x0F;
/// 键盘厂商通道（QMK 风格的 33 字节 raw HID）
const KBD_USAGE_PAGE: u16 = 0xFF60;
/// 键盘读电量：应答 `[4]` 就是百分比（84% → 0x54）
const KBD_CMD_BATTERY: u8 = 0x24;
/// 键盘读链路状态：应答 `[6]`=1 表示 2.4G、0 表示插线
const KBD_CMD_STATUS: u8 = 0x26;

/// 读过一次后记下真实链路，下次 enumerate 直接用（键为 vid:pid）。
/// 设备休眠时读不到，缓存可避免界面在「有线/2.4G」之间来回跳。
static LINK_HINT: LazyLock<parking_lot::Mutex<HashMap<u32, Transport>>> =
    LazyLock::new(|| parking_lot::Mutex::new(HashMap::new()));

fn hint_key(vid: u16, pid: u16) -> u32 {
    ((vid as u32) << 16) | pid as u32
}

pub struct AtkProvider;

impl AtkProvider {
    pub fn new() -> Self {
        Self
    }
}

impl BatteryProvider for AtkProvider {
    fn id(&self) -> &'static str {
        "atk.hid"
    }

    fn display_name(&self) -> &'static str {
        "ATK / VXE 私有协议"
    }

    fn priority(&self) -> u16 {
        300
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        #[cfg(windows)]
        {
            imp::enumerate()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// ATK/VXE 设备一旦认领，就不再让通用 HID 协议重试，
    /// 避免每次轮询多一次 open/read（设备睡眠时尤其明显）。
    fn claims(&self, dev: &RawDevice) -> bool {
        matches!(dev.vendor_id, Some(0x373B) | Some(0x3554))
    }

    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo> {
        #[cfg(windows)]
        {
            imp::read_battery(dev)
        }
        #[cfg(not(windows))]
        {
            let _ = dev;
            None
        }
    }
}

#[cfg(windows)]
pub mod imp {
    use super::*;

    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetPreparsedData, HidD_GetProductString,
        HidP_GetCaps, GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, HANDLE, ERROR_IO_PENDING, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

    struct Endpoint {
        path: String,
        vid: u16,
        pid: u16,
        product: String,
        in_len: u16,
        out_len: u16,
        usage_page: u16,
        usage: u16,
    }

    pub fn enumerate() -> Vec<RawDevice> {
        let endpoints = collect();

        // 有线鼠标的产品名往往不含 "mouse"（如 "VXE R1SE+"），
        // 用同 PID 下 Generic Desktop 的 top usage 判定更可靠。
        let mut kind_by_pid: HashMap<u16, DeviceKind> = HashMap::new();
        // 先定键盘：键盘固件通常同时导出 mouse/consumer collection，不能被抢判成鼠标
        for ep in &endpoints {
            if ep.usage_page == 0x01 && ep.usage == 0x06 {
                kind_by_pid.insert(ep.pid, DeviceKind::Keyboard);
            }
        }
        for ep in &endpoints {
            if ep.usage_page != 0x01 {
                continue;
            }
            match ep.usage {
                0x02 => {
                    kind_by_pid.entry(ep.pid).or_insert(DeviceKind::Mouse);
                }
                0x05 => {
                    kind_by_pid.entry(ep.pid).or_insert(DeviceKind::Gamepad);
                }
                _ => {}
            }
        }

        let mut out: Vec<RawDevice> = Vec::new();

        for ep in endpoints.iter().filter(|e| is_protocol_endpoint(e)) {
            // 同一 PID 的多个接口合并成一台设备，优先用 17 字节通道（鼠标）
            if let Some(existing) = out.iter_mut().find(|d| {
                d.vendor_id == Some(ep.vid) && d.product_id == Some(ep.pid)
            }) {
                // 只保留最适合读电量的那条通道：17B 鼠标 > 键盘 raw HID > 其它
                if channel_rank(ep) < channel_rank_by_len(&existing.address, &endpoints) {
                    existing.address = ep.path.clone();
                }
                continue;
            }

            let mut dev = RawDevice::new(
                format!("atk:{:04x}:{:04x}", ep.vid, ep.pid),
                if ep.product.is_empty() {
                    format!("ATK 设备 {:04X}:{:04X}", ep.vid, ep.pid)
                } else {
                    ep.product.clone()
                },
                ep.path.clone(),
            );
            dev.vendor_id = Some(ep.vid);
            dev.product_id = Some(ep.pid);
            dev.vendor = Some(if ep.vid == 0x373B { "ATK" } else { "VXE" }.to_string());
            dev.model = Some(ep.product.clone());
            let lower = ep.product.to_lowercase();
            let is_receiver = lower.contains("dongle")
                || lower.contains("receiver")
                || lower.contains("2.4g")
                || lower.contains("nano");
            dev.kind = kind_by_pid
                .get(&ep.pid)
                .copied()
                .unwrap_or_else(|| classify_kind(&ep.product));

            // 连接方式：接收器名 → 2.4G；键盘（自带 raw HID 通道）默认也是无线，
            // 除非读到过它是插线的。鼠标本体有直连设备时才在下面判为有线。
            dev.transport = if is_receiver {
                Transport::Wireless2g4
            } else if let Some(t) = LINK_HINT.lock().get(&hint_key(ep.vid, ep.pid)) {
                *t
            } else if dev.kind == DeviceKind::Keyboard {
                Transport::Wireless2g4
            } else {
                Transport::Usb
            };
            out.push(dev);
        }

        // 有线连接时鼠标本体与接收器会同时枚举出来，隐藏掉多余的接收器。
        // 注意只看"鼠标类"直连设备，否则键盘插线会把鼠标接收器一起删掉。
        let has_wired_mouse = out
            .iter()
            .any(|d| d.kind == DeviceKind::Mouse && d.transport == Transport::Usb);
        if has_wired_mouse {
            out.retain(|d| !(d.transport == Transport::Wireless2g4 && d.kind == DeviceKind::Mouse));
        }

        out
    }

    /// 数值越小越优先：17 字节 → 键盘 raw HID → 64/65 字节。
    fn channel_rank(ep: &Endpoint) -> u8 {
        if ep.out_len == 17 {
            0
        } else if ep.usage_page == KBD_USAGE_PAGE {
            1
        } else if ep.out_len >= 64 {
            2
        } else {
            9
        }
    }

    fn channel_rank_by_len(address: &str, all: &[Endpoint]) -> u8 {
        all.iter()
            .find(|e| e.path == address)
            .map(channel_rank)
            .unwrap_or(9)
    }

    fn is_protocol_endpoint(ep: &Endpoint) -> bool {
        // 私有通道：17 字节（鼠标）或 65 字节（键盘），必须可写
        if ep.out_len < 17 {
            return false;
        }
        matches!(ep.vid, 0x373B | 0x3554)
    }

    fn classify_kind(product: &str) -> DeviceKind {
        let p = product.to_lowercase();
        let has = |keys: &[&str]| keys.iter().any(|k| p.contains(k));

        // 键盘先判，避免型号里的 "a9" 之类误命中
        if has(&[
            "keyboard", "a98", "a87", "a75", "yogo", "rs8", "rs7", "rs6", "v75", "edge",
        ]) {
            return DeviceKind::Keyboard;
        }
        // 有线鼠标的产品名常常只有型号（如 "VXE R1SE+"），按系列名兜底
        if has(&[
            "mouse", "dongle", "receiver", "r1", "r2", "z1", "f1", "a9", "x1", "u2", "mad",
            "dragonfly", "zero",
        ]) {
            return DeviceKind::Mouse;
        }
        if has(&["headset", "headphone", "earphone"]) {
            return DeviceKind::Headset;
        }
        DeviceKind::Other
    }

    pub fn read_battery(dev: &RawDevice) -> Option<BatteryInfo> {
        if dev.address.is_empty() {
            return None;
        }
        let handle = open_hid(&dev.address)?;
        let usage_page = unsafe { read_usage_page(handle) };
        let result = unsafe {
            match usage_page {
                // 新芯片（Nordic 54L15 / BITMOUSE）
                0xFF05 => read_nordic54(handle),
                // 旧芯片（Nordic nRF52840）
                0xFF02 => read_nordic52(handle, dev),
                // 键盘 raw HID 通道
                KBD_USAGE_PAGE => read_keyboard(handle, dev),
                // 未知：两条都试
                _ => read_nordic52(handle, dev).or_else(|| read_nordic54(handle)),
            }
        };
        unsafe {
            let _ = CloseHandle(handle);
        }

        let (level, voltage, charging) = result?;
        let mut info = BatteryInfo::now(Some(level), "atk.hid");
        info.voltage_mv = voltage;
        info.charging = charging;
        Some(info)
    }

    /// 记下真实链路，供下一轮 enumerate 使用。
    fn note_link(dev: &RawDevice, t: Transport) {
        if let (Some(vid), Some(pid)) = (dev.vendor_id, dev.product_id) {
            LINK_HINT.lock().insert(hint_key(vid, pid), t);
        }
    }

    /// 键盘（0xFF60，33 字节 raw HID）：
    /// - `0x24` → `[4]` 电量百分比，`[5]` 充电位（1=充电中）
    /// - `0x26` → `[6]` 链路（1=2.4G / 0=插线）
    unsafe fn read_keyboard(
        handle: HANDLE,
        dev: &RawDevice,
    ) -> Option<(u8, Option<u16>, Option<bool>)> {
        let reply = unsafe { query_keyboard(handle, KBD_CMD_BATTERY) }?;
        let level = reply[4];
        if level > 100 {
            return None;
        }
        // 实测：插上充电线后 [5] 由 0 变 1，同时电量开始回升
        let charging = reply.get(5).map(|b| *b != 0);
        if let Some(status) = unsafe { query_keyboard(handle, KBD_CMD_STATUS) } {
            // [6]：1 = 2.4G 链路，0 = 插线
            note_link(
                dev,
                if status[6] == 1 {
                    Transport::Wireless2g4
                } else {
                    Transport::Usb
                },
            );
        }

        Some((level, None, charging))
    }

    /// 发一条键盘命令，返回应答报文（前 4 字节为命令回显）。
    unsafe fn query_keyboard(handle: HANDLE, cmd: u8) -> Option<Vec<u8>> {
        let mut report = vec![0u8; 33];
        report[1] = 0x02;
        report[2] = 0x96;
        report[3] = cmd;

        // 清掉上一次残留（只取一帧，避免把按键报文读光）
        let _ = unsafe { read_report(handle, 33, 20) };
        if !unsafe { write_report(handle, &report) } {
            return None;
        }
        std::thread::sleep(Duration::from_millis(40));

        let deadline = std::time::Instant::now() + Duration::from_millis(600);
        while std::time::Instant::now() < deadline {
            let Some(res) = (unsafe { read_report(handle, 33, 180) }) else {
                continue;
            };
            if res.len() < 5 || res[1] != 0x02 || res[2] != 0x96 || res[3] != cmd {
                continue;
            }
            return Some(res);
        }
        None
    }

    unsafe fn read_usage_page(handle: HANDLE) -> u16 {
        unsafe {
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(handle, &mut pp).as_bool() {
                return 0;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(pp, &mut caps)
                == windows::Win32::Devices::HumanInterfaceDevice::HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(pp);
            if ok {
                caps.UsagePage
            } else {
                0
            }
        }
    }

    /// nordic52（0xFF02）：`08 04 … 49`，应答校验和 sum%256==0x55，
    /// 电量 `[6]`，电压 `[8..9]`（大端 mV）。
    unsafe fn read_nordic52(
        handle: HANDLE,
        dev: &RawDevice,
    ) -> Option<(u8, Option<u16>, Option<bool>)> {
        // 设备刚唤醒时第一包容易丢，先原地重试一次，再走握手流程
        for _ in 0..2 {
            if let Some(r) = unsafe { query52(handle, dev) } {
                return Some(r);
            }
            std::thread::sleep(Duration::from_millis(90));
        }
        // 还不行就按网页驱动的顺序补一次握手再重试：
        // 0x10 → 0x12 → 0x03 → 0x04
        for cmd in [0x10u8, 0x12, 0x03] {
            let mut pkt = [0u8; 17];
            pkt[0] = REPORT_ID;
            pkt[1] = cmd;
            pkt[16] = (0x55u32.wrapping_sub(REPORT_ID as u32 + cmd as u32) & 0xff) as u8;
            let _ = unsafe { write_report(handle, &pkt) };
            std::thread::sleep(Duration::from_millis(50));
            let _ = unsafe { read_report(handle, 17, 60) };
        }
        unsafe { query52(handle, dev) }
    }

    /// 发一次 `08 04`，等应答并解析。
    unsafe fn query52(handle: HANDLE, dev: &RawDevice) -> Option<(u8, Option<u16>, Option<bool>)> {
        let mut pkt = [0u8; 17];
        pkt[0] = REPORT_ID;
        pkt[1] = CMD52_BATTERY;
        pkt[16] = (0x55u32.wrapping_sub(REPORT_ID as u32 + CMD52_BATTERY as u32) & 0xff) as u8;

        if !unsafe { write_report(handle, &pkt) } {
            return None;
        }
        std::thread::sleep(Duration::from_millis(60));

        let deadline = std::time::Instant::now() + Duration::from_millis(900);
        while std::time::Instant::now() < deadline {
            let Some(res) = (unsafe { read_report(handle, 17, 150) }) else {
                continue;
            };
            if res.len() != 17 || res[0] != REPORT_ID || res[1] != CMD52_BATTERY {
                continue;
            }
            let sum: u32 = res.iter().map(|b| *b as u32).sum();
            if sum % 256 != 0x55 {
                continue;
            }
            let level = res[6];
            if level > 100 {
                continue;
            }
            let mv = (((res[8] as u32) << 8) | res[9] as u32) as u16;
            let voltage = (100..=4400).contains(&(mv as u32)).then_some(mv);
            // [7] 是链路标志：非 0 = 插线，0 = 2.4G。顺带当作充电态。
            note_link(
                dev,
                if res[7] != 0 {
                    Transport::Usb
                } else {
                    Transport::Wireless2g4
                },
            );
            return Some((level, voltage, Some(res[7] != 0)));
        }
        None
    }

    /// nordic54（0xFF05）：64 字节帧，关键字段在前 8 字节，17 字节短发足够。
    /// 应答 `[2]`=status（0=正常，1/2=睡眠/忙），`[5]`=子命令回显，`[6]`=电量。
    unsafe fn read_nordic54(handle: HANDLE) -> Option<(u8, Option<u16>, Option<bool>)> {
        // 电量：[6]=cmdLen，[7]=百分比（0 表示硬件睡眠）
        let level = unsafe { query54(handle, SUB54_BATTERY) }?;
        if level == 0 {
            return None;
        }
        // 充电：[7] 非 0 表示在充
        let charging = unsafe { query54(handle, SUB54_CHARGING) }.map(|v| v != 0);
        Some((level, None, charging))
    }

    /// 发一条 BITMOUSE 子命令并取应答 `[7]`。
    unsafe fn query54(handle: HANDLE, sub: u8) -> Option<u8> {
        let mut pkt = [0u8; 17];
        pkt[0] = REPORT_ID;
        pkt[2] = CMD54_READ;
        pkt[3] = 0x02;
        pkt[5] = 0x01;
        pkt[6] = sub;
        pkt[7] = 0x01;
        pkt[1] = (pkt[2..].iter().map(|b| *b as u32).sum::<u32>() & 0xff) as u8;

        if !unsafe { write_report(handle, &pkt) } {
            return None;
        }
        std::thread::sleep(Duration::from_millis(60));

        let deadline = std::time::Instant::now() + Duration::from_millis(700);
        while std::time::Instant::now() < deadline {
            let Some(res) = (unsafe { read_report(handle, 17, 150) }) else {
                continue;
            };
            if res.len() < 8 || res[0] != REPORT_ID {
                continue;
            }
            // 0x73 是异步推送，跳过
            if res[1] == 0x73 || res[5] != sub {
                continue;
            }
            // 非 0 = 睡眠/忙
            if res[2] != 0 {
                return None;
            }
            return Some(res[7]);
        }
        None
    }

    // ---------- 设备枚举 ----------

    fn collect() -> Vec<Endpoint> {
        let mut out = Vec::new();
        unsafe {
            let Ok(hdev) = SetupDiGetClassDevsW(
                Some(&GUID_DEVINTERFACE_HID),
                PCWSTR::null(),
                windows::Win32::Foundation::HWND(std::ptr::null_mut()),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            ) else {
                return out;
            };

            let mut index = 0u32;
            loop {
                let mut did = SP_DEVICE_INTERFACE_DATA {
                    cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInterfaces(hdev, None, &GUID_DEVINTERFACE_HID, index, &mut did)
                    .is_err()
                {
                    break;
                }
                index += 1;

                let Some(path) = interface_path(hdev, &did) else {
                    continue;
                };
                if let Some(mut ep) = inspect(&path) {
                    ep.path = path;
                    out.push(ep);
                }
            }
            let _ =
                windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiDestroyDeviceInfoList(
                    hdev,
                );
        }
        out
    }

    unsafe fn interface_path(
        hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
        did: &SP_DEVICE_INTERFACE_DATA,
    ) -> Option<String> {
        let mut required = 0u32;
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(hdev, did, None, 0, Some(&mut required), None)
        };
        if required == 0 {
            return None;
        }
        let mut buf = vec![0u8; required as usize + 16];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe {
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        }
        let mut devinfo = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                hdev,
                did,
                Some(detail),
                required,
                Some(&mut required),
                Some(&mut devinfo),
            )
            .ok()?;
        }
        let ptr = unsafe { (*detail).DevicePath.as_ptr() };
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
            }
        }
        Some(String::from_utf16_lossy(unsafe {
            std::slice::from_raw_parts(ptr, len)
        }))
    }

    fn inspect(path: &str) -> Option<Endpoint> {
        let handle = open_hid(path)?;
        let mut ep = Endpoint {
            path: path.to_string(),
            vid: 0,
            pid: 0,
            product: String::new(),
            in_len: 0,
            out_len: 0,
            usage_page: 0,
            usage: 0,
        };

        unsafe {
            let mut attrs = HIDD_ATTRIBUTES {
                Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                ..Default::default()
            };
            if HidD_GetAttributes(handle, &mut attrs).as_bool() {
                ep.vid = attrs.VendorID;
                ep.pid = attrs.ProductID;
            }
            if !VENDOR_IDS.contains(&ep.vid) {
                let _ = CloseHandle(handle);
                return None;
            }

            let mut name = [0u16; 256];
            if HidD_GetProductString(handle, name.as_mut_ptr() as *mut c_void, 512).as_bool() {
                let end = name.iter().position(|c| *c == 0).unwrap_or(0);
                ep.product = String::from_utf16_lossy(&name[..end]).trim().to_string();
            }

            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut pp).as_bool() {
                let mut caps = HIDP_CAPS::default();
                if HidP_GetCaps(pp, &mut caps)
                    == windows::Win32::Devices::HumanInterfaceDevice::HIDP_STATUS_SUCCESS
                {
                    ep.in_len = caps.InputReportByteLength;
                    ep.out_len = caps.OutputReportByteLength;
                    ep.usage_page = caps.UsagePage;
                    ep.usage = caps.Usage;
                }
                let _ = HidD_FreePreparsedData(pp);
            }
            let _ = CloseHandle(handle);
        }

        Some(ep)
    }

    // ---------- 原始 HID IO ----------

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn open_hid(path: &str) -> Option<HANDLE> {
        let w = wide(path);
        unsafe {
            let h = CreateFileW(
                PCWSTR(w.as_ptr()),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED),
                HANDLE(std::ptr::null_mut()),
            );
            match h {
                Ok(h) if !h.is_invalid() => Some(h),
                _ => None,
            }
        }
    }

    pub unsafe fn write_report(handle: HANDLE, buf: &[u8]) -> bool {
        unsafe {
            let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
                return false;
            };
            let mut ov = OVERLAPPED::default();
            ov.hEvent = ev;

            let mut written = 0u32;
            let ok = WriteFile(handle, Some(buf), Some(&mut written), Some(&mut ov)).is_ok();
            let mut done = ok;
            if !ok && GetLastError() == ERROR_IO_PENDING {
                if WaitForSingleObject(ev, 500) == WAIT_OBJECT_0 {
                    done = GetOverlappedResult(handle, &ov, &mut written, false).is_ok();
                } else {
                    // 取消并等待完成，避免 CloseHandle 时仍有未决 IO
                    let _ = CancelIoEx(handle, Some(&ov));
                    let _ = GetOverlappedResult(handle, &ov, &mut written, true);
                }
            }
            let _ = CloseHandle(ev);
            done
        }
    }

    pub unsafe fn read_report(handle: HANDLE, len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
        unsafe {
            let mut buf = vec![0u8; len];
            let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
                return None;
            };
            let mut ov = OVERLAPPED::default();
            ov.hEvent = ev;

            let mut read = 0u32;
            let mut ok = ReadFile(handle, Some(&mut buf), Some(&mut read), Some(&mut ov)).is_ok();
            if !ok && GetLastError() == ERROR_IO_PENDING {
                if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                    ok = GetOverlappedResult(handle, &ov, &mut read, false).is_ok();
                } else {
                    // 关键：超时后取消未决读，否则 8K 接收器会被拖慢、鼠标卡顿
                    let _ = CancelIoEx(handle, Some(&ov));
                    let _ = GetOverlappedResult(handle, &ov, &mut read, true);
                    ok = false;
                }
            }
            let _ = CloseHandle(ev);

            if ok && read > 0 {
                buf.truncate(read as usize);
                Some(buf)
            } else {
                None
            }
        }
    }

    /// 某些设备在休眠时会返回全 0，这里保留以便将来做重试策略。
    #[allow(dead_code)]
    fn is_idle(resp: &[u8]) -> bool {
        resp.iter().all(|b| *b == 0)
    }

    #[allow(dead_code)]
    fn pause() {
        std::thread::sleep(Duration::from_millis(60));
    }
}
