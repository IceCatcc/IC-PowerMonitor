//! HID 协议调试台：手动下发任意报文并查看原始响应。
//!
//! 用于逆向厂商私有协议（多步查询、中继转发等场景）。
//! 只做原始收发，不做任何协议解释。

use std::ffi::c_void;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HidEndpoint {
    pub path: String,
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub in_len: u16,
    pub out_len: u16,
    pub feature_len: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct DebugExchange {
    pub request: Vec<u8>,
    pub responses: Vec<Vec<u8>>,
    pub error: Option<String>,
}

/// 列出系统里所有 HID collection（不过滤厂商），供调试台选择。
#[tauri::command]
pub fn hid_endpoints() -> Vec<HidEndpoint> {
    #[cfg(windows)]
    {
        imp::list()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 按顺序下发多条报文，每条之后收集最多 `max_frames` 个响应。
#[tauri::command]
pub fn hid_exchange(
    path: String,
    frames: Vec<String>,
    read_len: u64,
    timeout_ms: u64,
    gap_ms: u64,
    max_frames: u64,
) -> Vec<DebugExchange> {
    #[cfg(windows)]
    {
        imp::exchange(&path, &frames, read_len, timeout_ms, gap_ms, max_frames)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, frames, read_len, timeout_ms, gap_ms, max_frames);
        Vec::new()
    }
}

/// 把 `08 04 00 …` 解析成字节。
fn parse_hex(text: &str) -> Option<Vec<u8>> {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_ascii_hexdigit() { c } else { ' ' })
        .collect();
    let mut out = Vec::new();
    for token in cleaned.split_whitespace() {
        if token.len() > 2 {
            // 支持 "0804" 这种连写
            let bytes: Vec<&str> = token
                .as_bytes()
                .chunks(2)
                .map(|c| std::str::from_utf8(c).unwrap_or(""))
                .collect();
            for b in bytes {
                match u8::from_str_radix(b, 16) {
                    Ok(v) => out.push(v),
                    Err(_) => return None,
                }
            }
        } else {
            match u8::from_str_radix(token, 16) {
                Ok(v) => out.push(v),
                Err(_) => return None,
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[cfg(windows)]
mod imp {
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
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Devices::HumanInterfaceDevice::HIDP_STATUS_SUCCESS;

    use crate::providers::atk::imp as hidio;

    pub fn list() -> Vec<HidEndpoint> {
        let mut out = Vec::new();
        for path in enumerate_paths() {
            if let Some(ep) = inspect(&path) {
                out.push(ep);
            }
        }
        out
    }

    pub fn exchange(
        path: &str,
        frames: &[String],
        read_len: u64,
        timeout_ms: u64,
        gap_ms: u64,
        max_frames: u64,
    ) -> Vec<DebugExchange> {
        let mut results = Vec::new();
        let Some(handle) = hidio::open_hid(path) else {
            return frames
                .iter()
                .map(|f| DebugExchange {
                    request: parse_hex(f).unwrap_or_default(),
                    responses: Vec::new(),
                    error: Some("打不开设备".into()),
                })
                .collect();
        };

        for frame in frames {
            let Some(bytes) = parse_hex(frame) else {
                results.push(DebugExchange {
                    request: Vec::new(),
                    responses: Vec::new(),
                    error: Some("报文格式错误".into()),
                });
                continue;
            };

            let mut responses = Vec::new();
            let written = unsafe { hidio::write_report(handle, &bytes) };
            if !written {
                results.push(DebugExchange {
                    request: bytes,
                    responses,
                    error: Some("写入失败（长度或 report id 不匹配）".into()),
                });
                continue;
            }

            std::thread::sleep(std::time::Duration::from_millis(gap_ms.max(10)));
            let len = read_len.max(8) as usize;
            for _ in 0..max_frames.max(1) {
                match unsafe { hidio::read_report(handle, len, timeout_ms as u32) } {
                    Some(r) => responses.push(r),
                    None => break,
                }
            }

            results.push(DebugExchange {
                request: bytes,
                responses,
                error: None,
            });
        }

        unsafe {
            let _ = CloseHandle(handle);
        }
        results
    }

    fn enumerate_paths() -> Vec<String> {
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
                if let Some(p) = interface_path(hdev, &did) {
                    out.push(p);
                }
            }
            let _ = windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiDestroyDeviceInfoList(hdev);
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

    fn inspect(path: &str) -> Option<HidEndpoint> {
        let handle = hidio::open_hid(path)?;
        let mut ep = HidEndpoint {
            path: path.to_string(),
            name: String::new(),
            vid: 0,
            pid: 0,
            usage_page: 0,
            usage: 0,
            in_len: 0,
            out_len: 0,
            feature_len: 0,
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

            let mut name = [0u16; 256];
            if HidD_GetProductString(handle, name.as_mut_ptr() as *mut c_void, 512).as_bool() {
                let end = name.iter().position(|c| *c == 0).unwrap_or(0);
                ep.name = String::from_utf16_lossy(&name[..end]).trim().to_string();
            }

            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut pp).as_bool() {
                let mut caps = HIDP_CAPS::default();
                if HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS {
                    ep.usage_page = caps.UsagePage;
                    ep.usage = caps.Usage;
                    ep.in_len = caps.InputReportByteLength;
                    ep.out_len = caps.OutputReportByteLength;
                    ep.feature_len = caps.FeatureReportByteLength;
                }
                let _ = HidD_FreePreparsedData(pp);
            }
            let _ = CloseHandle(handle);
        }

        Some(ep)
    }
}
