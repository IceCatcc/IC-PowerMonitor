use serde::Serialize;
use tauri::{AppHandle, State};

use crate::model::Device;
use crate::settings::Settings;
use crate::tray;
use crate::AppState;

#[tauri::command]
pub fn list_devices(state: State<AppState>) -> Vec<Device> {
    state.monitor.snapshot()
}

#[tauri::command]
pub fn refresh_devices(state: State<AppState>) {
    state.monitor.trigger();
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings.read().clone()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Settings {
    state.monitor.set_interval(settings.poll_interval_secs);
    *state.settings.write() = settings.clone();
    settings.save(&app);
    tray::sync(&app);
    crate::panel::sync(&app);
    // 面板/浮层/菜单都是独立 webview，需要显式广播才能跟着换主题
    let _ = tauri::Emitter::emit(&app, "settings://changed", &settings);
    settings
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub priority: u16,
}

#[tauri::command]
pub fn get_providers() -> Vec<ProviderInfo> {
    crate::core::registry::get()
        .map(|reg| {
            reg.providers()
                .iter()
                .map(|p| ProviderInfo {
                    id: p.id().to_string(),
                    name: p.display_name().to_string(),
                    priority: p.priority(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    tray::show_window(&app);
}

// ---------------- 任务栏面板 ----------------

/// 前端测量出内容宽度后上报，面板据此自适应。
#[tauri::command]
pub fn set_panel_width(app: AppHandle, width: f32) {
    crate::panel::set_panel_width(&app, width);
}

#[tauri::command]
pub fn set_popup_height(app: AppHandle, height: f32) {
    crate::panel::set_popup_height(&app, height);
}

#[tauri::command]
pub fn show_device_popup(app: AppHandle) {
    crate::panel::show_popup(&app);
}

#[tauri::command]
pub fn hide_device_popup(app: AppHandle) {
    crate::panel::hide_popup(&app);
}

#[tauri::command]
pub fn schedule_hide_popup(app: AppHandle) {
    crate::panel::schedule_hide_popup(&app);
}

#[tauri::command]
pub fn cancel_hide_popup() {
    crate::panel::cancel_hide_popup();
}

#[tauri::command]
pub fn show_panel_menu(app: AppHandle) {
    crate::panel::show_menu(&app);
}

#[tauri::command]
pub fn panel_menu_action(app: AppHandle, action: String) {
    crate::panel::handle_menu(&app, &action);
}

/// 主界面可见时用 2s 快轮询，隐藏时回到设置里的间隔。
#[tauri::command]
pub fn set_poll_interval(state: State<AppState>, secs: u64) {
    state.monitor.set_interval(secs);
    state.monitor.trigger();
}

#[tauri::command]
pub fn set_menu_height(app: AppHandle, height: f32) {
    crate::panel::set_menu_height(&app, height);
}

#[tauri::command]
pub fn hide_panel_menu(app: AppHandle) {
    crate::panel::hide_menu(&app);
}

#[tauri::command]
pub fn toggle_taskbar_panel(app: AppHandle, state: State<AppState>) -> bool {
    let enabled = {
        let mut s = state.settings.write();
        s.panel_enabled = !s.panel_enabled;
        s.panel_enabled
    };
    let snapshot = state.settings.read().clone();
    snapshot.save(&app);
    crate::panel::sync(&app);
    enabled
}
