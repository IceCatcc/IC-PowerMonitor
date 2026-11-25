//! 应用设置：持久化到 `%APPDATA%\<identifier>\settings.json`。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrayStyle {
    Ring,
    Number,
    Bar,
}

impl Default for TrayStyle {
    fn default() -> Self {
        TrayStyle::Ring
    }
}

/// 任务栏面板的贴靠位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PanelAlign {
    /// 紧贴通知区域左侧（默认，最稳）
    Right,
    /// 任务栏居中
    Center,
    /// 紧贴开始按钮右侧
    Left,
}

impl Default for PanelAlign {
    fn default() -> Self {
        PanelAlign::Right
    }
}

/// AI 适配器生成配置（OpenAI 兼容接口）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiSettings {
    /// base URL，如 https://api.deepseek.com；空 = 官方 OpenAI
    pub endpoint: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 轮询间隔（秒）
    pub poll_interval_secs: u64,
    /// 主题 id：midnight / nord / cyber / paper
    pub theme: String,

    // ---- 任务栏面板 ----
    pub panel_enabled: bool,
    /// 面板中展示的设备 id（顺序即排列顺序）
    pub panel_devices: Vec<String>,
    pub panel_align: PanelAlign,
    pub panel_show_icon: bool,
    pub panel_show_name: bool,
    pub panel_separator: bool,
    /// 双行排列（每列两台），更适合设备较多时压缩宽度
    pub panel_two_rows: bool,
    /// 微调水平偏移（逻辑像素，正数左移）
    pub panel_offset: i32,
    /// 面板高度（逻辑像素），0 = 跟随任务栏
    pub panel_height: u32,

    // ---- 托盘 ----
    pub show_tray_icon: bool,
    pub tray_style: TrayStyle,
    pub tray_show_percent: bool,
    pub tooltip_all_devices: bool,

    // ---- 行为 ----
    pub close_to_tray: bool,
    pub start_minimized: bool,
    /// 开机自动启动（写 HKCU Run 键）
    pub autostart: bool,

    // ---- 设备能力 ----
    /// 设备 id -> (能力 id -> 用户设定的值)。适配器真正下发前的持久层。
    pub capability_values: HashMap<String, HashMap<String, f64>>,

    // ---- AI 适配器生成 ----
    pub ai: AiSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            poll_interval_secs: 10,
            theme: "midnight".into(),
            panel_enabled: true,
            panel_devices: Vec::new(),
            panel_align: PanelAlign::Right,
            panel_show_icon: true,
            panel_show_name: false,
            panel_separator: true,
            panel_two_rows: false,
            panel_offset: 0,
            panel_height: 0,
            show_tray_icon: true,
            tray_style: TrayStyle::Ring,
            tray_show_percent: true,
            tooltip_all_devices: true,
            close_to_tray: true,
            start_minimized: false,
            autostart: false,
            capability_values: HashMap::new(),
            ai: AiSettings::default(),
        }
    }
}

impl Settings {
    fn path(app: &AppHandle) -> Option<std::path::PathBuf> {
        app.path()
            .app_config_dir()
            .ok()
            .map(|d| d.join("settings.json"))
    }

    pub fn load(app: &AppHandle) -> Self {
        let Some(p) = Self::path(app) else {
            return Self::default();
        };
        match std::fs::read_to_string(&p) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, app: &AppHandle) {
        let Some(p) = Self::path(app) else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, raw);
        }
    }
}
