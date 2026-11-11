//! 任务栏电量面板。
//!
//! 通过 `SetParent` 把面板窗口挂进 `Shell_TrayWnd`，成为任务栏的子窗口：
//! 跟着任务栏走、被任务栏裁剪，视觉上与任务栏是一体的（DeskBand 在 Win11 已废弃，
//! 这是目前唯一通用的做法）。定位用父窗口客户区坐标，因此顶/底/左/右四种任务栏
//! 布局、多分辨率、DPI 缩放都能自动适配。
//!
//! 若 `SetParent` 失败（罕见），退回屏幕坐标贴靠。

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::settings::{PanelAlign, Settings};
use crate::AppState;

pub const PANEL_LABEL: &str = "taskbar-panel";
pub const POPUP_LABEL: &str = "taskbar-popup";
pub const MENU_LABEL: &str = "taskbar-menu";

static PANEL_WIDTH: AtomicU32 = AtomicU32::new(0);
static POPUP_HEIGHT: AtomicU32 = AtomicU32::new(0);
static ATTACHED: AtomicBool = AtomicBool::new(false);
/// 菜单展开期间抑制悬浮列表，避免两个浮层叠在一起
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// 浮层是否展开（自己维护，避免 is_visible 在无焦点窗口上不可靠）
static POPUP_OPEN: AtomicBool = AtomicBool::new(false);
/// 上一次左键点击（时间 + 坐标），用于识别双击
static LAST_LEFT: parking_lot::Mutex<Option<(std::time::Instant, i32, i32)>> =
    parking_lot::Mutex::new(None);

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    build(app, PANEL_LABEL, 620.0, 26.0, "index.html?view=panel", true)?;
    build(app, POPUP_LABEL, 232.0, 220.0, "index.html?view=popup", true)?;
    // 菜单要能获焦：失焦即视为"点了外面"，比轮询光标可靠
    build(app, MENU_LABEL, 176.0, 190.0, "index.html?view=menu", false)?;
    Ok(())
}

fn build(
    app: &AppHandle,
    label: &str,
    w: f64,
    h: f64,
    url: &'static str,
    no_activate: bool,
) -> tauri::Result<WebviewWindow> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(label)
        .inner_size(w, h)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false)
        .build()?;

    apply_ex_style(label, no_activate);
    Ok(win)
}

/// 统一设置扩展样式：始终从 Alt+Tab 隐藏；`no_activate` 时额外禁止抢焦点。
fn apply_ex_style(title: &str, no_activate: bool) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowW, GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        };
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(t.as_ptr())) {
                if !hwnd.is_invalid() {
                    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    let mut flags = WS_EX_TOOLWINDOW.0 as isize;
                    if no_activate {
                        flags |= WS_EX_NOACTIVATE.0 as isize;
                    }
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | flags);
                }
            }
        }
    }
}

pub fn sync(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.settings.read().clone();
    let devices = state.monitor.snapshot();

    let Some(panel) = app.get_webview_window(PANEL_LABEL) else {
        return;
    };

    let visible = settings.panel_enabled && (!devices.is_empty() || !settings.panel_devices.is_empty());

    if !visible {
        let _ = panel.hide();
        hide_popup(app);
        return;
    }

    let width = panel_width(&settings);
    let height = panel_height();

    #[cfg(windows)]
    {
        if place_attached(&panel, width, height, &settings) {
            let _ = panel.show();
            return;
        }
    }

    // 退路：屏幕坐标贴靠（未能成为任务栏子窗口时）
    let _ = panel.set_size(LogicalSize::new(width as f64, height as f64));
    if let Some((x, y)) = compute_position(&panel, width, height, &settings) {
        let _ = panel.set_position(PhysicalPosition::new(x, y));
    }
    let _ = panel.show();
}

fn panel_width(settings: &Settings) -> u32 {
    let w = PANEL_WIDTH.load(Ordering::Relaxed);
    if w > 0 {
        return w;
    }
    let n = settings.panel_devices.len().max(1) as u32;
    (n * 118 + 14).clamp(90, 900)
}

fn panel_height() -> u32 {
    #[cfg(windows)]
    {
        if let Some(m) = metrics() {
            // 与任务栏等高，内容在窗口内 flex 居中 → 与任务栏中轴严格对齐
            let h = (m.bottom - m.top) as f32;
            return h.clamp(20.0, 64.0) as u32;
        }
    }
    26
}

pub fn set_panel_width(app: &AppHandle, width: f32) {
    let w = width.clamp(60.0, 900.0).round() as u32;
    if PANEL_WIDTH.swap(w, Ordering::Relaxed) != w {
        sync(app);
    }
}

fn compute_position(
    win: &WebviewWindow,
    width: u32,
    height: u32,
    settings: &Settings,
) -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        let m = metrics()?;
        let scale = win.scale_factor().unwrap_or(1.0);
        let w = (width as f64 * scale).round() as i32;
        let h = (height as f64 * scale).round() as i32;
        let off = (settings.panel_offset as f64 * scale).round() as i32;

        let x = match settings.panel_align {
            PanelAlign::Right => m.notify_left - 6 - w - off,
            PanelAlign::Center => (m.left + m.right) / 2 - w / 2 - off,
            PanelAlign::Left => m.left + 6 + off,
        };
        let y = m.top + ((m.bottom - m.top) - h) / 2;
        Some((x.max(m.left), y))
    }
    #[cfg(not(windows))]
    {
        let _ = (win, width, height, settings);
        None
    }
}

// ---------------- 嵌入任务栏 ----------------

/// 面板在屏幕坐标系下的矩形 `(x, y, w, h)`。
///
/// 面板嵌进任务栏后 `outer_position()` 返回的是父窗口客户区坐标，不能直接用来
/// 定位浮层，所以统一由任务栏几何推导。
#[cfg(windows)]
fn panel_screen_rect(settings: &Settings, scale: f64) -> Option<(i32, i32, i32, i32)> {
    let m = metrics()?;
    let w = (panel_width(settings) as f64 * scale).round() as i32;
    let h = (panel_height() as f64 * scale).round() as i32;
    let off = (settings.panel_offset as f64 * scale).round() as i32;
    let x = match settings.panel_align {
        PanelAlign::Right => m.notify_left - 6 - w - off,
        PanelAlign::Center => (m.left + m.right) / 2 - w / 2 - off,
        PanelAlign::Left => m.left + 6 + off,
    };
    let y = m.top + ((m.bottom - m.top) - h) / 2;
    Some((x.max(m.left), y, w, h))
}

#[cfg(windows)]
fn place_attached(panel: &WebviewWindow, width: u32, height: u32, settings: &Settings) -> bool {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongPtrW, SetParent, SetWindowLongPtrW, SetWindowPos, GWL_STYLE,
        HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_CHILD, WS_POPUP,
    };

    let Some(m) = metrics() else {
        eprintln!("[panel] attach: no metrics");
        return false;
    };
    // 只取 Shell_TrayWnd：它是稳定的系统窗口类名。
    // 面板句柄直接问 Tauri 要，避免依赖窗口标题（WebView2 可能改写标题）。
    let Some(tray_hwnd) = find_class_hwnd("Shell_TrayWnd") else {
        eprintln!("[panel] attach: no tray hwnd");
        return false;
    };
    let Some(panel_hwnd) = native_hwnd(panel) else {
        eprintln!("[panel] attach: no panel hwnd");
        return false;
    };

    let scale = panel.scale_factor().unwrap_or(1.0);
    let w = (width as f64 * scale).round() as i32;
    let h = (height as f64 * scale).round() as i32;
    let Some((sx, sy, _, _)) = panel_screen_rect(settings, scale) else {
        return false;
    };
    let _ = m;

    unsafe {
        if !ATTACHED.load(Ordering::Relaxed) {
            let style = GetWindowLongPtrW(panel_hwnd, GWL_STYLE);
            SetWindowLongPtrW(
                panel_hwnd,
                GWL_STYLE,
                (style & !(WS_POPUP.0 as isize)) | WS_CHILD.0 as isize,
            );
            let _ = SetParent(panel_hwnd, tray_hwnd);
            ATTACHED.store(true, Ordering::Relaxed);
        }

        let mut pt = POINT { x: sx, y: sy };
        let _ = ScreenToClient(tray_hwnd, &mut pt);

        let mut cr = RECT::default();
        let _ = GetClientRect(tray_hwnd, &mut cr);
        let x = pt.x.clamp(0, (cr.right - w).max(0));

        let ok = SetWindowPos(
            panel_hwnd,
            HWND_TOP,
            x,
            pt.y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        )
        .is_ok();
        *HIT_RECT.lock() = Some((sx, sy, w, h));
        if !ok {
            eprintln!("[panel] SetWindowPos failed");
        }
        ok
    }
}

/// 把 Tauri 的窗口句柄转成本地 `windows` crate 的 HWND。
///
/// Tauri 与其依赖的 windows crate 版本不同，`HWND` 类型不互通；两者都是
/// 单个指针大小的包装，按原始值重建即可。
#[cfg(windows)]
fn native_hwnd(win: &WebviewWindow) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::HWND;
    let h = win.hwnd().ok()?;
    debug_assert_eq!(
        std::mem::size_of_val(&h),
        std::mem::size_of::<HWND>(),
        "HWND 表示不一致"
    );
    let raw: isize = unsafe { std::mem::transmute_copy(&h) };
    (raw != 0).then(|| HWND(raw as *mut core::ffi::c_void))
}

#[cfg(windows)]
fn find_class_hwnd(class: &str) -> Option<windows::Win32::Foundation::HWND> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let c: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let h = FindWindowW(PCWSTR(c.as_ptr()), PCWSTR::null()).ok()?;
        (!h.is_invalid()).then_some(h)
    }
}


// ---------------- 悬浮列表 ----------------

pub fn show_popup(app: &AppHandle) {
    if MENU_OPEN.load(Ordering::Relaxed) {
        let menu_visible = app
            .get_webview_window(MENU_LABEL)
            .and_then(|m| m.is_visible().ok())
            .unwrap_or(false);
        if menu_visible {
            return;
        }
        // 标志残留（菜单被系统隐藏等），复位后继续
        MENU_OPEN.store(false, Ordering::Relaxed);
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.settings.read().clone();
    if !settings.tooltip_all_devices {
        return;
    }
    let Some(popup) = app.get_webview_window(POPUP_LABEL) else {
        return;
    };
    let Some(panel) = app.get_webview_window(PANEL_LABEL) else {
        return;
    };

    let _ = panel;
    let h = POPUP_HEIGHT.load(Ordering::Relaxed).max(60);
    let _ = popup.set_size(LogicalSize::new(232.0, h as f64));

    #[cfg(windows)]
    {
        let scale = popup.scale_factor().unwrap_or(1.0);
        if let Some((px, py, pw, _)) = panel_screen_rect(&settings, scale) {
            let popup_w = (232.0 * scale).round() as i32;
            let ph = (h as f64 * scale).round() as i32;
            // 与面板水平中心对齐，并确保不越出屏幕
            let screen_w = metrics().map(|m| m.right).unwrap_or(1920);
            let center = px + pw / 2;
            let x = (center - popup_w / 2).clamp(0, (screen_w - popup_w).max(0));
            let y = (py - ph - 4).max(0);
            let _ = popup.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = popup.show();
    POPUP_OPEN.store(true, Ordering::Relaxed);
}

/// 左键点击：面板上切换浮层；浮层内放行；其余位置关闭浮层。
pub fn handle_left_click(app: &AppHandle, x: i32, y: i32) {
    let Some(popup) = app.get_webview_window(POPUP_LABEL) else {
        return;
    };
    let visible = POPUP_OPEN.load(Ordering::Relaxed);

    // 点在浮层内部：交给浮层自己处理
    if visible {
        if let (Ok(pos), Ok(size)) = (popup.outer_position(), popup.outer_size()) {
            if x >= pos.x
                && x <= pos.x + size.width as i32
                && y >= pos.y
                && y <= pos.y + size.height as i32
            {
                return;
            }
        }
    }

    let on_panel = {
        let guard = HIT_RECT.lock();
        match *guard {
            Some((px, py, pw, ph)) => x >= px && x <= px + pw && y >= py && y <= py + ph,
            None => false,
        }
    };

    if on_panel {
        // 双击面板 → 打开主界面
        let now = std::time::Instant::now();
        let is_double = {
            let mut g = LAST_LEFT.lock();
            let d = match *g {
                Some((t, lx, ly)) => {
                    now.duration_since(t).as_millis() <= 400
                        && (x - lx).abs() <= 6
                        && (y - ly).abs() <= 6
                }
                None => false,
            };
            *g = Some((now, x, y));
            d
        };
        if is_double {
            hide_popup(app);
            crate::tray::show_window(app);
            return;
        }
    }

    if on_panel {
        if visible {
            hide_popup(app);
        } else {
            show_popup(app);
        }
    } else if visible {
        hide_popup(app);
    }
}

pub fn hide_popup(app: &AppHandle) {
    POPUP_OPEN.store(false, Ordering::Relaxed);
    if let Some(popup) = app.get_webview_window(POPUP_LABEL) {
        let _ = popup.hide();
    }
}

static HIDE_GEN: AtomicU32 = AtomicU32::new(0);

pub fn schedule_hide_popup(app: &AppHandle) {
    let gen = HIDE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(380));
        if HIDE_GEN.load(Ordering::SeqCst) == gen {
            hide_popup(&app);
        }
    });
}

pub fn cancel_hide_popup() {
    HIDE_GEN.fetch_add(1, Ordering::SeqCst);
}

pub fn set_popup_height(app: &AppHandle, height: f32) {
    let h = height.clamp(48.0, 520.0).round() as u32;
    if POPUP_HEIGHT.swap(h, Ordering::Relaxed) != h {
        show_popup(app);
    }
}

// ---------------- 右键菜单 ----------------

/// 面板当前占据的屏幕矩形，供全局钩子做命中判断。
static HIT_RECT: parking_lot::Mutex<Option<(i32, i32, i32, i32)>> = parking_lot::Mutex::new(None);
static HOOK_APP: parking_lot::Mutex<Option<AppHandle>> = parking_lot::Mutex::new(None);

/// 面板被塞进任务栏后是 `WS_EX_NOACTIVATE` 的子窗口，WebView2 收不到右键，
/// 因此装一个全局低级鼠标钩子：命中面板矩形时自己弹菜单。
pub fn install_context_hook(app: &AppHandle) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, MSG, WH_MOUSE_LL,
        };

        *HOOK_APP.lock() = Some(app.clone());

        std::thread::Builder::new()
            .name("panel-ctx-hook".into())
            .spawn(|| unsafe {
                match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) {
                    Ok(_) => eprintln!("[panel] ctx hook installed"),
                    Err(e) => {
                        eprintln!("[panel] ctx hook install failed: {}", e);
                        return;
                    }
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();
    }
    #[cfg(not(windows))]
    {
        let _ = app;
    }
}

#[cfg(windows)]
unsafe extern "system" fn mouse_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_LBUTTONUP, WM_RBUTTONUP,
    };

    let is_right = wparam.0 == WM_RBUTTONUP as usize;
    let is_left = wparam.0 == WM_LBUTTONUP as usize;

    if code >= 0 && (is_right || is_left) {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let p = info.pt;
        let inside = {
            let guard = HIT_RECT.lock();
            match *guard {
                Some((x, y, w, h)) => p.x >= x && p.x <= x + w && p.y >= y && p.y <= y + h,
                None => false,
            }
        };

        // 左键即使没命中面板也要分发：浮层展开时用来判断"点了外面"
        let need_dispatch = inside
            || (!is_right && POPUP_OPEN.load(Ordering::Relaxed));

        if need_dispatch {
            if let Some(app) = HOOK_APP.lock().clone() {
                let a = app.clone();
                let _ = if is_right {
                    app.run_on_main_thread(move || show_menu(&a))
                } else {
                    app.run_on_main_thread(move || handle_left_click(&a, p.x, p.y))
                };
            }
        }
    }

    unsafe { CallNextHookEx(None, code, wparam, lparam) as LRESULT }
}

pub const MENU_W: f32 = 176.0;
/// 菜单高度按内容自适应（前端测完上报）
static MENU_H: AtomicU32 = AtomicU32::new(180);

/// 右键菜单：原生菜单在任务栏子窗口上弹不出来（被裁剪/被任务栏压住），
/// 这里用一个独立的小窗口画 HTML 菜单，位置贴在面板正上方。
pub fn show_menu(app: &AppHandle) {
    MENU_OPEN.store(true, Ordering::Relaxed);
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.settings.read().clone();
    hide_popup(app);

    let Some(menu) = app.get_webview_window(MENU_LABEL) else {
        return;
    };

    #[cfg(windows)]
    {
        let scale = menu.scale_factor().unwrap_or(1.0);
        if let Some((px, py, pw, _)) = panel_screen_rect(&settings, scale) {
            let mw = (MENU_W as f64 * scale).round() as i32;
            let mh = ((MENU_H.load(Ordering::Relaxed) as f64) * scale).round() as i32;
            let screen_w = metrics().map(|m| m.right).unwrap_or(1920);
            let x = (px + pw / 2 - mw / 2).clamp(0, (screen_w - mw).max(0));
            let y = (py - mh - 6).max(0);
            let _ = menu.set_position(PhysicalPosition::new(x, y));
        }
    }
    let mh = MENU_H.load(Ordering::Relaxed) as f64;
    let _ = menu.set_size(LogicalSize::new(MENU_W as f64, mh));
    if menu.show().is_err() {
        return;
    }
    let _ = menu.set_focus();
}

/// 前端测量出菜单内容高度后上报，窗口据此贴合内容。
pub fn set_menu_height(app: &AppHandle, height: f32) {
    let h = height.clamp(80.0, 400.0).round() as u32;
    if MENU_H.swap(h, Ordering::Relaxed) != h {
        let Some(menu) = app.get_webview_window(MENU_LABEL) else {
            return;
        };
        if menu.is_visible().unwrap_or(false) {
            show_menu(app);
        }
    }
}

pub fn hide_menu(app: &AppHandle) {
    MENU_OPEN.store(false, Ordering::Relaxed);
    if let Some(menu) = app.get_webview_window(MENU_LABEL) {
        let _ = menu.hide();
    }
}

pub fn handle_menu(app: &AppHandle, id: &str) {
    hide_menu(app);
    match id {
        "panel-open" => crate::tray::show_window(app),
        "panel-refresh" => {
            if let Some(state) = app.try_state::<AppState>() {
                state.monitor.trigger();
            }
        }
        "panel-settings" => {
            crate::tray::show_window(app);
            let _ = app.emit("ui://open-settings", ());
        }
        "panel-hide" => {
            if let Some(state) = app.try_state::<AppState>() {
                {
                    let mut s = state.settings.write();
                    s.panel_enabled = false;
                }
                let snap = state.settings.read().clone();
                snap.save(app);
                sync(app);
            }
        }
        "panel-quit" => app.exit(0),
        _ => {}
    }
}

// ---------------- 任务栏几何 ----------------

#[cfg(windows)]
struct TbMetrics {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    notify_left: i32,
}

#[cfg(windows)]
fn metrics() -> Option<TbMetrics> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetWindowRect};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe {
        let cls = wide("Shell_TrayWnd");
        let tray = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).ok()?;
        if tray.is_invalid() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(tray, &mut rect).ok()?;

        let notify_cls = wide("TrayNotifyWnd");
        let notify = FindWindowExW(tray, None, PCWSTR(notify_cls.as_ptr()), PCWSTR::null()).ok();
        let notify_left = match notify {
            Some(h) if !h.is_invalid() => {
                let mut nr = RECT::default();
                if GetWindowRect(h, &mut nr).is_ok() && nr.left > rect.left {
                    nr.left
                } else {
                    rect.right - 190
                }
            }
            _ => rect.right - 190,
        };

        Some(TbMetrics {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            notify_left,
        })
    }
}
