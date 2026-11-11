//! 核心数据模型：与前端交换的稳定契约，也是各 Provider 之间的公共语言。

use serde::{Deserialize, Serialize};

/// 设备大类，用于前端图标与默认排序。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Speaker,
    Pen,
    Other,
}

impl Default for DeviceKind {
    fn default() -> Self {
        DeviceKind::Other
    }
}

/// 连接方式。适配器可据此选择通道（HID / GATT / 厂商私有）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transport {
    Usb,
    Bluetooth,
    BluetoothLe,
    Wireless2g4,
    Unknown,
}

impl Default for Transport {
    fn default() -> Self {
        Transport::Unknown
    }
}

impl Transport {
    pub fn label(&self) -> &'static str {
        match self {
            Transport::Usb => "USB",
            Transport::Bluetooth => "Bluetooth",
            Transport::BluetoothLe => "BLE",
            Transport::Wireless2g4 => "2.4G",
            Transport::Unknown => "未知",
        }
    }
}

/// 一次电量读数。字段全为 Option：不同协议能拿到的粒度不同。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatteryInfo {
    /// 0-100。拿不到百分比但能拿到电压时可为 None。
    pub level: Option<u8>,
    pub charging: Option<bool>,
    pub voltage_mv: Option<u16>,
    /// unix 毫秒
    pub updated_at: i64,
    /// 产出该读数的 provider id，便于 UI 标注来源与排障。
    pub source: String,
}

impl BatteryInfo {
    pub fn now(level: Option<u8>, source: impl Into<String>) -> Self {
        Self {
            level,
            charging: None,
            voltage_mv: None,
            updated_at: now_ms(),
            source: source.into(),
        }
    }
}

/// 对一个外设的完整快照，前端直接消费。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// 稳定标识：跨轮询不变，用于托盘配置持久化。
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub transport: Transport,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub online: bool,
    pub battery: Option<BatteryInfo>,
    /// 当前接管该设备的 provider id
    pub provider: String,
}

/// Provider 枚举出的原始设备，尚未附带电量。
#[derive(Debug, Clone)]
pub struct RawDevice {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub transport: Transport,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    /// OS 侧寻址信息：HID 设备接口路径 / 蓝牙地址等。
    pub address: String,
}

impl RawDevice {
    pub fn new(id: impl Into<String>, name: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: DeviceKind::Other,
            transport: Transport::Unknown,
            vendor_id: None,
            product_id: None,
            vendor: None,
            model: None,
            address: address.into(),
        }
    }
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
