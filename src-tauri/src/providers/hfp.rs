//! 经典蓝牙（BR/EDR）耳机电量：读 Windows 设备属性，不碰任何协议。
//!
//! 经典蓝牙耳机没有 BLE Battery Service，但 Windows 的 HFP 栈收到耳机的
//! `AT+IPHONEACCEV` 广播后，会把电量写进设备属性节点 —— 这正是
//! 「设置 → 蓝牙和设备」显示的那个百分比。读该属性即与系统显示天然一致。
//!
//! 属性集 `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}`（Windows 蓝牙设备属性）：
//!   pid 2 = 电量百分比（Byte，0-100）
//!   pid 7 = 最后更新时间（FileTime）
//!
//! 节点定位：InstanceId 以 `BTHENUM\{0000111E-...}` 开头的是 HFP AG
//! （bthhfenum 驱动），每个经典蓝牙耳机恰好一个。只要系统能显示电量，
//! 这里就一定能读到；系统都不知道的，读不到也如实返回 None。

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, DeviceKind, RawDevice, Transport};

pub struct HfpProvider;

impl HfpProvider {
    pub fn new() -> Self {
        Self
    }
}

impl BatteryProvider for HfpProvider {
    fn id(&self) -> &'static str {
        "bt.hfp"
    }

    fn display_name(&self) -> &'static str {
        "经典蓝牙电量（HFP）"
    }

    fn priority(&self) -> u16 {
        650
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

    fn claims(&self, dev: &RawDevice) -> bool {
        // 只认领自己枚举出来的 HFP AG 节点，其他来源（BLE / HID）不碰
        dev.address
            .to_uppercase()
            .starts_with(imp::HFP_AG_PREFIX)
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
mod imp {
    use super::*;
    use std::mem::size_of;

    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiCreateDeviceInfoList, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW,
        SetupDiGetDevicePropertyW, SetupDiOpenDeviceInfoW, DIGCF_PRESENT, HDEVINFO,
        SP_DEVINFO_DATA, SPDRP_FRIENDLYNAME,
    };
    use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROPKEY, DEVPROPTYPE};
    use windows::Win32::Foundation::HWND;

    pub const HFP_AG_PREFIX: &str = r"BTHENUM\{0000111E-0000-1000-8000-00805F9B34FB}";

    /// Windows 蓝牙设备属性集（电量 / 最后更新时间都在这里）
    const BT_PROP_FMTID: GUID = GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5);
    const BT_PID_BATTERY: u32 = 2;

    /// System 设备类（HFP AG 节点的 Class）
    const GUID_DEVCLASS_SYSTEM: GUID =
        GUID::from_u128(0x4D36E97D_E325_11CE_BFC1_08002BE10318);

    pub fn enumerate() -> Vec<RawDevice> {
        let mut out = Vec::new();

        let Ok(hdev) = (unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVCLASS_SYSTEM),
                PCWSTR::null(),
                HWND(std::ptr::null_mut()),
                DIGCF_PRESENT,
            )
        }) else {
            return out;
        };

        unsafe {
            let mut index = 0u32;
            loop {
                let mut did = SP_DEVINFO_DATA {
                    cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInfo(hdev, index, &mut did).is_err() {
                    break;
                }
                index += 1;

                let Some(instance_id) = instance_id(hdev, &did) else {
                    continue;
                };
                if !instance_id
                    .to_uppercase()
                    .starts_with(&HFP_AG_PREFIX.to_uppercase())
                {
                    continue;
                }

                // 读不到电量就不上报 —— 界面不该出现一条一直 "--" 的幽灵设备
                if battery_property(hdev, &did).is_none() {
                    continue;
                }

                let raw_name =
                    friendly_name(hdev, &did).unwrap_or_else(|| "蓝牙耳机".to_string());
                let name = display_name_of(&raw_name);

                let mut dev = RawDevice::new(
                    format!("hfp:{:08x}", fnv1a(&instance_id)),
                    name,
                    instance_id.clone(),
                );
                dev.kind = DeviceKind::Headset;
                dev.transport = Transport::Bluetooth;
                dev.model = Some(raw_name);
                out.push(dev);
            }

            let _ = SetupDiDestroyDeviceInfoList(hdev);
        }

        out
    }

    pub fn read_battery(dev: &RawDevice) -> Option<BatteryInfo> {
        if dev.address.is_empty() {
            return None;
        }

        let list = unsafe {
            SetupDiCreateDeviceInfoList(
                Some(&GUID_DEVCLASS_SYSTEM),
                HWND(std::ptr::null_mut()),
            )
            .ok()?
        };

        let level = unsafe {
            let wide: Vec<u16> =
                dev.address.encode_utf16().chain(std::iter::once(0)).collect();
            let mut did = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            SetupDiOpenDeviceInfoW(
                list,
                PCWSTR(wide.as_ptr()),
                HWND(std::ptr::null_mut()),
                0,
                Some(&mut did),
            )
            .ok()?;
            battery_property(list, &did)
        };

        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(list);
        }

        level.map(|lv| BatteryInfo::now(Some(lv), "bt.hfp"))
    }

    unsafe fn battery_property(hdev: HDEVINFO, did: &SP_DEVINFO_DATA) -> Option<u8> {
        let key = DEVPROPKEY {
            fmtid: BT_PROP_FMTID,
            pid: BT_PID_BATTERY,
        };
        let mut ptype = DEVPROPTYPE(0);
        let mut buf = [0u8; 4];

        unsafe {
            SetupDiGetDevicePropertyW(
                hdev,
                did,
                &key,
                &mut ptype,
                Some(&mut buf),
                None,
                0,
            )
            .ok()?;
        }

        if ptype != DEVPROP_TYPE_BYTE {
            return None;
        }
        let val = buf[0];
        if val > 100 {
            return None;
        }
        Some(val)
    }

    unsafe fn instance_id(hdev: HDEVINFO, did: &SP_DEVINFO_DATA) -> Option<String> {
        unsafe {
            let mut len = 0u32;
            let _ = SetupDiGetDeviceInstanceIdW(hdev, did, None, Some(&mut len));
            if len == 0 {
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            SetupDiGetDeviceInstanceIdW(hdev, did, Some(&mut buf), Some(&mut len)).ok()?;
            let end = buf
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(len as usize)
                .min(len as usize);
            Some(String::from_utf16_lossy(&buf[..end]))
        }
    }

    unsafe fn friendly_name(hdev: HDEVINFO, did: &SP_DEVINFO_DATA) -> Option<String> {
        unsafe {
            let mut len = 0u32;
            let _ = SetupDiGetDeviceRegistryPropertyW(
                hdev,
                did,
                SPDRP_FRIENDLYNAME,
                None,
                None,
                Some(&mut len),
            );
            if len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            SetupDiGetDeviceRegistryPropertyW(
                hdev,
                did,
                SPDRP_FRIENDLYNAME,
                None,
                Some(&mut buf),
                Some(&mut len),
            )
            .ok()?;

            let wide: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
            Some(String::from_utf16_lossy(&wide[..end]))
        }
    }

    /// "IceCat Clip 2 Hands-Free AG" → "IceCat Clip 2"
    fn display_name_of(raw: &str) -> String {
        let trimmed = raw
            .trim_end_matches("Hands-Free AG")
            .trim_end_matches("Hands-Free")
            .trim();
        if trimmed.is_empty() {
            raw.to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn fnv1a(s: &str) -> u32 {
        let mut hash: u32 = 0x811c9dc5;
        for b in s.as_bytes() {
            hash ^= *b as u32;
            hash = hash.wrapping_mul(0x01000193);
        }
        hash
    }
}
