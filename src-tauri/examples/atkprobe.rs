#![allow(dead_code)]
//! ATK / VXE 私有协议探测工具。
//!
//! 逆向过程留档：协议已迁移到 `adapters/atk_vxe.rhai`，
//! 这里的各类试探函数保留作为再逆向其他设备的参考实现。
//!
//! 协议来源（公开逆向结果）：
//! - https://github.com/Fan4Metal/ATK_tray (MIT)
//! - https://github.com/yszyszysz233/2.4G-battery-viewer
//! - Linux `hid-pulsar` 驱动
//!
//! 协议 1：17 字节 output report，ID 0x08，`[1]=0x04 [16]=0x49`，
//!         回复 17 字节，`res[6]`=电量，`res[7]`=有线标志。
//! 协议 2：64 字节 output report，ID 0x08，
//!         无线 `[1]=0x7D [2]=0x72 [3]=0x02 [5]=0x01 [6]=0x07 [7]=0x01`，
//!         回复 `res[1]==0x72 && res[5]==0x07`，`res[7]`=电量。
//!
//! 用法：`cargo run --bin atkprobe`

use std::ffi::c_void;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    SP_DEVINFO_DATA,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetPreparsedData, HidD_GetProductString,
    HidP_GetCaps, GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, ERROR_IO_PENDING, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

const ATK_VIDS: [u16; 3] = [0x373B, 0x3554, 0x3554];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Endpoint {
    path: String,
    vid: u16,
    pid: u16,
    product: String,
    in_len: u16,
    out_len: u16,
    feature_len: u16,
}

fn main() {
    let endpoints = collect();
    println!("发现 {} 个 HID 接口，其中 ATK/VXE 相关如下：\n", endpoints.len());

    let mut targets: Vec<&Endpoint> = endpoints
        .iter()
        .filter(|e| ATK_VIDS.contains(&e.vid))
        .collect();

    if targets.is_empty() {
        println!("没有找到 373B/3554 设备（可能没插接收器）");
        return;
    }

    for ep in &targets {
        println!(
            "{:04X}:{:04X} \"{}\" in={} out={} feat={}",
            ep.vid, ep.pid, ep.product, ep.in_len, ep.out_len, ep.feature_len
        );
        println!("    {}", ep.path);
    }
    println!();

    // 只对存在 output report 的接口尝试（协议靠 output 下发）
    targets.retain(|e| e.out_len > 0);
    if targets.is_empty() {
        println!("没有带 output report 的接口，ATK 协议无法下发");
        return;
    }

    for ep in targets {
        if ep.out_len < 12 {
            continue;
        }
        if ep.out_len != 17 {
            continue;
        }
        println!("== 只读 3 秒（验证是否承载鼠标数据）==");
        passive_listen(ep, 3000);
        println!();
    }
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
            let Some(mut ep) = open_endpoint(&path) else {
                continue;
            };
            ep.path = path;
            out.push(ep);
        }
        let _ = windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiDestroyDeviceInfoList(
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

fn open_endpoint(path: &str) -> Option<Endpoint> {
    let handle = open_hid(path)?;
    let mut ep = Endpoint {
        path: path.to_string(),
        vid: 0,
        pid: 0,
        product: String::new(),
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
            ep.product = String::from_utf16_lossy(&name[..end]).trim().to_string();
        }

        let mut pp = PHIDP_PREPARSED_DATA::default();
        if HidD_GetPreparsedData(handle, &mut pp).as_bool() {
            let mut caps = HIDP_CAPS::default();
            if HidP_GetCaps(pp, &mut caps) == windows::Win32::Devices::HumanInterfaceDevice::HIDP_STATUS_SUCCESS {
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

fn open_hid(path: &str) -> Option<HANDLE> {
    let w = wide(path);
    unsafe {
        for flags in [FILE_FLAGS_AND_ATTRIBUTES(0x4000_0000), FILE_FLAGS_AND_ATTRIBUTES(0)] {
            // 0x40000000 = FILE_FLAG_OVERLAPPED
            let h = CreateFileW(
                PCWSTR(w.as_ptr()),
                0x8000_0000 | 0x4000_0000, // GENERIC_READ | GENERIC_WRITE
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                flags,
                HANDLE(std::ptr::null_mut()),
            );
            if let Ok(h) = h {
                if !h.is_invalid() {
                    return Some(h);
                }
            }
        }
    }
    None
}

/// 只读不发：若持续收到数据，说明该 collection 承载鼠标输入，不能读。
fn passive_listen(ep: &Endpoint, ms: u64) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开");
        return;
    };
    let n = ep.in_len.max(8) as usize;
    let deadline = std::time::Instant::now() + Duration::from_millis(ms);
    let mut count = 0;
    let mut samples = Vec::new();
    while std::time::Instant::now() < deadline {
        if let Some(res) = read_report(h, n, 200) {
            count += 1;
            if samples.len() < 8 {
                samples.push(hex(&res[..res.len().min(12)]));
            }
        }
    }
    println!("  {}ms 内收到 {} 帧", ms, count);
    for s in samples {
        println!("    {}", s);
    }
    unsafe { let _ = CloseHandle(h); }
}

/// nordic54：64 字节帧，但关键字段都在前 8 字节，可用 17 字节短帧下发。
/// 应答 data[2]=status（0=OK，1=睡眠），data[6]=电量。
fn nordic54(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };

    for round in 1..=6 {
        let mut w = vec![0u8; 17];
        w[0] = 0x08;
        w[2] = 0x72;
        w[3] = 0x02;
        w[5] = 0x01;
        w[6] = 0x07; // sub: battery
        w[7] = 0x01;
        w[1] = (w[2..].iter().map(|b| *b as u32).sum::<u32>() & 0xff) as u8;

        if !write_report(h, &w) {
            println!("  #{} 写入失败", round);
            continue;
        }
        std::thread::sleep(Duration::from_millis(60));

        let deadline = std::time::Instant::now() + Duration::from_millis(900);
        let mut got = false;
        while std::time::Instant::now() < deadline {
            if let Some(res) = read_report(h, 17, 150) {
                let status = res.get(2).copied().unwrap_or(0xff);
                let sub = res.get(5).copied().unwrap_or(0);
                let level = res.get(6).copied().unwrap_or(0);
                println!(
                    "  #{} <- {} | status=0x{:02X} sub=0x{:02X} level={}",
                    round,
                    hex(&res[..res.len().min(14)]),
                    status,
                    sub,
                    level
                );
                if status == 0 && sub == 0x07 && level <= 100 {
                    println!("      ★ 电量 {}%", level);
                } else if status == 1 || status == 2 {
                    println!("      设备睡眠中（status={}），动一下鼠标再试", status);
                }
                got = true;
                break;
            }
        }
        if !got {
            println!("  #{} 超时", round);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 对比 WriteFile 与 HidD_SetOutputReport 两种下发方式。
fn transport_test(ep: &Endpoint) {
    use windows::Win32::Devices::HumanInterfaceDevice::HidD_SetOutputReport;
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };

    fn pkt(cmd: u8) -> Vec<u8> {
        let mut p = vec![0u8; 17];
        p[0] = 0x08;
        p[1] = cmd;
        p[16] = (0x55u32.wrapping_sub(0x08 + cmd as u32) & 0xff) as u8;
        p
    }

    for (label, cmd) in [("0x10", 0x10u8), ("0x04", 0x04), ("0x03", 0x03)] {
        // A: WriteFile
        let w = pkt(cmd);
        if write_report(h, &w) {
            let mut hit = false;
            for _ in 0..8 {
                if let Some(r) = read_report(h, 17, 120) {
                    println!("  [WriteFile] {} <- {}", label, hex(&r[..r.len().min(17)]));
                    hit = true;
                    break;
                }
            }
            if !hit {
                println!("  [WriteFile] {} -> 超时", label);
            }
        } else {
            println!("  [WriteFile] {} 写入失败", label);
        }

        // B: HidD_SetOutputReport
        let w2 = pkt(cmd);
        let ok = unsafe {
            HidD_SetOutputReport(h, w2.as_ptr() as *const c_void, 17).as_bool()
        };
        if ok {
            let mut hit = false;
            for _ in 0..8 {
                if let Some(r) = read_report(h, 17, 120) {
                    println!("  [SetOutput] {} <- {}", label, hex(&r[..r.len().min(17)]));
                    hit = true;
                    break;
                }
            }
            if !hit {
                println!("  [SetOutput] {} -> 超时", label);
            }
        } else {
            println!("  [SetOutput] {} 调用失败", label);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 按 ATK-Pulse 的时序：不清空、写后延迟、分片循环读 1 秒。
fn nordic52(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };

    for round in 0..4 {
        let mut pkt = [0u8; 17];
        pkt[0] = 0x08;
        pkt[1] = 0x04; // CMD_BATTERY
        pkt[16] = (0x55u32.wrapping_sub(0x08 + 0x04) & 0xff) as u8;

        if !write_report(h, &pkt) {
            println!("  #{} 写入失败", round + 1);
            continue;
        }
        std::thread::sleep(Duration::from_millis(120));

        let deadline = std::time::Instant::now() + Duration::from_millis(1000);
        let mut got = false;
        while std::time::Instant::now() < deadline {
            if let Some(res) = read_report(h, 17, 150) {
                let sum: u32 = res.iter().map(|b| *b as u32).sum();
                println!(
                    "  #{} <- {} | sum%256=0x{:02X} cmd=0x{:02X}",
                    round + 1,
                    hex(&res[..res.len().min(17)]),
                    sum % 256,
                    res.get(1).copied().unwrap_or(0)
                );
                if res.len() >= 10 && res.get(1) == Some(&0x04) {
                    let pct = res[6];
                    let mv = ((res[8] as u32) << 8) | res[9] as u32;
                    println!("      电量 {}%  电压 {}mV", pct, mv);
                }
                got = true;
                break;
            }
        }
        if !got {
            println!("  #{} 超时（1s 内无应答）", round + 1);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 写 17 字节接口，从所有接口尝试读响应。
fn cross(writer: &Endpoint) {
    let all = collect();
    let targets: Vec<&Endpoint> = all
        .iter()
        .filter(|e| e.vid == 0x373B && e.pid == writer.pid && e.in_len > 0)
        .collect();

    let Some(hw) = open_hid(&writer.path) else {
        println!("  打不开写通道");
        return;
    };

    fn build(cmd: &[u8]) -> Vec<u8> {
        let mut p = [0u8; 16];
        for (i, b) in cmd.iter().take(15).enumerate() {
            p[i] = *b;
        }
        let sum: u32 = 0x08 + p[..15].iter().map(|b| *b as u32).sum::<u32>();
        p[15] = (0x55u32.wrapping_sub(sum & 0xff) & 0xff) as u8;
        let mut w = vec![0u8; 17];
        w[0] = 0x08;
        w[1..].copy_from_slice(&p);
        w
    }

    let seq: [&[u8]; 5] = [
        &[0x10],
        &[0x12],
        &[0x03],
        &[0x01, 0x00, 0x00, 0x00, 0x08, 0x6c, 0x67, 0x6f, 0x97],
        &[0x04],
    ];

    for cmd in seq {
        if !write_report(hw, &build(cmd)) {
            println!("  {:02X} 写入失败", cmd[0]);
            continue;
        }
        std::thread::sleep(Duration::from_millis(50));

        for t in &targets {
            let Some(hr) = open_hid(&t.path) else { continue };
            let n = t.in_len as usize;
            if let Some(res) = read_report(hr, n, 200) {
                if res.iter().any(|b| *b != 0) {
                    println!(
                        "  {:02X} <- [{}B] {}",
                        cmd[0],
                        n,
                        hex(&res[..res.len().min(14)])
                    );
                }
            }
            unsafe { let _ = CloseHandle(hr); }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    unsafe { let _ = CloseHandle(hw); }
}

/// 按网页驱动的顺序回放握手，再读电量。
fn handshake(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };

    fn build(cmd: &[u8]) -> Vec<u8> {
        let mut p = [0u8; 16];
        for (i, b) in cmd.iter().take(15).enumerate() {
            p[i] = *b;
        }
        let sum: u32 = 0x08 + p[..15].iter().map(|b| *b as u32).sum::<u32>();
        p[15] = (0x55u32.wrapping_sub(sum & 0xff) & 0xff) as u8;
        let mut w = vec![0u8; 17];
        w[0] = 0x08;
        w[1..].copy_from_slice(&p);
        w
    }

    // 与抓包一致：0x10 0x12 0x03 0x01(challenge) 0x04
    let seq: [&[u8]; 5] = [
        &[0x10],
        &[0x12],
        &[0x03],
        &[0x01, 0x00, 0x00, 0x00, 0x08, 0x6c, 0x67, 0x6f, 0x97],
        &[0x04],
    ];

    for cmd in seq {
        let wire = build(cmd);
        while read_report(h, 17, 10).is_some() {}
        if !write_report(h, &wire) {
            println!("  {:02X} 写入失败", cmd[0]);
            continue;
        }
        std::thread::sleep(Duration::from_millis(40));
        let mut got = false;
        for _ in 0..3 {
            if let Some(res) = read_report(h, 17, 260) {
                got = true;
                println!("  {:02X} <- {}", cmd[0], hex(&res[..res.len().min(17)]));
                // 找 1..=100 的字节
                let cand = res
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| **b >= 1 && **b <= 100)
                    .map(|(i, b)| format!("[{}]={}", i, b))
                    .collect::<Vec<_>>()
                    .join(" ");
                if !cand.is_empty() {
                    println!("      候选: {}", cand);
                }
                break;
            }
        }
        if !got {
            println!("  {:02X} -> 超时", cmd[0]);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// col07（49 字节，rid 0x09）：试 Report8 与 Bitmouse 两种布局。
fn col07(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开");
        return;
    };

    // A) Report8 风格：payload[0]=cmd
    for cmd in [0x04u8, 0x03, 0x02, 0x01] {
        let mut wire = vec![0u8; 49];
        wire[0] = 0x09;
        wire[1] = cmd;
        let sum: u32 = wire[..16].iter().map(|b| *b as u32).sum();
        wire[16] = ((0x55u32.wrapping_sub(sum & 0xff)) & 0xff) as u8;
        while read_report(h, 49, 10).is_some() {}
        if !write_report(h, &wire) {
            println!("  A {:02X} 写入失败", cmd);
            continue;
        }
        std::thread::sleep(Duration::from_millis(30));
        match read_report(h, 49, 300) {
            Some(r) => println!("  A {:02X} -> {}", cmd, hex(&r[..r.len().min(14)])),
            None => println!("  A {:02X} -> 超时", cmd),
        }
    }

    // B) Bitmouse 风格：wire[1]=checksum, [2]=0x72, [3]=2, [5]=target, [6]=cmd
    for (cmd, target) in [(7u8, 1u8), (7, 0), (15, 1)] {
        let mut wire = vec![0u8; 49];
        wire[0] = 0x09;
        wire[2] = 0x72;
        wire[3] = 2;
        wire[5] = target;
        wire[6] = cmd;
        wire[7] = 1;
        let sum: u32 = wire[2..49].iter().map(|b| *b as u32).sum();
        wire[1] = (sum & 0xff) as u8;
        while read_report(h, 49, 10).is_some() {}
        if !write_report(h, &wire) {
            println!("  B cmd{} 写入失败", cmd);
            continue;
        }
        std::thread::sleep(Duration::from_millis(30));
        match read_report(h, 49, 300) {
            Some(r) => println!("  B cmd{} t{} -> {}", cmd, target, hex(&r[..r.len().min(14)])),
            None => println!("  B cmd{} t{} -> 超时", cmd, target),
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 逐个试 report id，找出该接口真正接受的 output report 编号。
fn rid_scan(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };
    let len = ep.out_len as usize;
    let mut ok = Vec::new();
    for rid in 0..=0x0Fu8 {
        let mut buf = vec![0u8; len];
        buf[0] = rid;
        if write_report(h, &buf) {
            ok.push(rid);
            println!("  rid {:02X} 可写 (len {})", rid, len);
        }
    }
    if ok.is_empty() {
        println!("  所有 report id 都写不进去");
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 尝试不同的命令/target 组合，找出能返回 80% 的那一种。
fn variants(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };
    // (cmd, payload[1], payload[2], payload[3])
    let cases: [(u8, u8, u8, u8); 10] = [
        (0x03, 0, 0, 0),
        (0x04, 0, 0, 0),
        (0x04, 1, 0, 0),
        (0x04, 0, 1, 0),
        (0x03, 1, 0, 0),
        (0x03, 0, 1, 0),
        (0x7D, 0x72, 0x02, 0x01),
        (0x02, 0, 0, 0),
        (0x01, 0, 0, 0),
        (0x05, 0, 0, 0),
    ];

    for (cmd, b1, b2, b3) in cases {
        let mut payload = [0u8; 16];
        payload[0] = cmd;
        payload[1] = b1;
        payload[2] = b2;
        payload[3] = b3;
        let mut sum: u32 = 0x08;
        for b in &payload[..15] {
            sum += *b as u32;
        }
        payload[15] = ((0x55u32.wrapping_sub(sum & 0xff)) & 0xff) as u8;

        let mut wire = vec![0u8; 17];
        wire[0] = 0x08;
        wire[1..].copy_from_slice(&payload);

        while read_report(h, 17, 10).is_some() {}
        if !write_report(h, &wire) {
            println!("  {:02X}/{:02X} 写入失败", cmd, b1);
            continue;
        }
        std::thread::sleep(Duration::from_millis(30));
        match read_report(h, 17, 250) {
            Some(res) => println!("  {:02X}/{:02X} -> {}", cmd, b1, hex(&res[..res.len().min(17)])),
            None => println!("  {:02X}/{:02X} -> 超时", cmd, b1),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// OpenMouse `Report8`（VGN/ATK 17 字节）：payload[0]=0x04 读电量，reply[5]=电量，reply[6]=充电。
fn report8(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  Report8: 打不开设备");
        return;
    };
    let len = ep.out_len.max(17) as usize;

    let mut payload = [0u8; 16];
    payload[0] = 0x04;
    let mut sum: u32 = 0x08;
    for b in &payload[..15] {
        sum += *b as u32;
    }
    payload[15] = ((0x55u32.wrapping_sub(sum & 0xff)) & 0xff) as u8;

    let mut wire = vec![0u8; 17];
    wire[0] = 0x08;
    wire[1..].copy_from_slice(&payload);

    println!("  Report8 发送: {}", hex(&wire));
    for attempt in 0..8 {
        // 先排空残留
        while read_report(h, len, 15).is_some() {}
        if !write_report(h, &wire) {
            println!("  Report8 写入失败");
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
        if let Some(res) = read_report(h, len, 150) {
            let body: &[u8] = if res.first() == Some(&0x08) { &res[1..] } else { &res[..] };
            if body.len() >= 7 && body[0] == 0x04 && body[1] == 0 {
                println!(
                    "  Report8 命中: 电量 {}% 充电={} (原始 {})",
                    body[5],
                    body[6] == 1,
                    hex(&res[..res.len().min(17)])
                );
                unsafe { let _ = CloseHandle(h); }
                return;
            }
            println!("  attempt {} -> {}", attempt, hex(&res[..res.len().min(17)]));
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// OpenMouse `Bitmouse`（ATK 64 字节）：63 字节帧，cmd 7 读电量，reply[6]=电量。
fn bitmouse(ep: &Endpoint) {
    if ep.out_len < 63 {
        return;
    }
    let Some(h) = open_hid(&ep.path) else {
        return;
    };
    // 名字含 Dongle/Receiver → 目标设备在接收器后面（target=1）
    let target: u8 = if ep.product.to_lowercase().contains("dongle")
        || ep.product.to_lowercase().contains("receiver")
    {
        1
    } else {
        0
    };

    let mut frame = vec![0u8; 63];
    frame[1] = 0x72;
    frame[2] = 2;
    frame[4] = target;
    frame[5] = 7; // getBatteryLevel
    frame[6] = 1;
    let sum: u32 = frame[1..].iter().map(|b| *b as u32).sum();
    frame[0] = (sum & 0xff) as u8;

    let mut wire = vec![0u8; 64];
    wire[0] = 0x08;
    wire[1..].copy_from_slice(&frame);

    println!("  Bitmouse 发送: {}", hex(&wire[..12]));
    for _ in 0..6 {
        while read_report(h, 64, 15).is_some() {}
        if !write_report(h, &wire) {
            println!("  Bitmouse 写入失败");
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
        if let Some(res) = read_report(h, 64, 200) {
            let body: &[u8] = if res.first() == Some(&0x08) { &res[1..] } else { &res[..] };
            if body.len() >= 8 && body[0] == 0x72 && body[1] != 0xff && body[4] == 7 {
                println!("  Bitmouse 命中: 电量 {}% (原始 {})", body[6], hex(&res[..res.len().min(12)]));
                unsafe { let _ = CloseHandle(h); }
                return;
            }
            println!("  Bitmouse -> {}", hex(&res[..res.len().min(12)]));
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 遍历命令字，每次发送后连读多次，高亮可能的电量值。
fn scan_all(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开（可能被厂商软件独占）");
        return;
    };
    let len = ep.out_len as usize;
    // 目标值：鼠标 80% = 0x50，键盘 63% = 0x3F
    let targets = [0x50u8, 0x3Fu8];

    for cmd in 1..=0x20u8 {
        let mut r = vec![0u8; len];
        r[0] = 0x08;
        r[1] = cmd;
        let sum = r[..len - 1].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        r[len - 1] = 0x55u8.wrapping_sub(sum);

        if !write_report(h, &r) {
            println!("  cmd {:02X}: 写入失败", cmd);
            continue;
        }

        let mut seen = Vec::new();
        for _ in 0..2 {
            if let Some(res) = read_report(h, len, 220) {
                if res.iter().any(|b| *b != 0) {
                    seen.push(res);
                }
            }
        }
        if seen.is_empty() {
            continue;
        }

        for res in seen {
            let head = hex(&res[..res.len().min(12)]);
            let hits = res
                .iter()
                .enumerate()
                .filter(|(_, b)| targets.contains(*b))
                .map(|(i, b)| format!("[{}]={}({})", i, b, if *b == 0x50 { "80%?" } else { "63%?" }))
                .collect::<Vec<_>>()
                .join(" ");
            let mark = if hits.is_empty() { String::new() } else { format!("  ★ {}", hits) };
            println!("  cmd {:02X} -> {}{}", cmd, head, mark);
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 连发 STATUS 多次，确认电量字段稳定。
fn read_battery_repeat(ep: &Endpoint, times: u32) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };
    let len = ep.out_len as usize;
    for i in 0..times {
        let mut r = vec![0u8; len];
        r[0] = 0x08;
        r[1] = 0x03;
        let sum = r[..len - 1].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        r[len - 1] = 0x55u8.wrapping_sub(sum);
        if write_report(h, &r) {
            if let Some(res) = read_report(h, len, 900) {
                println!(
                    "  #{} resp: {}",
                    i + 1,
                    hex(&res[..res.len().min(17)])
                );
            } else {
                println!("  #{} 超时", i + 1);
            }
        } else {
            println!("  #{} 写入失败", i + 1);
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 只读不发，观察设备主动上报的包。
fn listen(ep: &Endpoint, ms: u64) {
    let Some(h) = open_hid(&ep.path) else {
        return;
    };
    println!("  监听 {}ms ...", ms);
    let deadline = std::time::Instant::now() + Duration::from_millis(ms);
    let len = ep.in_len.max(ep.out_len) as usize;
    while std::time::Instant::now() < deadline {
        if let Some(res) = read_report(h, len, 400) {
            println!("    <- {}", hex(&res[..res.len().min(20)]));
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 只发 STATUS(0x03) / POWER(0x04)，打印完整报文，确认字段偏移。
fn probe_status(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };
    let len = ep.out_len as usize;

    for cmd in [0x03u8, 0x04u8, 0x03u8] {
        let mut r = vec![0u8; len];
        r[0] = 0x08;
        r[1] = cmd;
        let sum = r[..len - 1].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        r[len - 1] = 0x55u8.wrapping_sub(sum);

        println!("  发送 cmd {:02X}: {}", cmd, hex(&r[..len.min(17)]));
        if !write_report(h, &r) {
            println!("    写入失败");
            continue;
        }
        for attempt in 0..3 {
            match read_report(h, len, 900) {
                Some(res) => println!(
                    "    第{}次回复[{}]: {}",
                    attempt + 1,
                    res.len(),
                    hex(&res[..res.len().min(17)])
                ),
                None => {
                    println!("    第{}次: 超时", attempt + 1);
                    break;
                }
            }
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 按 hid-pulsar 的方式填写校验和：`[16] = 0x55 - sum([0..16])`。
fn scan_commands(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  打不开设备");
        return;
    };
    let len = ep.out_len as usize;
    println!("  报文长度 {}，逐条扫描命令字：", len);

    for cmd in 1..=0x40u8 {
        let mut r = vec![0u8; len];
        r[0] = 0x08;
        r[1] = cmd;
        let sum = r[..len - 1]
            .iter()
            .fold(0u8, |a, b| a.wrapping_add(*b));
        r[len - 1] = 0x55u8.wrapping_sub(sum);

        if !write_report(h, &r) {
            continue;
        }
        if let Some(res) = read_report(h, len, 250) {
            if res.iter().all(|b| *b == 0) {
                continue;
            }
            let head = hex(&res[..res.len().min(12)]);
            // 找 1..=100 的字节，很可能是电量
            let cand = res
                .iter()
                .enumerate()
                .filter(|(_, b)| **b >= 1 && **b <= 100)
                .map(|(i, b)| format!("[{}]={}", i, b))
                .collect::<Vec<_>>()
                .join(" ");
            println!("  cmd {:02X} -> {}   候选: {}", cmd, head, cand);
        }
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 协议 1：17 字节，`[1]=0x04 [16]=0x49`。
fn try_protocol1(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        println!("  协议1: 打不开设备");
        return;
    };

    let mut report = vec![0u8; 17];
    report[0] = 0x08;
    report[1] = 0x04;
    report[16] = 0x49;

    if !write_report(h, &report) {
        println!("  协议1: 写入失败");
        unsafe { let _ = CloseHandle(h); }
        return;
    }

    match read_report(h, 17, 400) {
        Some(res) => {
            println!(
                "  协议1: resp[{}] {}",
                res.len(),
                hex(&res[..res.len().min(18)])
            );
            if res.len() >= 8 && res[6] <= 100 {
                println!("  协议1 命中 → 电量 {}% 有线={}", res[6], res[7] != 0);
            }
        }
        None => println!("  协议1: 无回复（设备休眠？请动一下鼠标）"),
    }
    unsafe { let _ = CloseHandle(h); }
}

/// 协议 2：64 字节，无线用 0x7D。
fn try_protocol2(ep: &Endpoint) {
    let Some(h) = open_hid(&ep.path) else {
        return;
    };

    let mut report = vec![0u8; 64];
    report[0] = 0x08;
    report[1] = 0x7D;
    report[2] = 0x72;
    report[3] = 0x02;
    report[5] = 0x01;
    report[6] = 0x07;
    report[7] = 0x01;

    if !write_report(h, &report) {
        println!("  协议2: 写入失败");
        unsafe { let _ = CloseHandle(h); }
        return;
    }

    match read_report(h, 64, 400) {
        Some(res) => {
            println!(
                "  协议2: resp[{}] {}",
                res.len(),
                hex(&res[..res.len().min(16)])
            );
            if res.len() >= 8 && res[1] == 0x72 && res[5] == 0x07 {
                println!("  协议2 命中 → 电量 {}%", res[7]);
            }
        }
        None => println!("  协议2: 无回复（设备休眠？请动一下鼠标）"),
    }
    unsafe { let _ = CloseHandle(h); }
}

fn write_report(h: HANDLE, buf: &[u8]) -> bool {
    unsafe {
        let mut ov = OVERLAPPED::default();
        let ev = windows::Win32::System::Threading::CreateEventW(None, true, false, PCWSTR::null());
        let Ok(ev) = ev else { return false };
        ov.hEvent = ev;

        let mut written = 0u32;
        let ok = WriteFile(h, Some(buf), Some(&mut written), Some(&mut ov)).is_ok();
        let mut done = ok;
        if !ok {
            let err = GetLastError();
            if err == ERROR_IO_PENDING {
                if WaitForSingleObject(ev, 500) == WAIT_OBJECT_0 {
                    done = GetOverlappedResult(h, &ov, &mut written, false).is_ok();
                }
            }
        }
        let _ = CloseHandle(ev);
        done
    }
}

fn read_report(h: HANDLE, len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut buf = vec![0u8; len];
        let mut ov = OVERLAPPED::default();
        let ev = windows::Win32::System::Threading::CreateEventW(None, true, false, PCWSTR::null());
        let Ok(ev) = ev else { return None };
        ov.hEvent = ev;

        let mut read = 0u32;
        let mut ok = ReadFile(h, Some(&mut buf), Some(&mut read), Some(&mut ov)).is_ok();
        if !ok {
            let err = GetLastError();
            if err == ERROR_IO_PENDING {
                if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                    ok = GetOverlappedResult(h, &ov, &mut read, false).is_ok();
                }
            }
        }
        let _ = CloseHandle(ev);
        if ok && read > 0 {
            buf.truncate(read as usize);
            std::thread::sleep(Duration::from_millis(0));
            Some(buf)
        } else {
            None
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{:02X}", x))
        .collect::<Vec<_>>()
        .join(" ")
}
