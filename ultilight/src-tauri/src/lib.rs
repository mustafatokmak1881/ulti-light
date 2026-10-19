mod db;
mod esp_autoflash;

use std::sync::atomic::{AtomicBool, Ordering};

use db::AppDb;
use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use ulti_light::games::cs2::{
    color_to_hex, parse_hex_color, set_gunshot_color, set_gunshot_random,
    set_gunshot_random_vivid, wire_gunshot_color, wire_gunshot_random,
    wire_gunshot_random_vivid, DEFAULT_B, DEFAULT_G, DEFAULT_R, DEFAULT_RANDOM,
    DEFAULT_RANDOM_VIVID,
};
use ulti_light::games::cs2::install_gsi_cfg;
use ulti_light::idle_theme::{self, DEFAULT_IDLE_THEME, IDLE_THEMES};
use ulti_light::{set_led_mode, LedMode};
use ulti_light::led_brightness;
use ulti_light::led_mirror::{mirror_event, mirror_gunshot_event, LedMirrorEvent};
use ulti_light::link_hub::{BlePhaseDto, DeviceLinkStatus, LinkHub, TransportKind};
use ulti_light::{
    clear_diag_log, diag_entries, diag_export_text, diag_status, desktop_export_path, log_app,
    log_esp_link, log_gsi_cfg_failed, log_gsi_cfg_installed, set_diag_listener, DiagEntry,
    DiagStatus,
};

struct BridgeState {
    started: AtomicBool,
}

struct AppLink(LinkHub);

static LAST_ESP_CONNECTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static ESP_LINK_TRACKED: AtomicBool = AtomicBool::new(false);
static DIAG_LISTENER_ARMED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
struct DiagSnapshot {
    entries: Vec<DiagEntry>,
    status: DiagStatus,
    esp_connected: bool,
    esp_transport: String,
}

#[derive(Serialize)]
struct DeviceStatus {
    connected: bool,
    transport: TransportKind,
    usb_connected: bool,
    usb_count: u32,
    ble_count: u32,
    ble_phase: BlePhaseDto,
    wifi_connected: bool,
    wifi_count: u32,
    /// TCP control sessions currently established.
    wifi_tcp_count: u32,
    /// "ip:42424" entries for each WiFi-discovered ESP
    wifi_devices: Vec<String>,
    wifi_device_infos: Vec<ulti_light::wifi_link::WifiDeviceInfo>,
}

impl From<DeviceLinkStatus> for DeviceStatus {
    fn from(s: DeviceLinkStatus) -> Self {
        Self {
            connected: s.connected,
            transport: s.transport,
            usb_connected: s.usb_connected,
            usb_count: s.usb_count,
            ble_count: s.ble_count,
            ble_phase: s.ble_phase,
            wifi_connected: s.wifi_connected,
            wifi_count: s.wifi_count,
            wifi_tcp_count: s.wifi_tcp_count,
            wifi_devices: s.wifi_devices,
            wifi_device_infos: s.wifi_device_infos,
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
    music_brightness: u8,
    /// auto | game | music | off
    led_mode: String,
    /// Last provisioned WiFi SSID (empty if never set).
    wifi_ssid: String,
    /// Last provisioned WiFi password (local app DB only).
    wifi_password: String,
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
    music: u8,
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
        .unwrap_or(DEFAULT_IDLE_THEME);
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

fn load_led_mode(db: &AppDb) -> LedMode {
    let m = db
        .get("led_mode")
        .ok()
        .flatten()
        .map(|s| LedMode::from_str(&s))
        .unwrap_or_default();
    set_led_mode(m);
    m
}

fn save_led_mode(db: &AppDb, mode: LedMode) -> Result<(), String> {
    db.set("led_mode", mode.as_str())?;
    set_led_mode(mode);
    Ok(())
}

fn try_send_line(link: &LinkHub, line: &str) -> bool {
    link.send_line_reliable(line)
}

fn device_send_err(transport: TransportKind) -> String {
    match transport {
        TransportKind::Usb | TransportKind::Both => {
            "Could not send to the ESP32. Check the USB connection.".into()
        }
        TransportKind::Wifi => {
            "Could not send over WiFi. Wait for TCP control (port 42426) or check same LAN as Ulti Light.".into()
        }
        TransportKind::Ble => {
            "Bluetooth is only for WiFi setup, not runtime. Wait for WiFi (ULTI-HERE + TCP).".into()
        }
        TransportKind::None => {
            "Device not connected. Wait for WiFi discovery (ULTI-HERE), then TCP control — or Scan BT to provision WiFi.".into()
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

/// One-shot: legacy factory was Idle 50 / Music 100 — upgrade DB to 30 / 17.
fn ensure_v2_brightness_defaults(db: &AppDb) -> Result<(), String> {
    if db.get("brightness_defaults_v2")?.is_some() {
        return Ok(());
    }
    let idle = load_brightness(db, "idle_brightness", 30);
    let music = load_brightness(db, "music_brightness", 17);
    // Only rewrite classic legacy factory pair so user-chosen values are kept.
    if idle == 50 {
        save_brightness(db, "idle_brightness", 30)?;
    }
    if music == 100 {
        save_brightness(db, "music_brightness", 17)?;
    }
    db.set("brightness_defaults_v2", "1")?;
    Ok(())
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

fn load_all_brightness(db: &AppDb) -> (u8, u8, u8) {
    let _ = ensure_v2_brightness_defaults(db);
    let idle = load_brightness(db, "idle_brightness", 30);
    let fx = load_brightness(db, "fx_brightness", 100);
    let music = load_brightness(db, "music_brightness", 17);
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    led_brightness::set_music_level(music);
    (idle, fx, music)
}

fn push_brightness_to_esp(link: &LinkHub) -> Result<(), String> {
    let idle = led_brightness::wire_idle_brightness(led_brightness::idle_level());
    let fx = led_brightness::wire_fx_brightness(led_brightness::fx_level());
    let music = led_brightness::wire_music_brightness(led_brightness::music_level());
    if link.send_line_reliable(&idle)
        && link.send_line_reliable(&fx)
        && link.send_line_reliable(&music)
    {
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
    set_gunshot_color(r, g, b);
    set_gunshot_random(random);
    set_gunshot_random_vivid(vivid);
    let _ = try_send_line(link, &wire_gunshot_color(r, g, b));
    let _ = try_send_line(link, &wire_gunshot_random(random));
    let _ = try_send_line(link, &wire_gunshot_random_vivid(vivid));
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

fn transport_label(kind: TransportKind) -> &'static str {
    match kind {
        TransportKind::Usb => "USB (unused)",
        TransportKind::Ble => "Bluetooth (setup only)",
        TransportKind::Wifi => "WiFi",
        TransportKind::Both => "WiFi",
        TransportKind::None => "none",
    }
}

fn track_esp_link(link: &LinkHub) {
    let status = link.status();
    let connected = status.connected;
    let transport = transport_label(status.transport);
    let first = !ESP_LINK_TRACKED.swap(true, Ordering::SeqCst);
    let prev = LAST_ESP_CONNECTED.load(Ordering::SeqCst);
    if first || connected != prev {
        LAST_ESP_CONNECTED.store(connected, Ordering::SeqCst);
        log_esp_link(connected, transport);
    }
}

fn ensure_diag_listener(app: AppHandle) {
    if DIAG_LISTENER_ARMED.swap(true, Ordering::SeqCst) {
        return;
    }
    set_diag_listener(std::sync::Arc::new(move |entry| {
        let _ = app.emit("diag-log", &entry);
    }));
}

fn ensure_bridge_running(state: &BridgeState, link: LinkHub, app: AppHandle) {
    if state.started.swap(true, Ordering::SeqCst) {
        return;
    }
    ensure_diag_listener(app.clone());
    let mirror_app = app.clone();
    let mirror: ulti_light::MirrorHook = std::sync::Arc::new(move |ev: LedMirrorEvent| {
        let _ = mirror_app.emit("led-mirror", &ev);
    });
    std::thread::Builder::new()
        .name("ulti-bridge".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("ulti-tokio")
                .build()
                .expect("tokio runtime");
            rt.block_on(ulti_light::run_bridge(link, Some(mirror)));
        })
        .expect("bridge thread");
}

#[tauri::command]
fn test_led_wire_line(
    app: AppHandle,
    link: State<'_, AppLink>,
    wire_line: String,
) -> Result<LedMirrorEvent, String> {
    let line = wire_line.trim().to_uppercase();
    if line.is_empty() {
        return Err("Wire line is empty.".into());
    }

    let sent = link.0.send_line_reliable(&line);
    let ev = if line == "F" {
        mirror_gunshot_event(sent, 1)
    } else {
        mirror_event(&line, sent, 1)
    };
    if sent {
        let _ = app.emit("led-mirror", &ev);
        Ok(ev)
    } else {
        Err(device_send_err(link.0.transport()))
    }
}

#[tauri::command]
fn connect_bluetooth(link: State<'_, AppLink>) -> Result<(), String> {
    link.0.connect_ble();
    Ok(())
}

#[tauri::command]
fn rescan_wifi(link: State<'_, AppLink>) -> Result<String, String> {
    link.0.rescan_wifi();
    log_app("WiFi rescan requested — waiting for ULTI-HERE + TCP reconnect");
    Ok("Rescan started — waiting for ULTI-HERE (~3s) then TCP control".into())
}

/// Push WiFi SSID/password to every BLE-linked (and USB) device, then they join that AP.
#[tauri::command]
fn provision_wifi(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    ssid: String,
    password: String,
) -> Result<String, String> {
    let n = link.0.provision_wifi(&ssid, &password)?;
    // Remember for next launch (local SQLite only).
    let _ = db.set("wifi_ssid", ssid.trim());
    let _ = db.set("wifi_password", &password);
    log_app(&format!("WiFi credentials saved for SSID "{}"", ssid.trim()));
    Ok(format!("WiFi credentials sent to {n} Bluetooth device(s)"))
}

/// Nearby WiFi AP seen by the PC (Windows: netsh wlan show networks).
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiNetworkInfo {
    pub ssid: String,
    /// 0–100 when known
    pub signal: Option<u8>,
    pub secured: bool,
}

/// Scan WiFi networks visible to this PC so the user can pick an SSID (no typing).
#[tauri::command]
fn scan_wifi_networks() -> Result<Vec<WifiNetworkInfo>, String> {
    #[cfg(windows)]
    {
        scan_wifi_networks_windows()
    }
    #[cfg(not(windows))]
    {
        Err("WiFi network scan is only available on Windows".into())
    }
}

#[cfg(windows)]
fn scan_wifi_networks_windows() -> Result<Vec<WifiNetworkInfo>, String> {
    use std::collections::BTreeMap;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    // CREATE_NO_WINDOW — avoid flashing a console on each scan.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = Command::new("netsh")
        .args(["wlan", "show", "networks", "mode=bssid"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run netsh: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "netsh failed (is WiFi on?): {}",
            err.trim().chars().take(200).collect::<String>()
        ));
    }

    // netsh often emits OEM code page; lossy UTF-8 is fine for SSIDs we care about.
    let text = String::from_utf8_lossy(&output.stdout);
    let mut by_ssid: BTreeMap<String, WifiNetworkInfo> = BTreeMap::new();
    let mut current: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();

        // "SSID 1 : Name" or localized variants — key is "SSID" + digits + ":"
        if let Some(rest) = ssid_line_value(trimmed) {
            let ssid = rest.trim().to_string();
            if ssid.is_empty() {
                current = None;
                continue;
            }
            current = Some(ssid.clone());
            by_ssid.entry(ssid.clone()).or_insert_with(|| WifiNetworkInfo {
                ssid,
                signal: None,
                secured: true,
            });
            continue;
        }

        let Some(ref key) = current else { continue };

        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("signal") || lower.starts_with("sinyal") {
            if let Some(pct) = parse_signal_percent(trimmed) {
                if let Some(entry) = by_ssid.get_mut(key) {
                    entry.signal = Some(match entry.signal {
                        Some(old) if old >= pct => old,
                        _ => pct,
                    });
                }
            }
        } else if lower.starts_with("authentication")
            || lower.starts_with("kimlik doğrulama")
            || lower.starts_with("kimlik dogrulama")
        {
            let open = lower.contains("open") || lower.contains("açık") || lower.contains("acik");
            if let Some(entry) = by_ssid.get_mut(key) {
                if open {
                    entry.secured = false;
                }
            }
        }
    }

    let mut list: Vec<WifiNetworkInfo> = by_ssid.into_values().collect();
    // Strongest first, then name.
    list.sort_by(|a, b| {
        b.signal
            .cmp(&a.signal)
            .then_with(|| a.ssid.to_ascii_lowercase().cmp(&b.ssid.to_ascii_lowercase()))
    });
    if list.is_empty() {
        return Err("No WiFi networks found. Turn on WiFi and try again.".into());
    }
    Ok(list)
}

#[cfg(windows)]
fn ssid_line_value(line: &str) -> Option<&str> {
    // Accept "SSID 1 : Foo", "SSID : Foo"
    let upper = line.to_ascii_uppercase();
    if !upper.starts_with("SSID") {
        return None;
    }
    // Must not be "BSSID …"
    if upper.starts_with("BSSID") {
        return None;
    }
    let colon = line.find(':')?;
    Some(line[colon + 1..].trim())
}

#[cfg(windows)]
fn parse_signal_percent(line: &str) -> Option<u8> {
    let colon = line.find(':')?;
    let rest = line[colon + 1..].trim();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u8>().ok().map(|v| v.min(100))
}


#[tauri::command]
fn get_device_status(link: State<'_, AppLink>) -> DeviceStatus {
    track_esp_link(&link.0);
    link.0.status().into()
}

#[tauri::command]
fn get_diag_snapshot(link: State<'_, AppLink>) -> DiagSnapshot {
    track_esp_link(&link.0);
    let status = link.0.status();
    DiagSnapshot {
        entries: diag_entries(),
        status: diag_status(),
        esp_connected: status.connected,
        esp_transport: transport_label(status.transport).to_string(),
    }
}

#[tauri::command]
fn clear_diag_log_cmd() {
    clear_diag_log();
}

#[tauri::command]
fn export_diag_log_cmd() -> Result<String, String> {
    let path = desktop_export_path().ok_or("Desktop folder not found")?;
    std::fs::write(&path, diag_export_text()).map_err(|e| format!("Could not save log: {e}"))?;
    log_app(format!("Log saved to {}", path.display()));
    Ok(path.display().to_string())
}

#[tauri::command]
fn get_serial_status(link: State<'_, AppLink>) -> DeviceStatus {
    get_device_status(link)
}

#[tauri::command]
fn get_setup_status(app: AppHandle, db: State<'_, AppDb>) -> Result<SetupStatus, String> {
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let idle_theme = load_idle_theme(&db);
    let (idle_brightness, fx_brightness, music_brightness) = load_all_brightness(&db);
    let led_mode = load_led_mode(&db);
    let wifi_ssid = db
        .get("wifi_ssid")
        .ok()
        .flatten()
        .unwrap_or_default();
    let wifi_password = db
        .get("wifi_password")
        .ok()
        .flatten()
        .unwrap_or_default();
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
        music_brightness,
        led_mode: led_mode.as_str().to_string(),
        wifi_ssid,
        wifi_password,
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
    let _ = push_idle_theme_to_esp(&link.0, theme);
    Ok(idle_theme::get())
}

#[tauri::command]
fn get_led_mode_cmd(db: State<'_, AppDb>) -> Result<String, String> {
    Ok(load_led_mode(&db).as_str().to_string())
}

#[tauri::command]
fn set_led_mode_cmd(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    mode: String,
) -> Result<String, String> {
    let m = LedMode::from_str(&mode);
    save_led_mode(&db, m)?;
    // Tell ESP whether idle ambient is allowed (Ls0) or suppressed (Ls1).
    // Send twice so a single lost UDP/TCP packet cannot leave the ring on idle
    // theme after switching to Music/Game only.
    let line = ulti_light::music_react::idle_suppress_wire_line();
    let _ = try_send_line(&link.0, line);
    let _ = try_send_line(&link.0, line);
    // Music only: clear any ambient theme pulse with an explicit silence level
    // so the ring goes dark until spectrum frames arrive.
    if matches!(m, LedMode::Music | LedMode::Game) {
        let _ = try_send_line(&link.0, "m0");
    }
    log_app(&format!("LED mode → {} ({})", m.as_str(), line));
    Ok(m.as_str().to_string())
}

#[tauri::command]
fn get_brightness(db: State<'_, AppDb>) -> Result<BrightnessStatus, String> {
    let (idle, fx, music) = load_all_brightness(&db);
    Ok(BrightnessStatus { idle, fx, music })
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
    let _ = try_send_line(&link.0, &line);
    Ok(l)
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
    let _ = try_send_line(&link.0, &line);
    Ok(l)
}

#[tauri::command]
fn set_music_brightness(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    level: u8,
) -> Result<u8, String> {
    let l = save_brightness(&db, "music_brightness", level)?;
    led_brightness::set_music_level(l);
    let line = led_brightness::wire_music_brightness(l);
    let _ = try_send_line(&link.0, &line);
    Ok(l)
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
    set_gunshot_color(r, g, b);
    let _ = try_send_line(&link.0, &wire_gunshot_color(r, g, b));
    Ok(hex)
}

#[tauri::command]
fn set_cs2_gunshot_random(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    random: bool,
) -> Result<bool, String> {
    db.set("cs2_gunshot_random", if random { "1" } else { "0" })?;
    set_gunshot_random(random);
    let _ = try_send_line(&link.0, &wire_gunshot_random(random));
    Ok(random)
}

#[tauri::command]
fn set_cs2_gunshot_random_vivid(
    db: State<'_, AppDb>,
    link: State<'_, AppLink>,
    vivid: bool,
) -> Result<bool, String> {
    db.set("cs2_gunshot_random_vivid", if vivid { "1" } else { "0" })?;
    set_gunshot_random_vivid(vivid);
    let _ = try_send_line(&link.0, &wire_gunshot_random_vivid(vivid));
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
    // Explicit product defaults: Idle 30% / Game 100% / Music 17%
    let idle = save_brightness(&db, "idle_brightness", 30)?;
    let fx = save_brightness(&db, "fx_brightness", 100)?;
    let music = save_brightness(&db, "music_brightness", 17)?;
    led_brightness::set_idle_level(idle);
    led_brightness::set_fx_level(fx);
    led_brightness::set_music_level(music);
    // Best-effort: still return defaults even if ESP is offline (same as set_*_brightness).
    let _ = push_brightness_to_esp(&link.0);
    Ok(BrightnessStatus { idle, fx, music })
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
    let music_b = save_brightness(&db, "music_brightness", led_brightness::music_level())?;
    led_brightness::set_idle_level(idle_b);
    led_brightness::set_fx_level(fx_b);
    led_brightness::set_music_level(music_b);
    mark_setup_done(&db)?;
    match install_gsi_cfg() {
        Ok(report) => {
            for path in &report.paths {
                eprintln!("[CS2] GSI cfg written: {}", path.display());
            }
            log_gsi_cfg_installed(&report.paths);
        }
        Err(e) => {
            eprintln!("[CS2] GSI cfg install failed (normal if CS2 is not installed): {e}");
            log_gsi_cfg_failed(&e.to_string());
        }
    }
    ensure_bridge_running(&state, link.0.clone(), app.clone());
    // Device optional at setup — do not fail the whole flow if ESP is offline.
    let _ = push_idle_theme_to_esp(&link.0, idle_theme);
    let _ = push_brightness_to_esp(&link.0);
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
        // Second launch → focus existing window (do not kill the running bridge).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Autostart / --background second launch: stay in tray, do not pop UI.
            if args.iter().any(|a| a == "--background") {
                return;
            }
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background".into()]),
        ))
        .manage(BridgeState {
            started: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            test_led_wire_line,
            get_device_status,
            get_diag_snapshot,
            clear_diag_log_cmd,
            export_diag_log_cmd,
            get_serial_status,
            connect_bluetooth,
            rescan_wifi,
            provision_wifi,
            scan_wifi_networks,
            get_setup_status,
            list_idle_themes,
            get_idle_theme,
            set_idle_theme,
            get_led_mode_cmd,
            set_led_mode_cmd,
            get_brightness,
            set_idle_brightness,
            set_fx_brightness,
            set_music_brightness,
            reset_brightness_defaults,
            reset_cs2_gunshot_defaults,
            set_cs2_gunshot_color,
            set_cs2_gunshot_random,
            set_cs2_gunshot_random_vivid,
            complete_setup,
            set_autostart,
            show_main_window,
        ])
        .setup(|app| {
            build_tray(app.handle())?;

            let db = AppDb::open(app.handle())?;
            let theme = load_idle_theme(&db);
            let _ = load_led_mode(&db);
            let _ = load_all_brightness(&db);
            // No first-run gate: mark ready and always run the bridge.
            let _ = mark_setup_done(&db);
            app.manage(db);

            // Every launch: if ESP USB is present, flash firmware (supports swapping units).
            {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1200));
                    esp_autoflash::maybe_autoflash_on_launch();
                });
            }

            let link = LinkHub::start();
            idle_theme::set(theme);
            let _ = link.send_line_reliable(&idle_theme::wire_line_for(theme));
            let _ = link.send_line_reliable(ulti_light::music_react::idle_suppress_wire_line());
            let _ = push_brightness_to_esp(&link);
            let db_ref = app.state::<AppDb>();
            let _ = push_cs2_gunshot_to_esp(&link, &db_ref);
            app.manage(AppLink(link.clone()));

            let state = app.state::<BridgeState>();
            let bg = background_launch();

            ensure_diag_listener(app.handle().clone());
            log_app("Ulti Light started");

            match install_gsi_cfg() {
                Ok(report) => {
                    for path in &report.paths {
                        eprintln!("[CS2] GSI cfg updated: {}", path.display());
                    }
                    log_gsi_cfg_installed(&report.paths);
                }
                Err(e) => {
                    eprintln!("[CS2] GSI cfg: {e}");
                    log_gsi_cfg_failed(&e.to_string());
                }
            }
            ensure_bridge_running(&state, link, app.handle().clone());

            if let Some(win) = app.get_webview_window("main") {
                if bg {
                    let _ = win.hide();
                } else {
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
