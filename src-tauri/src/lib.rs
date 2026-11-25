mod autostart;
#[cfg(windows)]
pub mod ai;
mod commands;
mod debug;
pub mod core;
pub mod icon;
pub mod model;
mod panel;
pub mod providers;
pub mod settings;
mod tray;

use std::sync::Arc;

use parking_lot::RwLock;
use tauri::{Emitter, Manager};

pub struct AppState {
    pub monitor: core::monitor::Monitor,
    pub settings: RwLock<settings::Settings>,
}

pub fn run() {
    tauri::Builder::default()
        // 单例：第二个实例直接退出，并把已有主窗唤到前面
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            tray::show_window(app);
        }))
        .invoke_handler(tauri::generate_handler![
            commands::list_devices,
            commands::refresh_devices,
            commands::get_settings,
            commands::save_settings,
            commands::get_providers,
            commands::device_capabilities,
            commands::set_device_capability,
            commands::show_main_window,
            commands::set_panel_width,
            commands::set_popup_height,
            commands::show_device_popup,
            commands::hide_device_popup,
            commands::schedule_hide_popup,
            commands::cancel_hide_popup,
            commands::show_panel_menu,
            commands::panel_menu_action,
            commands::hide_panel_menu,
            commands::set_menu_height,
            debug::hid_endpoints,
            debug::hid_exchange,
            commands::toggle_taskbar_panel,
            commands::ai_get_settings,
            commands::ai_save_settings,
            commands::ai_collect,
            commands::ai_generate,
            commands::ai_apply,
            commands::ai_skill_doc,
        ])
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id.starts_with("panel-") {
                panel::handle_menu(app, id);
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let cfg = settings::Settings::load(&handle);

            let registry = Arc::new(core::registry::Registry::new(providers::all()));
            core::registry::install(registry);

            // 外部 agent / 用户改 adapters/ 里的脚本后自动热重载
            #[cfg(windows)]
            providers::script::spawn_watcher();

            // 配置文件里声明了自启但注册表被清理过时，启动时补一次
            autostart::apply(cfg.autostart);

            let monitor = core::monitor::create(cfg.poll_interval_secs);

            if cfg.start_minimized {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }

            app.manage(AppState {
                monitor,
                settings: RwLock::new(cfg.clone()),
            });

            tray::init(&handle)?;
            panel::init(&handle)?;
            panel::install_context_hook(&handle);
            tray::sync(&handle);
            panel::sync(&handle);

            {
                let state = handle.state::<AppState>();
                let h = handle.clone();
                state.monitor.set_hook(Arc::new(move |_devices| {
                    tray::sync(&h);
                    let _ = h.emit("devices://refreshed", ());
                }));
                // 每轮都重新定位面板：任务栏图标增减会改变任务栏布局，
                // 面板若只在数据变化时重定位就会与图标重叠。
                let h2 = handle.clone();
                state.monitor.set_tick_hook(Arc::new(move |_devices| {
                    panel::sync(&h2);
                }));
                state.monitor.start(handle.clone());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // 主界面显示/隐藏时立刻切换轮询节奏，不用等下一轮超时
            if window.label() == "main" {
                if let tauri::WindowEvent::Focused(focused) = event {
                    if *focused {
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            state.monitor.trigger();
                        }
                    }
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let handle = window.app_handle();
                let close_to_tray = handle
                    .try_state::<AppState>()
                    .map(|s| s.settings.read().close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
