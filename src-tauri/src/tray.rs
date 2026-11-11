//! 系统托盘：只保留一个入口图标（打开主界面 / 开关任务栏面板）。
//!
//! 面板展示交给任务栏面板（见 `panel.rs`），托盘在这里退化为入口 + 汇总状态。

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::icon::{self, IconSpec};
use crate::model::Device;
use crate::settings::Settings;
use crate::AppState;

const TRAY_ID: &str = "tray-main";
const MENU_SHOW: &str = "menu-show";
const MENU_PANEL: &str = "menu-panel";
const MENU_REFRESH: &str = "menu-refresh";
const MENU_QUIT: &str = "menu-quit";

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().unwrap_or_else(|| {
            icon::render(&IconSpec {
                level: None,
                charging: false,
                style: crate::settings::TrayStyle::Ring,
                show_percent: false,
            })
        }))
        .tooltip("电量监控")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let show = MenuItem::with_id(app, MENU_SHOW, "打开主界面", true, None::<&str>)?;
    let panel = MenuItem::with_id(app, MENU_PANEL, "显示/隐藏任务栏面板", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, MENU_REFRESH, "立即刷新", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "退出", true, None::<&str>)?;
    Menu::with_items(
        app,
        &[
            &show,
            &panel,
            &refresh,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )
}

fn on_menu(app: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id().as_ref() {
        MENU_SHOW => show_window(app),
        MENU_PANEL => {
            if let Some(state) = app.try_state::<AppState>() {
                {
                    let mut s = state.settings.write();
                    s.panel_enabled = !s.panel_enabled;
                }
                let snapshot = state.settings.read().clone();
                snapshot.save(app);
                crate::panel::sync(app);
            }
        }
        MENU_REFRESH => {
            if let Some(state) = app.try_state::<AppState>() {
                state.monitor.trigger();
            }
        }
        MENU_QUIT => app.exit(0),
        _ => {}
    }
}

pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// 设备变化时刷新托盘图标与悬浮提示。
pub fn sync(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.settings.read().clone();
    let devices = state.monitor.snapshot();

    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };

    if !settings.show_tray_icon {
        let _ = tray.set_visible(false);
        return;
    }
    let _ = tray.set_visible(true);
    let _ = tray.set_tooltip(Some(build_tooltip(&devices, &settings).as_str()));

    // 图标反映"最低电量设备"，一眼看出谁该充电
    let lowest = devices
        .iter()
        .filter(|d| d.battery.as_ref().and_then(|b| b.level).is_some())
        .min_by_key(|d| d.battery.as_ref().and_then(|b| b.level).unwrap_or(100));

    let image = match lowest {
        Some(d) => icon::render(&IconSpec {
            level: d.battery.as_ref().and_then(|b| b.level),
            charging: d.battery.as_ref().and_then(|b| b.charging).unwrap_or(false),
            style: settings.tray_style,
            show_percent: settings.tray_show_percent,
        }),
        None => icon::render(&IconSpec {
            level: None,
            charging: false,
            style: settings.tray_style,
            show_percent: false,
        }),
    };
    let _ = tray.set_icon(Some(image));
}

fn build_tooltip(devices: &[Device], settings: &Settings) -> String {
    if devices.is_empty() {
        return "电量监控 · 未发现外设".into();
    }

    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("电量监控 · {} 台设备", devices.len()));

    let list: Vec<&Device> = if settings.tooltip_all_devices {
        devices.iter().collect()
    } else {
        devices.iter().filter(|d| d.online).take(3).collect()
    };

    for d in list.iter().take(12) {
        let pct = match d.battery.as_ref().and_then(|b| b.level) {
            Some(l) => {
                if d.battery.as_ref().and_then(|b| b.charging) == Some(true) {
                    format!("{}% +", l)
                } else {
                    format!("{}%", l)
                }
            }
            None => "--".to_string(),
        };
        lines.push(format!("{}  {}", d.name, pct));
    }
    if list.len() > 12 {
        lines.push(format!("…另有 {} 台", list.len() - 12));
    }

    // Windows tooltip 上限 128 wchar
    let mut text = lines.join("\n");
    if text.chars().count() > 120 {
        text = text.chars().take(119).collect::<String>() + "…";
    }
    text
}
