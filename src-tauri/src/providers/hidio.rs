//! 原始 HID 通道读写（overlapped）。
//!
//! 内置适配器与脚本宿主共用这一套原语 —— 收发语义必须完全一致，
//! 否则同一条协议在内置实现和脚本里表现会不一样。
//!
//! 用 overlapped + 超时读的原因：很多接收器不支持阻塞读，超时后必须
//! `CancelIoEx` 取消未决 IO，否则句柄关不掉、设备会被拖慢。

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 打开 HID 接口。失败返回 None（设备被独占、路径失效等）。
pub fn open(path: &str) -> Option<HANDLE> {
    if path.is_empty() {
        return None;
    }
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

pub fn close(h: HANDLE) {
    unsafe {
        let _ = CloseHandle(h);
    }
}

/// 发送一帧报文。首字节应为 report id。
pub fn write(h: HANDLE, buf: &[u8]) -> bool {
    unsafe {
        let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
            return false;
        };
        let mut ov = OVERLAPPED::default();
        ov.hEvent = ev;

        let mut written = 0u32;
        let ok = WriteFile(h, Some(buf), Some(&mut written), Some(&mut ov)).is_ok();
        let mut done = ok;
        if !ok && GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(ev, 500) == WAIT_OBJECT_0 {
                done = GetOverlappedResult(h, &ov, &mut written, false).is_ok();
            } else {
                // 取消并等待完成，避免 CloseHandle 时仍有未决 IO
                let _ = CancelIoEx(h, Some(&ov));
                let _ = GetOverlappedResult(h, &ov, &mut written, true);
            }
        }
        let _ = CloseHandle(ev);
        done
    }
}

/// 读一帧报文，超时返回 None。
pub fn read(h: HANDLE, len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut buf = vec![0u8; len];
        let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
            return None;
        };
        let mut ov = OVERLAPPED::default();
        ov.hEvent = ev;

        let mut read = 0u32;
        let mut ok = ReadFile(h, Some(&mut buf), Some(&mut read), Some(&mut ov)).is_ok();
        if !ok && GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                ok = GetOverlappedResult(h, &ov, &mut read, false).is_ok();
            } else {
                // 关键：超时后取消未决读，否则 8K 接收器会被拖慢、鼠标卡顿
                let _ = CancelIoEx(h, Some(&ov));
                let _ = GetOverlappedResult(h, &ov, &mut read, true);
                ok = false;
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
