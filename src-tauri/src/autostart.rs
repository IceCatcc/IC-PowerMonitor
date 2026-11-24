//! 开机自启：写 HKCU\Software\Microsoft\Windows\CurrentVersion\Run。
//!
//! 不引第三方插件：一个键值的写入/删除，用 windows crate 直接做，
//! 失败也不影响主流程（最坏情况是不自启）。

#[cfg(windows)]
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "IC-PowerMonitor";

/// 按设置同步自启状态。重复写同一个值没有副作用。
pub fn apply(enable: bool) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
        use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

        let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(std::iter::once(0)).collect();
        let name: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();

        unsafe {
            if !enable {
                let err = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), PCWSTR(name.as_ptr()));
                let _ = err == ERROR_FILE_NOT_FOUND; // 本来就没有，视作成功
                return;
            }

            let Ok(exe) = std::env::current_exe() else {
                return;
            };
            // 路径带空格必须加引号
            let data = format!("\"{}\"", exe.display());
            let mut buf: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
            let err = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(buf.as_ptr().cast()),
                (buf.len() * 2) as u32,
            );
            if err.is_err() {
                eprintln!("[autostart] 写入失败: {:?}", err);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
    }
}
