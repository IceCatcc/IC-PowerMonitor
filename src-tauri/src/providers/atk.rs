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

use std::ffi::c_void;
use std::time::Duration;

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, DeviceKind, RawDevice, Transport};

/// 本适配器认领的厂商（ATK=373B，VXE/VGN=3554）
const VENDOR_IDS: [u16; 2] = [0x373B, 0x3554];

const REPORT_ID: u8 = 0x08;
/// 读电量命令（OpenMouse `Report8`）
const CMD_BATTERY: u8 = 0x04;
/// 回复里"设备可用"标志
const STATUS_AVAILABLE_OFFSET: usize = 5;
/// 回复里电量百分比
const STATUS_LEVEL_OFFSET: usize = 7;
/// 回复里电压（大端，单位 0.1mV）
const STATUS_VOLTAGE_OFFSET: usize = 8;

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
    use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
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
    }

    pub fn enumerate() -> Vec<RawDevice> {
        let endpoints = collect();
        let mut out: Vec<RawDevice> = Vec::new();

        for ep in endpoints.iter().filter(|e| is_protocol_endpoint(e)) {
            // 同一 PID 的多个接口合并成一台设备，优先用 17 字节通道（鼠标）
            if let Some(existing) = out.iter_mut().find(|d| {
                d.vendor_id == Some(ep.vid) && d.product_id == Some(ep.pid)
            }) {
                if ep.out_len == 17 {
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
            dev.transport = Transport::Wireless2g4;
            dev.kind = classify_kind(&ep.product);
            out.push(dev);
        }

        out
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
        if p.contains("keyboard") || p.contains("a98") || p.contains("a87") {
            DeviceKind::Keyboard
        } else if p.contains("mouse") || p.contains("dongle") {
            DeviceKind::Mouse
        } else if p.contains("headset") || p.contains("headphone") {
            DeviceKind::Headset
        } else {
            DeviceKind::Other
        }
    }

    pub fn read_battery(dev: &RawDevice) -> Option<BatteryInfo> {
        if dev.address.is_empty() {
            return None;
        }
        let handle = open_hid(&dev.address)?;
        let out_len = unsafe { output_report_len(handle) }.unwrap_or(17);
        let result = unsafe { read_status(handle, out_len) };
        unsafe {
            let _ = CloseHandle(handle);
        }

        let (level, voltage) = result?;
        let mut info = BatteryInfo::now(Some(level), "atk.hid");
        info.voltage_mv = voltage;
        info.charging = None;
        Some(info)
    }

    /// 取该接口的 output report 长度（含 report id）。
    unsafe fn output_report_len(handle: HANDLE) -> Option<usize> {
        unsafe {
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(handle, &mut pp).as_bool() {
                return None;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(pp, &mut caps)
                == windows::Win32::Devices::HumanInterfaceDevice::HIDP_STATUS_SUCCESS;
            let _ = HidD_FreePreparsedData(pp);
            (ok && caps.OutputReportByteLength > 0).then_some(caps.OutputReportByteLength as usize)
        }
    }

    /// 发 STATUS 命令，解析电量与电压。
    ///
    /// - 17 字节通道（鼠标接收器）：`[5]` 可用位、`[7]` 电量、`[8..10]` 电压
    /// - 65 字节通道（键盘）：命令无回显，只回固定状态包，`[4]` 为电量
    unsafe fn read_status(handle: HANDLE, len: usize) -> Option<(u8, Option<u16>)> {
        let is_keyboard = len >= 65;
        let mut report = vec![0u8; len];
        report[0] = REPORT_ID;
        report[1] = CMD_BATTERY;
        let sum = report[..len - 1].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        report[len - 1] = 0x55u8.wrapping_sub(sum);

        if !unsafe { write_report(handle, &report) } {
            return None;
        }

        let resp = unsafe { read_report(handle, len, 600) }?;

        if is_keyboard {
            // 键盘只回固定状态包，电量字段尚未证实，宁可不报
            return None;
        }

        if resp.len() < STATUS_VOLTAGE_OFFSET + 2 {
            return None;
        }
        // 只认官方应答格式：[0]=cmd 回显 [1]=0，电量在 [5]
        if resp.len() < 7 || resp[0] != CMD_BATTERY {
            return None;
        }
        let level = resp[5];
        if level > 100 {
            return None;
        }
        Some((level, None))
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

    fn open_hid(path: &str) -> Option<HANDLE> {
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

    unsafe fn write_report(handle: HANDLE, buf: &[u8]) -> bool {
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
                }
            }
            let _ = CloseHandle(ev);
            done
        }
    }

    unsafe fn read_report(handle: HANDLE, len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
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
