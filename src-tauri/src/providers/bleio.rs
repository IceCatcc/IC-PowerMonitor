//! 蓝牙低功耗 GATT 通用访问。
//!
//! 与内置 `ble.gatt` 的区别：那边只读标准 Battery Service，这里能访问任意
//! service / characteristic，供脚本适配器读取厂商私有协议。
//!
//! 刻意与 `bluetooth.rs` 保持独立实现 —— 内置 BLE 读数是最稳的一条路径，
//! 不希望脚本侧改动牵连到它。
//!
//! 全部是**无状态**调用：每次操作重新 `FromIdAsync`。BLE 设备对象是 COM 对象，
//! 存进全局表会破坏 `Send` 约束；而轮询间隔 10 秒，重开一次的成本可以接受。

use windows::core::{GUID, HSTRING};
use windows::Devices::Bluetooth::BluetoothLEDevice;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCommunicationStatus, GattDeviceService,
};
use windows::Storage::Streams::{DataReader, DataWriter};

use crate::model::{RawDevice, Transport};

/// 已连接的 BLE 设备，可直接交给脚本。
pub fn enumerate() -> Vec<RawDevice> {
    super::bluetooth::enumerate_connected()
        .into_iter()
        .map(|mut d| {
            d.transport = Transport::BluetoothLe;
            d
        })
        .collect()
}

/// 枚举该设备的全部 GATT 服务 UUID。
pub fn list_services(address: &str) -> Option<Vec<String>> {
    let ble = open(address)?;
    let result = ble.GetGattServicesAsync().ok()?.get().ok()?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = result.Services().ok()?;
    let count = list.Size().ok()?;

    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(s) = list.GetAt(i) {
            if let Ok(u) = s.Uuid() {
                out.push(uuid_to_string(&u));
            }
        }
    }
    let _ = ble.Close();
    Some(out)
}

/// 枚举某个服务下的全部特征值 UUID。
pub fn list_characteristics(address: &str, service: &str) -> Option<Vec<String>> {
    let service_uuid = parse_uuid(service)?;
    let ble = open(address)?;
    let svc = find_service(&ble, service_uuid)?;

    let result = svc.GetCharacteristicsAsync().ok()?.get().ok()?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = result.Characteristics().ok()?;
    let count = list.Size().ok()?;

    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(c) = list.GetAt(i) {
            if let Ok(u) = c.Uuid() {
                out.push(uuid_to_string(&u));
            }
        }
    }
    let _ = ble.Close();
    Some(out)
}

/// 读一个特征值，返回原始字节。
pub fn read(address: &str, service: &str, characteristic: &str) -> Option<Vec<u8>> {
    let service_uuid = parse_uuid(service)?;
    let chr_uuid = parse_uuid(characteristic)?;

    let ble = open(address)?;
    let svc = find_service(&ble, service_uuid)?;
    let ch = find_characteristic(&svc, chr_uuid)?;

    let read = ch.ReadValueAsync().ok()?.get().ok()?;
    if read.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buffer = read.Value().ok()?;
    let len = buffer.Length().ok()? as usize;
    if len == 0 || len > 512 {
        return None;
    }

    let reader = DataReader::FromBuffer(&buffer).ok()?;
    let mut out = vec![0u8; len];
    reader.ReadBytes(&mut out).ok()?;

    let _ = ble.Close();
    Some(out)
}

/// 写一个特征值。部分设备必须先写命令才开始汇报电量。
pub fn write(address: &str, service: &str, characteristic: &str, data: &[u8]) -> bool {
    let (Some(service_uuid), Some(chr_uuid)) = (parse_uuid(service), parse_uuid(characteristic))
    else {
        return false;
    };

    let Some(ble) = open(address) else {
        return false;
    };
    let Some(svc) = find_service(&ble, service_uuid) else {
        return false;
    };
    let Some(ch) = find_characteristic(&svc, chr_uuid) else {
        return false;
    };

    let Ok(writer) = DataWriter::new() else {
        return false;
    };
    if writer.WriteBytes(data).is_err() {
        return false;
    }
    let Ok(buffer) = writer.DetachBuffer() else {
        return false;
    };

    let ok = ch
        .WriteValueAsync(&buffer)
        .ok()
        .and_then(|op| op.get().ok())
        .map(|s| s == GattCommunicationStatus::Success)
        .unwrap_or(false);

    let _ = ble.Close();
    ok
}

// ---------------- 内部 ----------------

fn open(address: &str) -> Option<BluetoothLEDevice> {
    if address.is_empty() {
        return None;
    }
    BluetoothLEDevice::FromIdAsync(&HSTRING::from(address))
        .ok()?
        .get()
        .ok()
}

fn find_service(ble: &BluetoothLEDevice, uuid: GUID) -> Option<GattDeviceService> {
    let services = ble.GetGattServicesForUuidAsync(uuid).ok()?.get().ok()?;
    if services.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = services.Services().ok()?;
    if list.Size().ok()? == 0 {
        return None;
    }
    list.GetAt(0).ok()
}

fn find_characteristic(
    service: &GattDeviceService,
    uuid: GUID,
) -> Option<windows::Devices::Bluetooth::GenericAttributeProfile::GattCharacteristic> {
    let chars = service
        .GetCharacteristicsForUuidAsync(uuid)
        .ok()?
        .get()
        .ok()?;
    if chars.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = chars.Characteristics().ok()?;
    if list.Size().ok()? == 0 {
        return None;
    }
    list.GetAt(0).ok()
}

/// 支持 `180f`、`0000180f`、完整 36 字符三种写法。
fn parse_uuid(s: &str) -> Option<GUID> {
    let clean: String = s
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .chars()
        .filter(|c| *c != '-')
        .collect();

    // 蓝牙基址：00000000-0000-1000-8000-00805f9b34fb
    let full = match clean.len() {
        4 => format!("0000{clean}00001000800000805f9b34fb"),
        8 => format!("{clean}00001000800000805f9b34fb"),
        32 => clean,
        _ => return None,
    };

    let n = u128::from_str_radix(&full, 16).ok()?;
    Some(GUID::from_u128(n))
}

/// 标准蓝牙基址的 UUID 压缩成 4 位短形式，输出更易读。
fn uuid_to_string(g: &GUID) -> String {
    let n = g.to_u128();
    let full = format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (n >> 96) as u32,
        ((n >> 80) & 0xFFFF) as u16,
        ((n >> 64) & 0xFFFF) as u16,
        ((n >> 48) & 0xFFFF) as u16,
        (n & 0xFFFF_FFFF_FFFF) as u64
    );

    if full.starts_with("0000") && full.ends_with("-0000-1000-8000-00805f9b34fb") {
        return full[4..8].to_string();
    }
    full
}

/// 常见 UUID 的可读名，便于 `--ble` 输出和排障。
pub fn uuid_hint(s: &str) -> Option<&'static str> {
    let key = s
        .trim_start_matches("0000")
        .split('-')
        .next()
        .unwrap_or("")
        .to_lowercase();
    Some(match key.as_str() {
        "180f" => "Battery Service",
        "2a19" => "Battery Level",
        "180a" => "Device Information",
        "1800" => "Generic Access",
        "1801" => "Generic Attribute",
        "1812" => "HID over GATT",
        "2a4a" => "HID Information",
        "2a4b" => "HID Report Map",
        "2a4c" => "HID Control Point",
        "2a4d" => "HID Report",
        "fe2c" => "厂商私有服务",
        _ => return None,
    })
}
