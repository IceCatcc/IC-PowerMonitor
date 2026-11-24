//! 蓝牙低功耗（BLE）电量：标准 GATT Battery Service (0x180F) / Battery Level (0x2A19)。
//!
//! 覆盖绝大多数现代无线外设（键盘 / 鼠标 / 耳机）。经典蓝牙（非 BLE）暂无标准
//! 电池通道，后续可通过厂商适配器补齐。

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{GUID, HSTRING};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCommunicationStatus, GattServiceUuids,
};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Storage::Streams::DataReader;

use crate::core::{BatteryProvider, classify};
use crate::model::{BatteryInfo, RawDevice, Transport};

const BATTERY_LEVEL_UUID: GUID = GUID::from_u128(0x0000_2a19_0000_1000_8000_00805f9b34fb);

pub struct BluetoothProvider {
    cache: Mutex<Option<(Instant, Vec<RawDevice>)>>,
}

impl BluetoothProvider {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }
}

impl BatteryProvider for BluetoothProvider {
    fn id(&self) -> &'static str {
        "ble.gatt"
    }

    fn display_name(&self) -> &'static str {
        "蓝牙 BLE 电量"
    }

    fn priority(&self) -> u16 {
        700
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        // 枚举需要走 WinRT 且较慢，缓存 60s；设备上下线由其他来源补足。
        if let Ok(guard) = self.cache.lock() {
            if let Some((at, list)) = guard.as_ref() {
                if at.elapsed() < Duration::from_secs(60) {
                    return list.clone();
                }
            }
        }

        let list = enumerate_connected();
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some((Instant::now(), list.clone()));
        }
        list
    }

    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo> {
        if dev.address.is_empty() {
            return None;
        }
        let ble = BluetoothLEDevice::FromIdAsync(&HSTRING::from(&dev.address))
            .ok()?
            .get()
            .ok()?;
        let result = read_level(&ble);
        let _ = ble.Close();
        result
    }
}

pub(crate) fn enumerate_connected() -> Vec<RawDevice> {
    let mut out = Vec::new();

    let Ok(selector) =
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)
    else {
        return out;
    };
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
        return out;
    };
    let Ok(infos) = op.get() else { return out };

    let count = infos.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(info) = infos.GetAt(i) else { continue };

        let name = info
            .Name()
            .map(|s| s.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();
        let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
        if name.is_empty() || id.is_empty() {
            continue;
        }

        let mut dev = RawDevice::new(format!("ble:{:08x}", fnv1a(&id)), name.clone(), id);
        dev.transport = Transport::BluetoothLe;
        dev.kind = classify(&name, None, None);
        dev.model = Some(name);
        out.push(dev);
    }
    out
}

fn read_level(ble: &BluetoothLEDevice) -> Option<BatteryInfo> {
    let service_uuid = GattServiceUuids::Battery().ok()?;

    let services = ble.GetGattServicesForUuidAsync(service_uuid).ok()?.get().ok()?;
    if services.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let list = services.Services().ok()?;
    if list.Size().ok()? == 0 {
        return None;
    }
    let service = list.GetAt(0).ok()?;

    let chars = service
        .GetCharacteristicsForUuidAsync(BATTERY_LEVEL_UUID)
        .ok()?
        .get()
        .ok()?;
    if chars.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let char_list = chars.Characteristics().ok()?;
    if char_list.Size().ok()? == 0 {
        return None;
    }
    let characteristic = char_list.GetAt(0).ok()?;

    let read = characteristic.ReadValueAsync().ok()?.get().ok()?;
    if read.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buffer = read.Value().ok()?;
    let reader = DataReader::FromBuffer(&buffer).ok()?;
    let level = reader.ReadByte().ok()?;

    Some(BatteryInfo::now(Some(level.min(100)), "ble.gatt"))
}

fn fnv1a(s: &str) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for b in s.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}
