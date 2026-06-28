mod db;

use std::sync::atomic::{AtomicBool, Ordering};

use db::AppDb;
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use ulti_light::idle_theme::{self, IDLE_THEMES};
use ulti_light::led_brightness::{self, DEFAULT_FX_BRIGHTNESS, DEFAULT_IDLE_BRIGHTNESS};
use ulti_light::serial_link::AutoSerialPort;

struct BridgeState {
    started: AtomicBool,
}

struct AppSerial(AutoSerialPort);

#[derive(Serialize)]
struct SetupStatus {
    setup_done: bool,
    autostart_enabled: bool,
    background_launch: bool,
    idle_theme: u8,
    idle_brightness: u8,
    fx_brightness: u8,
}

#[derive(Serialize)]
struct BrightnessStatus {
    idle: u8,
    fx: u8,
}

#[derive(Serialize)]
struct IdleThemeDto {
    id: u8,
    name: String,
    preview_hex: String,
}

fn load_idle_theme(db: &AppDb) -> u8 {
    let t = db
        .get("idle_theme")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(0);
    let t = idle_theme::clamp_theme(t);
    idle_theme::set(t);
    t
}

fn save_idle_theme(db: &AppDb, theme: u8) -> Result<(), String> {
    let t = idle_theme::clamp_theme(theme);
    db.set("idle_theme", &t.to_string())?;
    idle_theme::set(t);
    Ok(())
}

fn push_idle_theme_to_esp(serial: &AutoSerialPort, theme: u8) -> Result<(), String> {
    let t = idle_theme::clamp_theme(theme);
    idle_theme::set(t);
    let line = idle_theme::wire_line_for(t);
    if serial.send_line_reliable(&line) {
        Ok(())
    } else {
        Err("failed to enqueue theme on serial port".into())
    }
}

fn load_brightness(db: &AppDb, key: &str, default: u8) -> u8 {
    db.get(key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u8>().ok())
        .map(led_brightness::migrate_stored_level)
        .map(led_brightness::clamp_level)
        .unwrap_or(default)
}

fn save_brightness(db: &AppDb, key: &str, level: u8) -> Result<u8, String> {
    let l = led_brightness::clamp_level(level);
    db.set(key, &l.to_string())?;
    Ok(l)
}

fn load_all_brightness(db: &AppDb) -> (u8, u8) {
    let idle = load_brightness(db, "idle_brightness", DEFAULT_IDLE_BRIGHTNESS);
    let fx = load_brightness(db, "fx_brightness", DEFAULT_FX_BRIGHTNESS);
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    (idle, fx)
}

fn push_brightness_to_esp(serial: &AutoSerialPort) -> Result<(), String> {
    let idle = led_brightness::wire_idle_brightness(led_brightness::idle_level());
    let fx = led_brightness::wire_fx_brightness(led_brightness::fx_level());
    if serial.send_line_reliable(&idle) && serial.send_line_reliable(&fx) {
        Ok(())
    } else {
        Err("failed to enqueue brightness on serial port".into())
    }
}

fn is_setup_done(db: &AppDb) -> bool {
    db.get("setup_done")
        .ok()
        .flatten()
        .is_some_and(|v| v == "1")
}

fn mark_setup_done(db: &AppDb) -> Result<(), String> {
    db.set("setup_done", "1")
}

fn background_launch() -> bool {
    std::env::args().any(|a| a == "--background")
}

fn ensure_bridge_running(state: &BridgeState, serial: AutoSerialPort) {
    if state.started.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("ulti-bridge".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("ulti-tokio")
                .build()
                .expect("tokio runtime");
            rt.block_on(ulti_light::run_bridge(serial));
        })
        .expect("bridge thread");
}

#[tauri::command]
fn get_setup_status(app: AppHandle, db: State<'_, AppDb>) -> Result<SetupStatus, String> {
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let idle_theme = load_idle_theme(&db);
    let (idle_brightness, fx_brightness) = load_all_brightness(&db);
    Ok(SetupStatus {
        setup_done: is_setup_done(&db),
        autostart_enabled,
        background_launch: background_launch(),
        idle_theme,
        idle_brightness,
        fx_brightness,
    })
}

#[tauri::command]
fn list_idle_themes() -> Vec<IdleThemeDto> {
    IDLE_THEMES
        .iter()
        .map(|t| IdleThemeDto {
            id: t.id,
            name: t.name.to_string(),
            preview_hex: t.preview_hex.to_string(),
        })
        .collect()
}

#[tauri::command]
fn get_idle_theme(db: State<'_, AppDb>) -> Result<u8, String> {
    Ok(load_idle_theme(&db))
}

#[tauri::command]
fn set_idle_theme(
    db: State<'_, AppDb>,
    serial: State<'_, AppSerial>,
    theme: u8,
) -> Result<u8, String> {
    save_idle_theme(&db, theme)?;
    push_idle_theme_to_esp(&serial.0, theme)?;
    Ok(idle_theme::get())
}

#[tauri::command]
fn get_brightness(db: State<'_, AppDb>) -> Result<BrightnessStatus, String> {
    let (idle, fx) = load_all_brightness(&db);
    Ok(BrightnessStatus { idle, fx })
}

#[tauri::command]
fn set_idle_brightness(
    db: State<'_, AppDb>,
    serial: State<'_, AppSerial>,
    level: u8,
) -> Result<u8, String> {
    let l = save_brightness(&db, "idle_brightness", level)?;
    led_brightness::set_idle_level(l);
    let line = led_brightness::wire_idle_brightness(l);
    if serial.0.send_line_reliable(&line) {
        Ok(l)
    } else {
        Err("failed to enqueue idle brightness on serial port".into())
    }
}

#[tauri::command]
fn set_fx_brightness(
    db: State<'_, AppDb>,
    serial: State<'_, AppSerial>,
    level: u8,
) -> Result<u8, String> {
    let l = save_brightness(&db, "fx_brightness", level)?;
    led_brightness::set_fx_level(l);
    let line = led_brightness::wire_fx_brightness(l);
    if serial.0.send_line_reliable(&line) {
        Ok(l)
    } else {
        Err("failed to enqueue effects brightness on serial port".into())
    }
}

#[tauri::command]
fn reset_brightness_defaults(
    db: State<'_, AppDb>,
    serial: State<'_, AppSerial>,
) -> Result<BrightnessStatus, String> {
    let idle = save_brightness(&db, "idle_brightness", DEFAULT_IDLE_BRIGHTNESS)?;
    let fx = save_brightness(&db, "fx_brightness", DEFAULT_FX_BRIGHTNESS)?;
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    push_brightness_to_esp(&serial.0)?;
    Ok(BrightnessStatus { idle, fx })
}

#[tauri::command]
fn complete_setup(
    app: AppHandle,
    state: State<'_, BridgeState>,
    serial: State<'_, AppSerial>,
    db: State<'_, AppDb>,
    autostart: bool,
    idle_theme: u8,
    idle_brightness: u8,
    fx_brightness: u8,
) -> Result<(), String> {
    if autostart {
        app.autolaunch()
            .enable()
            .map_err(|e| e.to_string())?;
    } else {
        let _ = app.autolaunch().disable();
    }
    save_idle_theme(&db, idle_theme)?;
    let idle_b = save_brightness(&db, "idle_brightness", idle_brightness)?;
    let fx_b = save_brightness(&db, "fx_brightness", fx_brightness)?;
    led_brightness::set_idle_level(idle_b);
    led_brightness::set_fx_level(fx_b);
    mark_setup_done(&db)?;
    ensure_bridge_running(&state, serial.0.clone());
    push_idle_theme_to_esp(&serial.0, idle_theme)?;
    push_brightness_to_esp(&serial.0)?;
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
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &quit])?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("application icon missing")?;

    TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .tooltip("Ulti Light — running in background")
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
            list_idle_themes,
            get_idle_theme,
            set_idle_theme,
            get_brightness,
            set_idle_brightness,
            set_fx_brightness,
            reset_brightness_defaults,
            complete_setup,
            set_autostart,
            show_main_window,
        ])
        .setup(|app| {
            build_tray(app.handle())?;

            let db = AppDb::open(app.handle())?;
            let theme = load_idle_theme(&db);
            let setup_done = is_setup_done(&db);
            let _ = load_all_brightness(&db);
            app.manage(db);

            let serial = AutoSerialPort::start();
            idle_theme::set(theme);
            let _ = serial.send_line_reliable(&idle_theme::wire_line_for(theme));
            let _ = push_brightness_to_esp(&serial);
            app.manage(AppSerial(serial.clone()));

            let state = app.state::<BridgeState>();
            let bg = background_launch();

            if setup_done {
                ensure_bridge_running(&state, serial);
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
        .expect("failed to start Ulti Light");
}
