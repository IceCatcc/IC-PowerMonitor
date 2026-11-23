//! Sony INZONE 耳机适配器（USB 接收器的 vendor HID 通道）。
//!
//! 协议来自 OpenInzone 的公开逆向记录（docs/PROTOCOL.md）：
//! - 控制通道：VID 0x054C，usage page `0xFF04` / usage `0x0001`，64 字节 in/out
//! - 报文：`[0]=0x02`(report id) `[1]=payload 长度` `[2..]=payload`
//! - payload 命令：`01 00 FC <len> 96 C3 <addr> <event> <type> <tid lo> <tid hi> [param] <cksum>`
//! - 电量：event `0x04`，GET（`0x01`），耳机应答 RET（`0x10`）
//! - 应答 param：`[status, percent]`，`0xFF` 表示该路不报告

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, DeviceKind, RawDevice, Transport};

const SONY_VID: u16 = 0x054C;
const CONTROL_PAGE: u16 = 0xFF04;

const EVENT_BATTERY: u8 = 0x04;
const TYPE_GET: u8 = 0x01;

pub struct InzoneProvider;

impl InzoneProvider {
    pub fn new() -> Self {
        Self
    }
}

impl BatteryProvider for InzoneProvider {
    fn id(&self) -> &'static str {
        "sony.inzone"
    }

    fn display_name(&self) -> &'static str {
        "Sony INZONE 接收器"
    }

    fn priority(&self) -> u16 {
        200
    }

    fn claims(&self, dev: &RawDevice) -> bool {
        dev.vendor_id == Some(SONY_VID)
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
    use crate::providers::atk::imp as hidio;

    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetPreparsedData, HidD_GetProductString,
        HidP_GetCaps, GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
        HIDP_STATUS_SUCCESS,
    };
    use windows::Win32::Foundation::CloseHandle;

    #[derive(Clone)]
    struct Endpoint {
        path: String,
        name: String,
        vid: u16,
        pid: u16,
        usage_page: u16,
        in_len: u16,
        out_len: u16,
    }

    pub fn enumerate() -> Vec<RawDevice> {
        let mut out: Vec<RawDevice> = Vec::new();
        for ep in collect().into_iter().filter(|e| {
            e.vid == SONY_VID && e.usage_page == CONTROL_PAGE && e.out_len >= 64 && e.in_len >= 64
        }) {
            if out
                .iter()
                .any(|d| d.vendor_id == Some(ep.vid) && d.product_id == Some(ep.pid))
            {
                continue;
            }
            let mut dev = RawDevice::new(
                format!("inzone:{:04x}:{:04x}", ep.vid, ep.pid),
                if ep.name.is_empty() {
                    format!("INZONE 接收器 {:04X}", ep.pid)
                } else {
                    ep.name.clone()
                },
                ep.path.clone(),
            );
            dev.vendor_id = Some(ep.vid);
            dev.product_id = Some(ep.pid);
            dev.vendor = Some("Sony".to_string());
            dev.model = Some(ep.name.clone());
            dev.transport = Transport::Wireless2g4;
            dev.kind = DeviceKind::Headset;
            out.push(dev);
        }
        out
    }

    pub fn read_battery(dev: &RawDevice) -> Option<BatteryInfo> {
        let handle = hidio::open_hid(&dev.address)?;
        let tid: u16 = 1;
        // 分别尝试寻址耳机(4)与接收器(2)，头戴机型可能只在收发器上应答
        let mut level = None;
        'outer: for addr in [0x41u8, 0x21] {
        let report = build_get(EVENT_BATTERY, tid, addr);
        let ok = unsafe { hidio::write_report(handle, &report) };

        if ok {
            for _ in 0..6 {
                let Some(res) = (unsafe { hidio::read_report(handle, 64, 500) }) else {
                    continue;
                };
                if let Some(pct) = parse_reply(&res, EVENT_BATTERY, tid) {
                    level = Some(pct);
                    break 'outer;
                }
            }
        }
        }
        unsafe {
            let _ = CloseHandle(handle);
        }

        let mut info = BatteryInfo::now(Some(level?), "sony.inzone");
        info.charging = None;
        Some(info)
    }

    /// 构造一条 GET 命令报文（report id 0x02 + 长度 + payload，零填充到 64）。
    fn build_get(event: u8, tid: u16, addr: u8) -> Vec<u8> {
        // payload: type + opcode + len + key + addr + event + type + tid + checksum
        let mut payload = vec![0u8; 12];
        payload[0] = 0x01; // 命令
        payload[1] = 0x00; // opcode 0xFC00 (LE)
        payload[2] = 0xFC;
        payload[3] = 8; // 8 + param 长度
        payload[4] = 0x96; // key id 0xC396
        payload[5] = 0xC3;
        payload[6] = addr;
        payload[7] = event;
        payload[8] = TYPE_GET;
        payload[9] = (tid & 0xff) as u8;
        payload[10] = (tid >> 8) as u8;
        let sum: u32 = payload[4..11].iter().map(|b| *b as u32).sum();
        payload[11] = (sum & 0xff) as u8;

        let mut report = vec![0u8; 64];
        report[0] = 0x02;
        report[1] = payload.len() as u8;
        report[2..2 + payload.len()].copy_from_slice(&payload);
        report
    }

    /// 解析应答：只接受同一 tid 的 RET（0x10）。
    fn parse_reply(report: &[u8], event: u8, tid: u16) -> Option<u8> {
        if report.len() < 14 || report[0] != 0x02 {
            return None;
        }
        let plen = report[1] as usize;
        if plen < 13 || report.len() < 2 + plen {
            return None;
        }
        let p = &report[2..2 + plen];
        // p[0]=0x04 事件, p[4..5]=96 C3, p[6]=地址, p[7]=event, p[8]=type, p[9..10]=tid
        if p[0] != 0x04 || p[4] != 0x96 || p[5] != 0xC3 {
            return None;
        }
        if p[7] != event || p[8] != 0x10 {
            return None;
        }
        let rtid = u16::from_le_bytes([p[9], p[10]]);
        if rtid != tid {
            return None;
        }
        // param: [status, percent]，头戴只报这一对
        let pct = *p.get(12)?;
        if pct == 0xFF || pct > 100 {
            return None;
        }
        Some(pct)
    }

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
                if let Some(ep) = inspect(&path) {
                    out.push(ep);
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

    fn inspect(path: &str) -> Option<Endpoint> {
        let handle = hidio::open_hid(path)?;
        let mut ep = Endpoint {
            path: path.to_string(),
            name: String::new(),
            vid: 0,
            pid: 0,
            usage_page: 0,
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
            if ep.vid != SONY_VID {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut name = [0u16; 256];
            if HidD_GetProductString(handle, name.as_mut_ptr() as *mut std::ffi::c_void, 512)
                .as_bool()
            {
                let end = name.iter().position(|c| *c == 0).unwrap_or(0);
                ep.name = String::from_utf16_lossy(&name[..end]).trim().to_string();
            }
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut pp).as_bool() {
                let mut caps = HIDP_CAPS::default();
                if HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS {
                    ep.usage_page = caps.UsagePage;
                    ep.in_len = caps.InputReportByteLength;
                    ep.out_len = caps.OutputReportByteLength;
                }
                let _ = HidD_FreePreparsedData(pp);
            }
            let _ = CloseHandle(handle);
        }
        Some(ep)
    }
}
