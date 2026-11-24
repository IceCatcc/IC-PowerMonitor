//! 电量采集内核。
//!
//! 分层：
//!   Provider（发现 + 读取） -> Registry（按优先级仲裁） -> Monitor（轮询 + 变更推送）
//!
//! 新增品牌/型号支持 = 新增一个 `BatteryProvider` 实现并在 `providers::all()` 注册，
//! 内核与前端均无需改动。

pub mod monitor;
pub mod registry;

use crate::model::{BatteryInfo, DeviceCapability, DeviceKind, RawDevice, Transport};

/// 一个电量数据来源（通用协议或品牌私有协议）。
pub trait BatteryProvider: Send + Sync {
    /// 稳定唯一 id，如 `hid.generic` / `logitech.hidpp`。
    fn id(&self) -> &'static str;

    /// 人类可读名称，UI 中展示。
    fn display_name(&self) -> &'static str;

    /// 越小越先尝试。品牌私有协议应小于通用协议，以便"抢走"自家设备。
    fn priority(&self) -> u16 {
        500
    }

    /// 枚举本 provider 视野内的设备。必须快速、无副作用（Monitor 会周期性调用）。
    fn enumerate(&self) -> Vec<RawDevice> {
        Vec::new()
    }

    /// 读取某个设备的电量。返回 None 表示不支持或本次读取失败。
    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo>;

    /// 声明是否"拥有"该设备（品牌适配器用于拦截同厂商设备，避免被通用协议误读）。
    fn claims(&self, _dev: &RawDevice) -> bool {
        false
    }

    /// 声明该设备支持哪些可配置项（DPI、回报率等）。
    /// UI 据此动态生成右键设置面板；返回空表示暂无可配置项。
    fn capabilities(&self, _dev: &RawDevice) -> Vec<DeviceCapability> {
        Vec::new()
    }

    /// 用户修改某个能力值时调用。适配器尚未实现下发时返回 false，
    /// 值仍会持久化，等协议打通后由适配器接管。
    fn apply_capability(&self, _dev: &RawDevice, _cap: &str, _value: f64) -> bool {
        false
    }
}

/// 从产品名/用法页归一化设备大类。
pub(crate) fn classify(name: &str, usage_page: Option<u16>, usage: Option<u16>) -> DeviceKind {
    let n = name.to_lowercase();
    let has = |k: &[&str]| k.iter().any(|s| n.contains(s));

    if has(&["mouse", "鼠标"]) {
        return DeviceKind::Mouse;
    }
    if has(&["keyboard", "键盘"]) {
        return DeviceKind::Keyboard;
    }
    if has(&[
        "headset", "headphone", "earphone", "earbud", "audio", "耳机", "speaker", "音箱",
    ]) {
        return DeviceKind::Headset;
    }
    if has(&["gamepad", "controller", "joystick", "手柄"]) {
        return DeviceKind::Gamepad;
    }

    // HID Usage Page 0x01 (Generic Desktop) 的用法值
    if usage_page == Some(0x01) {
        match usage {
            Some(0x02) => return DeviceKind::Mouse,
            Some(0x06) => return DeviceKind::Keyboard,
            Some(0x05) => return DeviceKind::Gamepad,
            _ => {}
        }
    }
    DeviceKind::Other
}

/// 由 VID/PID 猜传输方式：蓝牙设备通常走 BTHENUM/BTHLE 路径。
pub(crate) fn transport_from_path(path: &str) -> Transport {
    let p = path.to_uppercase();
    if p.contains("BTHLE") {
        Transport::BluetoothLe
    } else if p.contains("BTHENUM") {
        Transport::Bluetooth
    } else if p.contains("USB") {
        Transport::Usb
    } else {
        Transport::Unknown
    }
}
