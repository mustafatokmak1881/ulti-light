use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

struct BridgeState {
    started: AtomicBool,
}

#[derive(Serialize)]
struct SetupStatus {
    setup_done: bool,
    autostart_enabled: bool,
    background_launch: bool,
}

fn setup_marker_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("setup_done"))
}

fn is_setup_done(app: &AppHandle) -> bool {
    setup_marker_path(app)
        .ok()
        .is_some_and(|p| p.is_file())
}

fn mark_setup_done(app: &AppHandle) -> Result<(), String> {
    let path = setup_marker_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, b"1").map_err(|e| e.to_string())
}

fn background_launch() -> bool {
    std::env::args().any(|a| a == "--background")
}

fn ensure_bridge_running(state: &BridgeState) {
    if state.started.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("ulti-bridge".into())
        .spawn(|| {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("ulti-tokio")
                .build()
                .expect("tokio runtime");
            rt.block_on(ulti_light::run_bridge());
        })
        .expect("bridge thread");
}

#[tauri::command]
fn get_setup_status(app: AppHandle) -> Result<SetupStatus, String> {
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    Ok(SetupStatus {
        setup_done: is_setup_done(&app),
        autostart_enabled,
        background_launch: background_launch(),
    })
}

#[tauri::command]
fn complete_setup(
    app: AppHandle,
    state: State<'_, BridgeState>,
    autostart: bool,
) -> Result<(), String> {
    if autostart {
        app.autolaunch()
            .enable()
            .map_err(|e| e.to_string())?;
    } else {
        let _ = app.autolaunch().disable();
    }
    mark_setup_done(&app)?;
    ensure_bridge_running(&state);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    let _ = app.emit("setup-complete", ());
    Ok(())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        app.autolaunch().enable().map_err(|e| e.to_string())?;
    } else {
        app.autolaunch().disable().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn show_main_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let settings = MenuItem::with_id(app, "settings", "Ayarlar", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &quit])?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("uygulama simgesi yok")?;

    TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .tooltip("Ulti Light — arka planda çalışıyor")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "settings" => {
                let _ = show_main_window(app.clone());
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                let _ = show_main_window(app.clone());
            }
        })
        .build(app)?;

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background".into()]),
        ))
        .manage(BridgeState {
            started: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            get_setup_status,
            complete_setup,
            set_autostart,
            show_main_window,
        ])
        .setup(|app| {
            build_tray(app.handle())?;

            let state = app.state::<BridgeState>();
            let setup_done = is_setup_done(app.handle());
            let bg = background_launch();

            if setup_done {
                ensure_bridge_running(&state);
            }

            if let Some(win) = app.get_webview_window("main") {
                if setup_done && bg {
                    let _ = win.hide();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("Ulti Light başlatılamadı");
}
