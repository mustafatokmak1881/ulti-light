mod db;
mod firmware_update;

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use db::AppDb;
use firmware_update::{
    flash_bundled_firmware, resolve_firmware_path, run_startup_firmware_gate, sha256_hex_file,
    FirmwarePhase, FirmwareStatus, FirmwareUpdateState, FIRMWARE_DB_KEY,
};
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use ulti_light::games::cs2::{
    color_to_hex, parse_hex_color, wire_gunshot_color, wire_gunshot_random,
    wire_gunshot_random_vivid, DEFAULT_B, DEFAULT_G, DEFAULT_R, DEFAULT_RANDOM,
    DEFAULT_RANDOM_VIVID,
};
use ulti_light::games::cs2::install_gsi_cfg;
use ulti_light::idle_theme::{self, IDLE_THEMES};
use ulti_light::led_brightness::{self, DEFAULT_FX_BRIGHTNESS, DEFAULT_IDLE_BRIGHTNESS};
use ulti_light::link_hub::{BlePhaseDto, DeviceLinkStatus, LinkHub, TransportKind};
use ulti_light::serial_link::find_espressif_port;

struct BridgeState {
    started: AtomicBool,
}

struct AppLink(LinkHub);

#[derive(Serialize)]
struct DeviceStatus {
    connected: bool,
    transport: TransportKind,
    usb_connected: bool,
    ble_phase: BlePhaseDto,
}

impl From<DeviceLinkStatus> for DeviceStatus {
    fn from(s: DeviceLinkStatus) -> Self {
        Self {
            connected: s.connected,
            transport: s.transport,
            usb_connected: s.usb_connected,
            ble_phase: s.ble_phase,
        }
    }
}

#[derive(Serialize)]
struct SetupStatus {
    setup_done: bool,
    autostart_enabled: bool,
    background_launch: bool,
    idle_theme: u8,
    idle_brightness: u8,
    fx_brightness: u8,
    cs2_gunshot_color: String,
    cs2_gunshot_random: bool,
    cs2_gunshot_random_vivid: bool,
}

#[derive(Serialize)]
struct Cs2GunshotStatus {
    color: String,
    random: bool,
    vivid: bool,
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

fn device_send_err(transport: TransportKind) -> String {
    match transport {
        TransportKind::Usb => "Could not send to the ESP32. Check the USB connection.".into(),
        TransportKind::Ble => "Could not send to the ESP32. Check the Bluetooth connection.".into(),
        TransportKind::None => {
            "Device not connected. Plug in USB or pair Ulti Light over Bluetooth.".into()
        }
    }
}

fn push_idle_theme_to_esp(link: &LinkHub, theme: u8) -> Result<(), String> {
    let t = idle_theme::clamp_theme(theme);
    idle_theme::set(t);
    let line = idle_theme::wire_line_for(t);
    if link.send_line_reliable(&line) {
        Ok(())
    } else {
        Err(device_send_err(link.transport()))
    }
}

fn ensure_brightness_migrated(db: &AppDb) -> Result<(), String> {
    if db.get("brightness_scale")?.is_some() {
        return Ok(());
    }
    for key in ["idle_brightness", "fx_brightness"] {
        if let Some(s) = db.get(key).ok().flatten() {
            if let Ok(v) = s.parse::<u8>() {
                let migrated = if v <= 9 {
                    v.saturating_mul(10)
                } else {
                    v
                };
                db.set(key, &led_brightness::clamp_level(migrated).to_string())?;
            }
        }
    }
    db.set("brightness_scale", "100")
}

fn load_brightness(db: &AppDb, key: &str, default: u8) -> u8 {
    ensure_brightness_migrated(db).ok();
    db.get(key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u8>().ok())
        .map(led_brightness::clamp_level)
        .unwrap_or(default)
}

fn save_brightness(db: &AppDb, key: &str, level: u8) -> Result<u8, String> {
    let l = led_brightness::clamp_level(level);
    db.set(key, &l.to_string())?;
    db.set("brightness_scale", "100")?;
    Ok(l)
}

fn load_all_brightness(db: &AppDb) -> (u8, u8) {
    let idle = load_brightness(db, "idle_brightness", DEFAULT_IDLE_BRIGHTNESS);
    let fx = load_brightness(db, "fx_brightness", DEFAULT_FX_BRIGHTNESS);
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    (idle, fx)
}

fn push_brightness_to_esp(link: &LinkHub) -> Result<(), String> {
    let idle = led_brightness::wire_idle_brightness(led_brightness::idle_level());
    let fx = led_brightness::wire_fx_brightness(led_brightness::fx_level());
    if link.send_line_reliable(&idle) && link.send_line_reliable(&fx) {
        Ok(())
    } else {
        Err(device_send_err(link.transport()))
    }
}

fn default_cs2_gunshot_hex() -> String {
    color_to_hex(DEFAULT_R, DEFAULT_G, DEFAULT_B)
}

fn load_cs2_gunshot_color(db: &AppDb) -> String {
    db.get("cs2_gunshot_color")
        .ok()
        .flatten()
        .filter(|s| parse_hex_color(s).is_some())
        .unwrap_or_else(default_cs2_gunshot_hex)
}

fn load_cs2_gunshot_random(db: &AppDb) -> bool {
    db.get("cs2_gunshot_random")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(DEFAULT_RANDOM)
}

fn load_cs2_gunshot_random_vivid(db: &AppDb) -> bool {
    db.get("cs2_gunshot_random_vivid")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(DEFAULT_RANDOM_VIVID)
}

fn push_cs2_gunshot_to_esp(link: &LinkHub, db: &AppDb) -> Result<(), String> {
    let hex = load_cs2_gunshot_color(db);
    let (r, g, b) = parse_hex_color(&hex).unwrap_or((DEFAULT_R, DEFAULT_G, DEFAULT_B));
    let random = load_cs2_gunshot_random(db);
    let vivid = load_cs2_gunshot_random_vivid(db);
    if !link.send_line_reliable(&wire_gunshot_color(r, g, b)) {
        return Err(device_send_err(link.transport()));
    }
    if !link.send_line_reliable(&wire_gunshot_random(random)) {
        return Err(device_send_err(link.transport()));
    }
    if !link.send_line_reliable(&wire_gunshot_random_vivid(vivid)) {
        return Err(device_send_err(link.transport()));
    }
    Ok(())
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

fn ensure_bridge_running(state: &BridgeState, link: LinkHub) {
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
            rt.block_on(ulti_light::run_bridge(link));
        })
        .expect("bridge thread");
}

#[tauri::command]
fn get_device_status(link: State<'_, AppLink>) -> DeviceStatus {
    link.0.status().into()
}

#[tauri::command]
fn get_serial_status(link: State<'_, AppLink>) -> DeviceStatus {
    get_device_status(link)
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
        cs2_gunshot_color: load_cs2_gunshot_color(&db),
        cs2_gunshot_random: load_cs2_gunshot_random(&db),
        cs2_gunshot_random_vivid: load_cs2_gunshot_random_vivid(&db),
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
    link: State<'_, AppLink>,
    theme: u8,
) -> Result<u8, String> {
    save_idle_theme(&db, theme)?;
    push_idle_theme_to_esp(&link.0, theme)?;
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
    link: State<'_, AppLink>,
    level: u8,
) -> Result<u8, String> {
    let l = save_brightness(&db, "idle_brightness", level)?;
    led_brightness::set_idle_level(l);
    let line = led_brightness::wire_idle_brightness(l);
    if link.0.send_line_reliable(&line) {
        Ok(l)
    } else {
        Err(device_send_err(link.0.transport()))
    }
}

#[tauri::command]
fn set_fx_brightness(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    level: u8,
) -> Result<u8, String> {
    let l = save_brightness(&db, "fx_brightness", level)?;
    led_brightness::set_fx_level(l);
    let line = led_brightness::wire_fx_brightness(l);
    if link.0.send_line_reliable(&line) {
        Ok(l)
    } else {
        Err(device_send_err(link.0.transport()))
    }
}

#[tauri::command]
fn set_cs2_gunshot_color(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    color_hex: String,
) -> Result<String, String> {
    let (r, g, b) = parse_hex_color(&color_hex).ok_or_else(|| "Invalid color code.".to_string())?;
    let hex = color_to_hex(r, g, b);
    db.set("cs2_gunshot_color", &hex)?;
    if !link.0.send_line_reliable(&wire_gunshot_color(r, g, b)) {
        return Err(device_send_err(link.0.transport()));
    }
    Ok(hex)
}

#[tauri::command]
fn set_cs2_gunshot_random(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    random: bool,
) -> Result<bool, String> {
    db.set("cs2_gunshot_random", if random { "1" } else { "0" })?;
    if !link.0.send_line_reliable(&wire_gunshot_random(random)) {
        return Err(device_send_err(link.0.transport()));
    }
    Ok(random)
}

#[tauri::command]
fn set_cs2_gunshot_random_vivid(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    vivid: bool,
) -> Result<bool, String> {
    db.set("cs2_gunshot_random_vivid", if vivid { "1" } else { "0" })?;
    if !link.0.send_line_reliable(&wire_gunshot_random_vivid(vivid)) {
        return Err(device_send_err(link.0.transport()));
    }
    Ok(vivid)
}

#[tauri::command]
fn reset_cs2_gunshot_defaults(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
) -> Result<Cs2GunshotStatus, String> {
    let hex = default_cs2_gunshot_hex();
    db.set("cs2_gunshot_color", &hex)?;
    db.set("cs2_gunshot_random", if DEFAULT_RANDOM { "1" } else { "0" })?;
    db.set(
        "cs2_gunshot_random_vivid",
        if DEFAULT_RANDOM_VIVID { "1" } else { "0" },
    )?;
    push_cs2_gunshot_to_esp(&link.0, &db)?;
    Ok(Cs2GunshotStatus {
        color: hex,
        random: DEFAULT_RANDOM,
        vivid: DEFAULT_RANDOM_VIVID,
    })
}

#[tauri::command]
fn reset_brightness_defaults(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
) -> Result<BrightnessStatus, String> {
    let idle = save_brightness(&db, "idle_brightness", DEFAULT_IDLE_BRIGHTNESS)?;
    let fx = save_brightness(&db, "fx_brightness", DEFAULT_FX_BRIGHTNESS)?;
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    push_brightness_to_esp(&link.0)?;
    Ok(BrightnessStatus { idle, fx })
}

#[tauri::command]
fn complete_setup(
    app: AppHandle,
    state: State<'_, BridgeState>,
    link: State<'_, AppLink>,
    db: State<'_, AppDb>,
    autostart: bool,
    idle_theme: u8,
    idle_brightness: u8,
    fx_brightness: u8,
) -> Result<(), String> {
    if autostart {
        app.autolaunch()
            .enable()
            .map_err(|e| format!("Could not enable launch at startup: {e}"))?;
    } else {
        let _ = app.autolaunch().disable();
    }
    save_idle_theme(&db, idle_theme)?;
    let idle_b = save_brightness(&db, "idle_brightness", idle_brightness)?;
    let fx_b = save_brightness(&db, "fx_brightness", fx_brightness)?;
    led_brightness::set_idle_level(idle_b);
    led_brightness::set_fx_level(fx_b);
    mark_setup_done(&db)?;
    match install_gsi_cfg() {
        Ok(report) => {
            for path in &report.paths {
                eprintln!("[CS2] GSI cfg written: {}", path.display());
            }
        }
        Err(e) => eprintln!("[CS2] GSI cfg install failed (normal if CS2 is not installed): {e}"),
    }
    ensure_bridge_running(&state, link.0.clone());
    push_idle_theme_to_esp(&link.0, idle_theme)?;
    push_brightness_to_esp(&link.0)?;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    let _ = app.emit("setup-complete", ());
    Ok(())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        app.autolaunch().enable().map_err(|e| format!("Could not enable launch at startup: {e}"))?;
    } else {
        app.autolaunch().disable().map_err(|e| format!("Could not disable launch at startup: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn show_main_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.show().map_err(|e| format!("Could not show window: {e}"))?;
        win.set_focus().map_err(|e| format!("Could not focus window: {e}"))?;
        let _ = win.emit("settings-opened", ());
    }
    Ok(())
}

#[tauri::command]
fn get_firmware_update_status(state: State<'_, FirmwareUpdateState>) -> FirmwareStatus {
    state.snapshot()
}

#[tauri::command]
fn retry_firmware_update(
    app: AppHandle,
    link: State<'_, AppLink>,
    db: State<'_, AppDb>,
    fw_state: State<'_, FirmwareUpdateState>,
) -> Result<FirmwareStatus, String> {
    let bundled_sha = resolve_firmware_path(&app)
        .and_then(|p| sha256_hex_file(&p).ok());
    let last = db.get(FIRMWARE_DB_KEY).ok().flatten();
    let needed = match (&bundled_sha, &last) {
        (Some(b), Some(l)) => b != l,
        (Some(_), None) => true,
        (None, _) => false,
    };
    if !needed {
        return Ok(fw_state.snapshot());
    }
    if find_espressif_port().is_none() {
        fw_state.set_phase_message(
            FirmwarePhase::WaitingUsb,
            "Plug in the Ulti Light USB cable to update firmware.",
        );
        return Ok(fw_state.snapshot());
    }

    link.0.begin_usb_flash_hold();
    let result = flash_bundled_firmware(&app);
    link.0.end_usb_flash_hold();

    match result {
        Ok(sha) => {
            db.set(FIRMWARE_DB_KEY, &sha)?;
            // Re-push settings after flash wiped / restarted the MCU.
            let theme = load_idle_theme(&db);
            let _ = push_idle_theme_to_esp(&link.0, theme);
            let _ = push_brightness_to_esp(&link.0);
            let _ = push_cs2_gunshot_to_esp(&link.0, &db);
            Ok(fw_state.snapshot())
        }
        Err(e) => {
            fw_state.set_phase_message(FirmwarePhase::Error, &e);
            Err(e)
        }
    }
}

fn firmware_update_needed(app: &AppHandle, db: &AppDb) -> bool {
    let Some(path) = resolve_firmware_path(app) else {
        return false;
    };
    let Ok(sha) = sha256_hex_file(&path) else {
        return false;
    };
    match db.get(FIRMWARE_DB_KEY).ok().flatten() {
        Some(last) => last != sha,
        None => true,
    }
}

fn spawn_deferred_firmware_watcher(app: AppHandle) {
    thread::Builder::new()
        .name("ulti-fw-watch".into())
        .spawn(move || {
            // Poll a few minutes for USB if an update was pending at startup.
            for _ in 0..90 {
                thread::sleep(Duration::from_secs(2));
                let Some(fw) = app.try_state::<FirmwareUpdateState>() else {
                    continue;
                };
                let snap = fw.snapshot();
                if !snap.needed || snap.phase == FirmwarePhase::Flashing {
                    if !snap.needed {
                        break;
                    }
                    continue;
                }
                if find_espressif_port().is_none() {
                    continue;
                }
                let Some(link) = app.try_state::<AppLink>() else {
                    continue;
                };
                let Some(db) = app.try_state::<AppDb>() else {
                    continue;
                };
                link.0.begin_usb_flash_hold();
                let result = flash_bundled_firmware(&app);
                link.0.end_usb_flash_hold();
                if let Ok(sha) = result {
                    let _ = db.set(FIRMWARE_DB_KEY, &sha);
                    let theme = load_idle_theme(&db);
                    let _ = push_idle_theme_to_esp(&link.0, theme);
                    let _ = push_brightness_to_esp(&link.0);
                    let _ = push_cs2_gunshot_to_esp(&link.0, &db);
                    break;
                }
            }
        })
        .ok();
}

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &quit])?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| "Application icon not found.".to_string())?;

    TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .tooltip("Ulti Light — running in the background")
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
        .manage(FirmwareUpdateState::new())
        .invoke_handler(tauri::generate_handler![
            get_device_status,
            get_serial_status,
            get_setup_status,
            list_idle_themes,
            get_idle_theme,
            set_idle_theme,
            get_brightness,
            set_idle_brightness,
            set_fx_brightness,
            reset_brightness_defaults,
            reset_cs2_gunshot_defaults,
            set_cs2_gunshot_color,
            set_cs2_gunshot_random,
            set_cs2_gunshot_random_vivid,
            complete_setup,
            set_autostart,
            show_main_window,
            get_firmware_update_status,
            retry_firmware_update,
        ])
        .setup(|app| {
            build_tray(app.handle())?;

            let db = AppDb::open(app.handle())?;
            let theme = load_idle_theme(&db);
            let setup_done = is_setup_done(&db);
            let _ = load_all_brightness(&db);
            let last_fw = db.get(FIRMWARE_DB_KEY).ok().flatten();
            app.manage(db);

            let bg = background_launch();
            let fw_needed = firmware_update_needed(app.handle(), &app.state::<AppDb>());

            // Show the window while flashing (even on --background) so progress is visible.
            if let Some(win) = app.get_webview_window("main") {
                if fw_needed || !(setup_done && bg) {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }

            // Flash BEFORE LinkHub opens the USB serial port.
            match run_startup_firmware_gate(app.handle(), last_fw) {
                Ok(Some(sha)) => {
                    let db = app.state::<AppDb>();
                    if let Err(e) = db.set(FIRMWARE_DB_KEY, &sha) {
                        eprintln!("[firmware] could not persist sha: {e}");
                    }
                }
                Ok(None) => {}
                Err(e) => eprintln!("[firmware] update failed: {e}"),
            }

            let link = LinkHub::start();
            idle_theme::set(theme);
            let _ = link.send_line_reliable(&idle_theme::wire_line_for(theme));
            let _ = push_brightness_to_esp(&link);
            let db_ref = app.state::<AppDb>();
            let _ = push_cs2_gunshot_to_esp(&link, &db_ref);
            app.manage(AppLink(link.clone()));

            let state = app.state::<BridgeState>();

            if setup_done {
                match install_gsi_cfg() {
                    Ok(report) => {
                        for path in &report.paths {
                            eprintln!("[CS2] GSI cfg updated: {}", path.display());
                        }
                    }
                    Err(e) => eprintln!("[CS2] GSI cfg: {e}"),
                }
                ensure_bridge_running(&state, link);
            }

            if app.state::<FirmwareUpdateState>().snapshot().needed {
                spawn_deferred_firmware_watcher(app.handle().clone());
            }

            if let Some(win) = app.get_webview_window("main") {
                if setup_done && bg && !app.state::<FirmwareUpdateState>().snapshot().needed {
                    let _ = win.hide();
                } else if !(setup_done && bg) {
                    let _ = win.show();
                    let _ = win.set_focus();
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
