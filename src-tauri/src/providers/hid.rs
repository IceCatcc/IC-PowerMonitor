//! 通用 HID 电量协议。
//!
//! 依据 HID 规范：Usage Page 0x06 (Generic Device Controls) / Usage 0x20
//! (Battery Strength)，通常以 Feature Report 暴露，取值 0-100。
//!
//! 这是"没有专用适配器"时的兜底来源，priority 低于品牌适配器。

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, RawDevice};

/// 单个 HID 接口的能力描述。
///
/// 脚本适配器靠 `usage_page` 区分厂商私有通道，靠 `output_report_len`
/// 在同类接口里选出报文长度合适的那个。
#[derive(Debug, Clone, Copy)]
pub struct EndpointCaps {
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: u16,
    pub output_report_len: u16,
}

pub struct HidProvider;

impl HidProvider {
    pub fn new() -> Self {
        Self
    }
}

impl BatteryProvider for HidProvider {
    fn id(&self) -> &'static str {
        "hid.generic"
    }

    fn display_name(&self) -> &'static str {
        "HID 通用电量"
    }

    fn priority(&self) -> u16 {
        600
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        #[cfg(windows)]
        {
            // 只上报"确实能读电量"的接口，避免界面被无关 HID 设备占满。
            imp::enumerate_all()
                .into_iter()
                .filter(|(_, has_battery)| *has_battery)
                .map(|(dev, _)| dev)
                .collect()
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

/// 原始 HID 枚举（含无标准电量特征的接口），供品牌适配器复用。
#[allow(dead_code)]
pub fn enumerate_raw() -> Vec<RawDevice> {
    #[cfg(windows)]
    {
        imp::enumerate_all().into_iter().map(|(dev, _)| dev).collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 逐接口枚举全部 HID 端点（不做 VID/PID 聚合）。
///
/// 供脚本适配器使用：同一物理外设常有多个接口（鼠标 17B / 键盘 raw HID 65B），
/// 脚本需要看到每一个接口才能自己挑通道，不能提前合并。
pub fn enumerate_endpoints() -> Vec<(RawDevice, EndpointCaps)> {
    #[cfg(windows)]
    {
        imp::enumerate_endpoints()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 诊断用：逐接口输出 HID 能力，便于定位"读不到电量"的原因。
pub fn debug_dump() -> Vec<String> {
    #[cfg(windows)]
    {
        imp::debug_dump()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;

    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetPreparsedData,
        HidD_GetProductString, HidD_GetSerialNumberString, HidP_Feature, HidP_GetCaps,
        HidP_GetUsageValue, HidP_GetValueCaps, GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS,
        HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, HWND, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    use crate::core::{classify, transport_from_path};
    use crate::model::{BatteryInfo, RawDevice, Transport};

    use super::EndpointCaps;

    const USAGE_PAGE_GENERIC_DEVICE: u16 = 0x06;
    const USAGE_BATTERY_STRENGTH: u16 = 0x20;

/// 一个 HID 接口及其电量特征位置。
struct HidEndpoint {
    path: String,
    caps: EndpointCaps,
    /// (report_id, link_collection, logical_max)
    battery: Option<(u8, u16, u32)>,
}

    pub fn enumerate_all() -> Vec<(RawDevice, bool)> {
        let endpoints = unsafe { collect_endpoints() };
        let mut out: Vec<(RawDevice, bool)> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();

        for ep in endpoints {
            let Some((vid, pid, product, serial)) = (unsafe { read_identity(&ep.path) }) else {
                continue;
            };

            // 同一物理外设往往暴露多个 HID 接口（键盘 3-4 个），按 VID/PID/序列号聚合。
            let key = if serial.is_empty() {
                format!("{:04x}:{:04x}:{}", vid, pid, product.to_lowercase())
            } else {
                format!("{:04x}:{:04x}:{}", vid, pid, serial)
            };

            if let Some(&idx) = seen.get(&key) {
                if ep.battery.is_some() {
                    out[idx].1 = true;
                    out[idx].0.address = ep.path.clone();
                }
                continue;
            }

            let mut dev = RawDevice::new(
                format!("hid:{:08x}", fnv1a(&key)),
                product.clone(),
                ep.path.clone(),
            );
            dev.vendor_id = Some(vid);
            dev.product_id = Some(pid);
            dev.vendor = vendor_name(vid).map(|s| s.to_string());
            dev.model = Some(product.clone());
            dev.transport = transport_from_path(&ep.path);
            if dev.transport == Transport::Unknown && ep.path.to_uppercase().contains("HID") {
                dev.transport = Transport::Usb;
            }
            dev.kind = classify(&product, None, None);

            seen.insert(key, out.len());
            out.push((dev, ep.battery.is_some()));
        }
        out
    }

    /// 逐接口枚举（不聚合），每个 HID 端点一条。
    pub fn enumerate_endpoints() -> Vec<(RawDevice, EndpointCaps)> {
        let endpoints = unsafe { collect_endpoints() };
        let mut out = Vec::with_capacity(endpoints.len());

        for ep in endpoints {
            let Some((vid, pid, product, _serial)) = (unsafe { read_identity(&ep.path) }) else {
                continue;
            };
            // 每个接口独立成一条，id 必须含 path 才唯一
            let mut dev = RawDevice::new(
                format!("hid:{:08x}", fnv1a(&ep.path)),
                product.clone(),
                ep.path.clone(),
            );
            dev.vendor_id = Some(vid);
            dev.product_id = Some(pid);
            dev.vendor = vendor_name(vid).map(|s| s.to_string());
            dev.model = Some(product.clone());
            dev.transport = transport_from_path(&ep.path);
            if dev.transport == Transport::Unknown && ep.path.to_uppercase().contains("HID") {
                dev.transport = Transport::Usb;
            }
            // 名字里带 dongle / receiver / nano 的基本都是 2.4G 接收器，
            // 光看接口路径会误判成 USB 直连
            let lower = product.to_lowercase();
            if ["dongle", "receiver", "nano", "2.4g"]
                .iter()
                .any(|k| lower.contains(k))
            {
                dev.transport = Transport::Wireless2g4;
            }
            dev.usage_page = Some(ep.caps.usage_page);
            dev.kind = classify(&product, Some(ep.caps.usage_page), Some(ep.caps.usage));
            out.push((dev, ep.caps));
        }
        out
    }

    /// 诊断输出：逐接口打印 HID 能力。
    pub fn debug_dump() -> Vec<String> {
        let mut lines = Vec::new();
        let endpoints = unsafe { collect_endpoints() };
        lines.push(format!("HID 接口数量: {}", endpoints.len()));
        for ep in endpoints {
            let Some((vid, pid, product, serial)) = (unsafe { read_identity(&ep.path) }) else {
                lines.push(format!("跳过（无法读属性）: {}", ep.path));
                continue;
            };
            lines.push(format!(
                "{:04X}:{:04X} \"{}\" serial={} has_battery={}\n    {}",
                vid,
                pid,
                product,
                if serial.is_empty() { "-" } else { &serial },
                ep.battery.is_some(),
                ep.path
            ));
            if let Some(h) = unsafe { open_hid(&ep.path) } {
                for c in unsafe { caps_summary(h) } {
                    lines.push(format!("      · {}", c));
                }
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
        }
        lines
    }

    unsafe fn caps_summary(handle: HANDLE) -> Vec<String> {
        let mut out = Vec::new();
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !unsafe { HidD_GetPreparsedData(handle, &mut pp) }.as_bool() {
            return out;
        }
        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(pp, &mut caps) } == HIDP_STATUS_SUCCESS {
            out.push(format!(
                "top page=0x{:02X} usage=0x{:02X} featureValueCaps={} featureLen={}",
                caps.UsagePage,
                caps.Usage,
                caps.NumberFeatureValueCaps,
                caps.FeatureReportByteLength
            ));
            let num = caps.NumberFeatureValueCaps;
            if num > 0 {
                let mut vcs = vec![HIDP_VALUE_CAPS::default(); num as usize];
                let mut len = num;
                if unsafe { HidP_GetValueCaps(HidP_Feature, vcs.as_mut_ptr(), &mut len, pp) }
                    == HIDP_STATUS_SUCCESS
                {
                    for vc in vcs.iter().take(len as usize) {
                        let (umin, umax) = unsafe {
                            if vc.IsRange.as_bool() {
                                (vc.Anonymous.Range.UsageMin, vc.Anonymous.Range.UsageMax)
                            } else {
                                (vc.Anonymous.NotRange.Usage, vc.Anonymous.NotRange.Usage)
                            }
                        };
                        out.push(format!(
                            "feat rid=0x{:02X} page=0x{:02X} usage=0x{:02X}..0x{:02X} logical={}..{} linkColl={}",
                            vc.ReportID,
                            vc.UsagePage,
                            umin,
                            umax,
                            vc.LogicalMin,
                            vc.LogicalMax,
                            vc.LinkCollection
                        ));
                    }
                }
            }
        }
        unsafe {
            let _ = HidD_FreePreparsedData(pp);
        }
        out
    }

    pub fn read_battery(dev: &RawDevice) -> Option<BatteryInfo> {        if dev.address.is_empty() {
            return None;
        }
        let ep = unsafe { inspect(&dev.address) }?;
        let (report_id, link_collection, logical_max) = ep.battery?;

        let handle = unsafe { open_hid(&ep.path) }?;
        let result = unsafe { read_feature_level(handle, report_id, link_collection, logical_max) };
        unsafe {
            let _ = CloseHandle(handle);
        }
        result.map(|lvl| BatteryInfo::now(Some(lvl), "hid.generic"))
    }

    unsafe fn collect_endpoints() -> Vec<HidEndpoint> {
        let mut out = Vec::new();
        let hdev = match unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVINTERFACE_HID),
                PCWSTR::null(),
                HWND(std::ptr::null_mut()),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        } {
            Ok(h) => h,
            Err(_) => return out,
        };

        let mut index = 0u32;
        loop {
            let mut did = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if unsafe {
                SetupDiEnumDeviceInterfaces(hdev, None, &GUID_DEVINTERFACE_HID, index, &mut did)
            }
            .is_err()
            {
                break;
            }
            index += 1;

            if let Some(path) = unsafe { interface_path(hdev, &did) } {
                if let Some(ep) = unsafe { inspect(&path) } {
                    out.push(ep);
                }
            }
        }

        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(hdev);
        }
        out
    }

    unsafe fn interface_path(hdev: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO, did: &SP_DEVICE_INTERFACE_DATA) -> Option<String> {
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
            // x64 下必须为 8（DWORD + 对齐后的 WCHAR[1]）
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

    unsafe fn inspect(path: &str) -> Option<HidEndpoint> {
        let handle = unsafe { open_hid(path) }?;
        let parsed = unsafe { inspect_caps(handle) };
        unsafe {
            let _ = CloseHandle(handle);
        }
        let (caps, battery) = parsed?;
        Some(HidEndpoint {
            path: path.to_string(),
            caps,
            battery,
        })
    }

    /// 打开 HID 设备；优先读写，失败则只读。
    unsafe fn open_hid(path: &str) -> Option<HANDLE> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let pcw = PCWSTR(wide.as_ptr());

        for access in [GENERIC_READ.0 | GENERIC_WRITE.0, GENERIC_READ.0] {
            let h = unsafe {
                CreateFileW(
                    pcw,
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    HANDLE(std::ptr::null_mut()),
                )
            };
            if let Ok(h) = h {
                if !h.is_invalid() {
                    return Some(h);
                }
            }
        }
        None
    }

    /// 一次打开读出接口能力，以及 Battery Strength 的位置（若有）。
    unsafe fn inspect_caps(handle: HANDLE) -> Option<(EndpointCaps, Option<(u8, u16, u32)>)> {
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !unsafe { HidD_GetPreparsedData(handle, &mut pp) }.as_bool() {
            return None;
        }

        let mut caps = HIDP_CAPS::default();
        let status = unsafe { HidP_GetCaps(pp, &mut caps) };
        if status != HIDP_STATUS_SUCCESS {
            unsafe {
                let _ = HidD_FreePreparsedData(pp);
            }
            return None;
        }

        let info = EndpointCaps {
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_report_len: caps.InputReportByteLength,
            output_report_len: caps.OutputReportByteLength,
        };

        let mut found = None;
        let num = caps.NumberFeatureValueCaps;
        if num > 0 {
            let mut value_caps = vec![HIDP_VALUE_CAPS::default(); num as usize];
            let mut len = num;
            let st = unsafe { HidP_GetValueCaps(HidP_Feature, value_caps.as_mut_ptr(), &mut len, pp) };
            if st == HIDP_STATUS_SUCCESS {
                for vc in value_caps.iter().take(len as usize) {
                    if vc.UsagePage != USAGE_PAGE_GENERIC_DEVICE {
                        continue;
                    }
                    let (umin, umax) = unsafe {
                        if vc.IsRange.as_bool() {
                            (vc.Anonymous.Range.UsageMin, vc.Anonymous.Range.UsageMax)
                        } else {
                            (vc.Anonymous.NotRange.Usage, vc.Anonymous.NotRange.Usage)
                        }
                    };
                    if umin <= USAGE_BATTERY_STRENGTH && USAGE_BATTERY_STRENGTH <= umax {
                        let logical_max = if vc.LogicalMax > 0 {
                            vc.LogicalMax as u32
                        } else {
                            100
                        };
                        found = Some((vc.ReportID, vc.LinkCollection, logical_max));
                        break;
                    }
                }
            }
        }

        unsafe {
            let _ = HidD_FreePreparsedData(pp);
        }
        Some((info, found))
    }

    unsafe fn read_feature_level(
        handle: HANDLE,
        report_id: u8,
        link_collection: u16,
        logical_max: u32,
    ) -> Option<u8> {
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !unsafe { HidD_GetPreparsedData(handle, &mut pp) }.as_bool() {
            return None;
        }

        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(pp, &mut caps) } != HIDP_STATUS_SUCCESS {
            unsafe {
                let _ = HidD_FreePreparsedData(pp);
            }
            return None;
        }

        let len = caps.FeatureReportByteLength as usize;
        if len == 0 {
            unsafe {
                let _ = HidD_FreePreparsedData(pp);
            }
            return None;
        }

        let mut buf = vec![0u8; len];
        buf[0] = report_id;
        let ok = unsafe { HidD_GetFeature(handle, buf.as_mut_ptr() as *mut _, len as u32) };
        if !ok.as_bool() {
            unsafe {
                let _ = HidD_FreePreparsedData(pp);
            }
            return None;
        }

        let mut value: u32 = 0;
        let st = unsafe {
            HidP_GetUsageValue(
                HidP_Feature,
                USAGE_PAGE_GENERIC_DEVICE,
                link_collection,
                USAGE_BATTERY_STRENGTH,
                &mut value,
                pp,
                &buf,
            )
        };
        unsafe {
            let _ = HidD_FreePreparsedData(pp);
        }
        if st != HIDP_STATUS_SUCCESS {
            return None;
        }

        let pct = if logical_max <= 100 {
            value as f32
        } else {
            value as f32 * 100.0 / logical_max as f32
        };
        Some(pct.clamp(0.0, 100.0).round() as u8)
    }

    unsafe fn read_identity(path: &str) -> Option<(u16, u16, String, String)> {
        let handle = unsafe { open_hid(path) }?;

        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        if !unsafe { HidD_GetAttributes(handle, &mut attrs) }.as_bool() {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }

        let mut name_buf = [0u16; 256];
        let product = if unsafe {
            HidD_GetProductString(handle, name_buf.as_mut_ptr() as *mut _, 512)
        }
        .as_bool()
        {
            let end = name_buf.iter().position(|c| *c == 0).unwrap_or(0);
            String::from_utf16_lossy(&name_buf[..end]).trim().to_string()
        } else {
            String::new()
        };

        let mut serial_buf = [0u16; 256];
        let serial = if unsafe {
            HidD_GetSerialNumberString(handle, serial_buf.as_mut_ptr() as *mut _, 512)
        }
        .as_bool()
        {
            let end = serial_buf.iter().position(|c| *c == 0).unwrap_or(0);
            String::from_utf16_lossy(&serial_buf[..end]).trim().to_string()
        } else {
            String::new()
        };

        unsafe {
            let _ = CloseHandle(handle);
        }

        let product = if product.is_empty() {
            format!("HID 设备 {:04X}:{:04X}", attrs.VendorID, attrs.ProductID)
        } else {
            product
        };

        Some((attrs.VendorID, attrs.ProductID, product, serial))
    }

    fn fnv1a(s: &str) -> u32 {
        let mut hash: u32 = 0x811c9dc5;
        for b in s.as_bytes() {
            hash ^= *b as u32;
            hash = hash.wrapping_mul(0x01000193);
        }
        hash
    }

    /// 常见外设厂商，仅用于 UI 展示；未收录返回 None。
    fn vendor_name(vid: u16) -> Option<&'static str> {
        Some(match vid {
            0x046D => "Logitech",
            0x1532 => "Razer",
            0x1038 => "SteelSeries",
            0x0B05 => "ASUS",
            0x1B1C => "Corsair",
            0x045E => "Microsoft",
            0x054C => "Sony",
            0x057E => "Nintendo",
            0x05AC => "Apple",
            0x258A => "SinoWealth",
            0x3151 => "Keychron",
            0x17EF => "Lenovo",
            0x413C => "Dell",
            0x8087 => "Intel",
            _ => return None,
        })
    }
}
