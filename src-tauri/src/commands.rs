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
    let autostart_changed = state.settings.read().autostart != settings.autostart;
    state.monitor.set_interval(settings.poll_interval_secs);
    *state.settings.write() = settings.clone();
    settings.save(&app);
    if autostart_changed {
        crate::autostart::apply(settings.autostart);
    }
    tray::sync(&app);
    crate::panel::sync(&app);
    // 面板/浮层/菜单都是独立 webview，需要显式广播才能跟着换主题
    let _ = tauri::Emitter::emit(&app, "settings://changed", &settings);
    settings
}

/// 设备能力 + 当前值，供右键设置面板渲染。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCapsInfo {
    pub caps: Vec<crate::model::DeviceCapability>,
    pub values: std::collections::HashMap<String, f64>,
}

#[tauri::command]
pub fn device_capabilities(id: String, state: State<AppState>) -> DeviceCapsInfo {
    let values = state
        .settings
        .read()
        .capability_values
        .get(&id)
        .cloned()
        .unwrap_or_default();

    let caps = crate::core::registry::get()
        .and_then(|r| r.device_provider(&id))
        .map(|(p, dev)| p.capabilities(&dev))
        .unwrap_or_default();

    DeviceCapsInfo { caps, values }
}

/// 保存能力值并尝试下发。返回值 = 适配器是否真正下发了（当前普遍为 false）。
#[tauri::command]
pub fn set_device_capability(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    cap_id: String,
    value: f64,
) -> bool {
    let applied = crate::core::registry::get()
        .and_then(|r| r.device_provider(&id))
        .map(|(p, dev)| p.apply_capability(&dev, &cap_id, value))
        .unwrap_or(false);

    {
        let mut s = state.settings.write();
        s.capability_values
            .entry(id)
            .or_default()
            .insert(cap_id, value);
        let snapshot = s.clone();
        drop(s);
        snapshot.save(&app);
    }
    applied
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

// ---------------- AI 适配器生成 ----------------

#[cfg(windows)]
use crate::settings::AiSettings;

#[cfg(windows)]
#[tauri::command]
pub fn ai_get_settings(state: State<AppState>) -> AiSettings {
    state.settings.read().ai.clone()
}

#[cfg(windows)]
#[tauri::command]
pub fn ai_save_settings(app: AppHandle, state: State<AppState>, ai: AiSettings) -> AiSettings {
    state.settings.write().ai = ai.clone();
    let snapshot = state.settings.read().clone();
    snapshot.save(&app);
    ai
}

#[cfg(windows)]
#[tauri::command]
pub fn ai_collect() -> serde_json::Value {
    crate::ai::probe_json()
}

/// 生成适配器脚本（含试运行与自动迭代）。LLM 调用可能耗时 1-2 分钟。
#[cfg(windows)]
#[tauri::command]
pub async fn ai_generate(
    state: State<'_, AppState>,
    args: crate::ai::GenerateArgs,
) -> Result<crate::ai::GenerateResult, String> {
    let config = state.settings.read().ai.clone();
    let result = tauri::async_runtime::spawn_blocking(move || crate::ai::generate(&config, &args))
        .await
        .map_err(|e| format!("任务异常: {e}"))?;
    Ok(result)
}

/// 校验脚本并写入 adapters/ 目录，触发热重载。
/// 外部 agent Skill 全文，供开发者页展示与下载。
#[cfg(windows)]
#[tauri::command]
pub fn ai_skill_doc() -> &'static str {
    crate::ai::skill_doc()
}

#[cfg(windows)]
#[tauri::command]
pub fn ai_apply(script: String) -> Result<serde_json::Value, String> {
    let (id, replaced, providers) = crate::ai::apply(&script)?;
    Ok(serde_json::json!({
        "id": id,
        "replaced": replaced,
        "providers": providers,
    }))
}
