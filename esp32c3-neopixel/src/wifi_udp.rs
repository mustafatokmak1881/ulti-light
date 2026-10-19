//! WiFi UDP via `esp-radio` 0.18 + embassy-net 0.9.
//!
//! UDP 42424 = music only; announces `ULTI-HERE` on 42425.
//! Control commands use TCP 42426 (`tcp_control`).

use alloc::string::String;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config as NetConfig, IpEndpoint, Ipv4Address, StackResources};
use embassy_time::{Duration, Timer};
use esp_println::println;
use esp_radio::wifi::{
    sta::StationConfig, AuthenticationMethod, Config as WifiConfig, Interface, WifiController,
};
use esp_radio::wifi::scan::ScanConfig;
use static_cell::StaticCell;

use crate::ble_nus::BLE_RX;

pub const ULTI_LIGHT_PORT: u16 = 42424;
const ANNOUNCE_PORT: u16 = ULTI_LIGHT_PORT + 1;
const ANNOUNCE_INTERVAL_SECS: u64 = 3;
const UDP_RX_BUF: usize = 512;

static RX_META: StaticCell<[PacketMetadata; 8]> = StaticCell::new();
static RX_BUF: StaticCell<[u8; UDP_RX_BUF]> = StaticCell::new();
static TX_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
static TX_BUF: StaticCell<[u8; 64]> = StaticCell::new();
/// Extra slots: UDP RX/TX meta + HTTP TCP + control TCP (+ margin).
static RESOURCES: StaticCell<StackResources<16>> = StaticCell::new();

/// Set by STA controller after (re)join so UDP announces immediately for host rediscovery.
static FORCE_ANNOUNCE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

fn request_immediate_announce() {
    FORCE_ANNOUNCE.store(true, core::sync::atomic::Ordering::SeqCst);
}

fn take_immediate_announce() -> bool {
    let v = FORCE_ANNOUNCE.load(core::sync::atomic::Ordering::SeqCst);
    if v {
        FORCE_ANNOUNCE.store(false, core::sync::atomic::Ordering::SeqCst);
    }
    v
}

/// Run WiFi STA + UDP forever.
pub async fn run_wifi_udp(
    mut controller: WifiController<'static>,
    station: Interface<'static>,
    seed: u64,
) {
    crate::ulti_log::stage("wifi", "run_wifi_udp entered");
    println!("[wifi] STA + UDP music + TCP control (esp-radio 0.18)");

    let net_config = NetConfig::dhcpv4(Default::default());
    let (stack, mut runner) = embassy_net::new(
        station,
        net_config,
        RESOURCES.init(StackResources::new()),
        seed,
    );

    embassy_futures::join::join(
        runner.run(),
        embassy_futures::join::join(
            embassy_futures::join::join3(
                wifi_controller_task(&mut controller),
                udp_task(stack),
                crate::http_info::run_http(stack),
            ),
            crate::tcp_control::run_tcp_control(stack),
        ),
    )
    .await;
}

fn rssi_label(rssi: i8) -> &'static str {
    if rssi >= -50 {
        "excellent"
    } else if rssi >= -60 {
        "good"
    } else if rssi >= -70 {
        "fair"
    } else if rssi >= -80 {
        "weak"
    } else {
        "poor"
    }
}

/// Scan and print nearby APs; returns (found_target, best_rssi) for `want_ssid`.
async fn scan_and_log(
    controller: &mut WifiController<'static>,
    want_ssid: &str,
) -> (bool, Option<i8>) {
    println!("[wifi] stage: scan nearby APs...");
    let cfg = ScanConfig::default();
    match controller.scan_async(&cfg).await {
        Ok(list) => {
            println!("[wifi] scan done: {} AP(s)", list.len());
            let mut found = false;
            let mut best: Option<i8> = None;
            for ap in list.iter() {
                // AccessPointInfo: ssid (String), signal_strength (RSSI), channel, bssid, auth_method
                let name = ap.ssid.as_str();
                let rssi = ap.signal_strength;
                let mark = if name == want_ssid {
                    found = true;
                    best = Some(match best {
                        Some(b) if b >= rssi => b,
                        _ => rssi,
                    });
                    " <== target"
                } else {
                    ""
                };
                println!(
                    "[wifi]   AP ssid={} ch={} rssi={} ({}) auth={:?} bssid={:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}{}",
                    name,
                    ap.channel,
                    rssi,
                    rssi_label(rssi),
                    ap.auth_method,
                    ap.bssid[0],
                    ap.bssid[1],
                    ap.bssid[2],
                    ap.bssid[3],
                    ap.bssid[4],
                    ap.bssid[5],
                    mark
                );
            }
            if !found && !want_ssid.is_empty() {
                println!(
                    "[wifi] target SSID '{}' NOT in scan list (out of range, hidden, or wrong name)",
                    want_ssid
                );
            }
            (found, best)
        }
        Err(e) => {
            println!("[wifi] scan failed: {:?}", e);
            (false, None)
        }
    }
}

async fn hard_disconnect(controller: &mut WifiController<'static>) {
    println!("[wifi] hard_disconnect: begin");
    // Drop Ls1 black immediately — WiFi teardown can block the LED task briefly.
    crate::idle_effect::set_suppress_idle(false);
    crate::wifi_status::signal_connecting();
    // disconnect_async already waits for link-down; bound it so we never hang.
    match embassy_futures::select::select(
        controller.disconnect_async(),
        Timer::after(Duration::from_millis(400)),
    )
    .await
    {
        embassy_futures::select::Either::First(Ok(info)) => {
            println!(
                "[wifi] hard_disconnect: ok reason={:?} rssi={}",
                info.reason, info.rssi
            );
        }
        embassy_futures::select::Either::First(Err(e)) => {
            println!("[wifi] hard_disconnect: err {:?}", e);
        }
        embassy_futures::select::Either::Second(_) => {
            println!("[wifi] hard_disconnect: timeout — second try");
            let _ = controller.disconnect_async().await;
        }
    }
    // Minimal settle so the driver accepts set_config on a new SSID.
    Timer::after(Duration::from_millis(30)).await;
    println!("[wifi] hard_disconnect: done");
}

/// True when a new WAPPLY is pending or gen advanced past what we last joined with.
#[inline]
fn apply_requested(last_applied_gen: u32) -> bool {
    let pending = crate::wifi_creds::apply_pending();
    let gen = crate::wifi_creds::cred_generation();
    pending || (gen != last_applied_gen && gen > 0)
}

/// STA state machine: provision → hard disconnect → set_config → join → health → auto-rejoin.
///
/// Design goals for credential changes (WAPPLY):
/// 1. Tear down the old link at most once per credential generation.
/// 2. Immediately set_config + connect with the new SSID (no multi-second gaps).
/// 3. connect_async is cancellable by a new APPLY or a hard timeout.
/// 4. Health loop exits with `already_torn` so the outer loop does not disconnect twice.
async fn wifi_controller_task(controller: &mut WifiController<'static>) {
    let mut attempt: u32 = 0;
    let mut was_connected = false;
    let mut last_applied_gen: u32 = 0;
    // Credential generation we already tore the link down for (skip duplicate disconnect).
    let mut last_torn_gen: u32 = 0;
    // Health loop already called hard_disconnect for the pending APPLY.
    let mut already_torn = false;
    // After WAPPLY, skip AP scan so rejoin is snappy.
    let mut skip_scan = false;

    loop {
        // ── 1) New WiFi user/pass (WAPPLY): kill old STA at most once per gen ──
        let gen = crate::wifi_creds::cred_generation();
        let pending = crate::wifi_creds::apply_pending();
        let creds_changed = pending || (gen != last_applied_gen && gen > 0);
        if creds_changed {
            if !already_torn && last_torn_gen != gen {
                crate::ulti_log::stage("wifi", "WAPPLY — hard disconnect + rejoin");
                println!(
                    "[wifi] credentials updated (pending={} gen={} last={}) — tear down old link",
                    pending, gen, last_applied_gen
                );
                crate::wifi_status::signal_cred_rx();
                // No artificial delay — disconnect immediately.
                hard_disconnect(controller).await;
                last_torn_gen = gen;
            } else {
                println!(
                    "[wifi] credentials gen={} already torn (already_torn={}) — skip disconnect",
                    gen, already_torn
                );
            }
            already_torn = false;
            crate::wifi_status::signal_connecting();
            attempt = 0;
            was_connected = false;
            skip_scan = true;
        }

        // ── 2) Load RAM creds ──
        attempt = attempt.wrapping_add(1);
        let mut ssid = heapless::String::<32>::new();
        let mut pass = heapless::String::<64>::new();
        crate::wifi_creds::copy_creds(&mut ssid, &mut pass);

        crate::ulti_log::stage("wifi", "STA connect attempt");
        println!(
            "[wifi] attempt #{} SSID={} pass_len={} was_connected={} pending={} skip_scan={}",
            attempt,
            ssid.as_str(),
            pass.len(),
            was_connected,
            crate::wifi_creds::apply_pending(),
            skip_scan
        );

        if ssid.is_empty() {
            println!("[wifi] empty SSID — wait for WSSID/WPASS/WAPPLY");
            crate::wifi_status::signal_fail();
            if interruptible_wait_secs(5, last_applied_gen).await {
                continue;
            }
            continue;
        }

        // WPA/WPA2 requires 8..=63; empty = open network. Length 1..7 can panic or
        // lock the radio driver → stuck cyan CredRx / frozen LED (user-visible hang).
        let plen = pass.len();
        if plen > 0 && plen < 8 {
            println!(
                "[wifi] password too short ({} bytes) — need 8-63 or empty (open)",
                plen
            );
            crate::ulti_log::fail("wifi", "password too short");
            crate::wifi_status::signal_fail();
            crate::wifi_creds::clear_apply();
            last_applied_gen = crate::wifi_creds::cred_generation();
            // Stay on fail overlay until next valid WAPPLY (interruptible).
            if interruptible_wait_secs(4, last_applied_gen).await {
                skip_scan = true;
                attempt = 0;
                continue;
            }
            continue;
        }

        crate::wifi_status::signal_connecting();

        // ── 3) Optional scan (skip after provision for instant rejoin) ──
        if !skip_scan {
            let (seen, best_rssi) = scan_and_log(controller, ssid.as_str()).await;
            if let Some(r) = best_rssi {
                println!("[wifi] target visible rssi={} ({})", r, rssi_label(r));
            } else if !seen {
                println!("[wifi] target not in scan — connect may fail");
            }
            if apply_requested(last_applied_gen) {
                println!("[wifi] APPLY during scan — restart");
                skip_scan = true;
                continue;
            }
        } else {
            println!("[wifi] scan skipped (provision/fast-rejoin path)");
            skip_scan = false;
        }

        // ── 4) set_config immediately, then interruptible connect ──
        println!("[wifi] set_config(Station)...");
        // Empty password → open network (Auth None). Default is Wpa2Personal.
        let station_cfg = if pass.is_empty() {
            println!("[wifi] open network (no password)");
            StationConfig::default()
                .with_ssid(ssid.as_str())
                .with_auth_method(AuthenticationMethod::None)
        } else {
            StationConfig::default()
                .with_ssid(ssid.as_str())
                .with_password(String::from(pass.as_str()))
        };

        if let Err(e) = controller.set_config(&WifiConfig::Station(station_cfg)) {
            crate::ulti_log::fail("wifi", "set_config failed");
            println!("[wifi] set_config failed: {:?}", e);
            crate::wifi_status::signal_fail();
            if interruptible_wait_secs(2, last_applied_gen).await {
                skip_scan = true;
                attempt = 0;
            }
            continue;
        }

        let attempt_gen = crate::wifi_creds::cred_generation();
        println!("[wifi] connect_async… (gen={})", attempt_gen);

        // select: connect finishes OR new APPLY OR hard timeout (12s).
        // Cancelling connect_async aborts the in-flight association.
        let connect_result: Result<Result<_, _>, ConnectAbort> = {
            match embassy_futures::select::select(
                controller.connect_async(),
                async {
                    let deadline = embassy_time::Instant::now() + Duration::from_secs(12);
                    loop {
                        Timer::after(Duration::from_millis(50)).await;
                        if apply_requested(last_applied_gen)
                            && crate::wifi_creds::cred_generation() != attempt_gen
                        {
                            return ConnectAbort::Apply;
                        }
                        // Also abort if a sticky APPLY arrived with same gen mid-connect
                        // after we already cleared (shouldn't), or pending flipped for retry.
                        if crate::wifi_creds::apply_pending()
                            && crate::wifi_creds::cred_generation() != attempt_gen
                        {
                            return ConnectAbort::Apply;
                        }
                        if embassy_time::Instant::now() >= deadline {
                            return ConnectAbort::Timeout;
                        }
                    }
                },
            )
            .await
            {
                embassy_futures::select::Either::First(r) => Ok(r),
                embassy_futures::select::Either::Second(abort) => Err(abort),
            }
        };

        match connect_result {
            Ok(Ok(_info)) => {
                // If APPLY raced in as we connected, treat as stale and tear down.
                if apply_requested(last_applied_gen)
                    && crate::wifi_creds::cred_generation() != attempt_gen
                {
                    println!(
                        "[wifi] connected but newer APPLY gen={} — tear down",
                        crate::wifi_creds::cred_generation()
                    );
                    hard_disconnect(controller).await;
                    last_torn_gen = crate::wifi_creds::cred_generation();
                    already_torn = true;
                    was_connected = false;
                    skip_scan = true;
                    attempt = 0;
                    continue;
                }

                crate::ulti_log::ok("wifi", "STA connected");
                println!("[wifi] connected to {} (attempt #{})", ssid.as_str(), attempt);
                last_applied_gen = attempt_gen;
                last_torn_gen = attempt_gen;
                crate::wifi_creds::clear_apply();
                crate::wifi_status::signal_ok();
                crate::wifi_creds::save_to_flash();
                request_immediate_announce();
                attempt = 0;
                // was_connected is set when the health loop ends (link drop vs APPLY),
                // so the next outer-loop attempt can choose a short backoff.

                // ── 5) Health: poll APPLY ~50ms + link drop ──
                loop {
                    if apply_requested(last_applied_gen) {
                        println!(
                            "[wifi] APPLY while connected (gen={} last={}) — instant tear-down",
                            crate::wifi_creds::cred_generation(),
                            last_applied_gen
                        );
                        crate::wifi_status::signal_cred_rx();
                        hard_disconnect(controller).await;
                        last_torn_gen = crate::wifi_creds::cred_generation();
                        already_torn = true;
                        was_connected = false;
                        skip_scan = true;
                        break;
                    }
                    match embassy_futures::select::select(
                        controller.wait_for_disconnect_async(),
                        Timer::after(Duration::from_millis(50)),
                    )
                    .await
                    {
                        embassy_futures::select::Either::First(Ok(info)) => {
                            println!(
                                "[wifi] link dropped: {:?} rssi={} ({})",
                                info.reason,
                                info.rssi,
                                rssi_label(info.rssi)
                            );
                            crate::wifi_status::signal_fail();
                            was_connected = true;
                            skip_scan = true;
                            break;
                        }
                        embassy_futures::select::Either::First(Err(e)) => {
                            println!("[wifi] wait_for_disconnect err: {:?}", e);
                            crate::wifi_status::signal_fail();
                            was_connected = true;
                            skip_scan = true;
                            break;
                        }
                        embassy_futures::select::Either::Second(_) => {}
                    }
                }
            }
            Ok(Err(e)) => {
                crate::ulti_log::fail("wifi", "connect_async failed");
                match &e {
                    esp_radio::wifi::WifiError::Disconnected(info) => {
                        println!(
                            "[wifi] rejected: reason={:?} ssid={:?} rssi={} ({})",
                            info.reason,
                            info.ssid,
                            info.rssi,
                            rssi_label(info.rssi)
                        );
                    }
                    other => println!("[wifi] rejected: {:?}", other),
                }
                crate::wifi_status::signal_fail();

                if apply_requested(last_applied_gen) {
                    skip_scan = true;
                    attempt = 0;
                    continue;
                }

                let wait = if was_connected {
                    was_connected = false;
                    if attempt < 5 {
                        1
                    } else if attempt < 12 {
                        3
                    } else {
                        8
                    }
                } else if attempt < 3 {
                    4
                } else if attempt < 8 {
                    10
                } else {
                    18
                };
                println!("[wifi] backoff {}s (interruptible)", wait);
                if interruptible_wait_secs(wait, last_applied_gen).await {
                    skip_scan = true;
                    attempt = 0;
                    was_connected = false;
                }
            }
            Err(ConnectAbort::Apply) => {
                println!("[wifi] APPLY during connect — abort association");
                crate::wifi_status::signal_cred_rx();
                // Drop partial association so the next set_config is clean.
                let _ = controller.disconnect_async().await;
                Timer::after(Duration::from_millis(30)).await;
                last_torn_gen = crate::wifi_creds::cred_generation();
                already_torn = true;
                skip_scan = true;
                attempt = 0;
                was_connected = false;
            }
            Err(ConnectAbort::Timeout) => {
                println!("[wifi] connect timeout (12s) — abort");
                crate::ulti_log::fail("wifi", "connect timeout");
                let _ = controller.disconnect_async().await;
                Timer::after(Duration::from_millis(30)).await;
                crate::wifi_status::signal_fail();
                if apply_requested(last_applied_gen) {
                    skip_scan = true;
                    attempt = 0;
                    continue;
                }
                let wait = if attempt < 3 {
                    2
                } else if attempt < 8 {
                    5
                } else {
                    10
                };
                println!("[wifi] backoff {}s after timeout (interruptible)", wait);
                if interruptible_wait_secs(wait, last_applied_gen).await {
                    skip_scan = true;
                    attempt = 0;
                    was_connected = false;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum ConnectAbort {
    Apply,
    Timeout,
}

/// Sleep up to `secs`; return true if APPLY / gen change arrived (restart join).
async fn interruptible_wait_secs(secs: u64, last_applied_gen: u32) -> bool {
    let mut left = secs;
    while left > 0 {
        if apply_requested(last_applied_gen) {
            println!("[wifi] APPLY during backoff — abort, rejoin");
            return true;
        }
        Timer::after(Duration::from_secs(1)).await;
        left -= 1;
    }
    apply_requested(last_applied_gen)
}

async fn udp_task(stack: embassy_net::Stack<'_>) {
    loop {
        if stack.is_link_up() {
            if let Some(cfg) = stack.config_v4() {
                let o = cfg.address.address().octets();
                crate::ulti_log::ok("wifi", "DHCP got IP");
                println!("[wifi] got IP: {}.{}.{}.{}", o[0], o[1], o[2], o[3]);
                crate::wifi_status::signal_ok();
                request_immediate_announce();
                break;
            }
        }
        Timer::after(Duration::from_millis(400)).await;
    }

    let rx_meta = RX_META.init([PacketMetadata::EMPTY; 8]);
    let rx_buf = RX_BUF.init([0; UDP_RX_BUF]);
    let tx_meta = TX_META.init([PacketMetadata::EMPTY; 4]);
    let tx_buf = TX_BUF.init([0; 64]);

    // Bind with retry — never permanently exit the UDP task (that left devices
    // unreachable after a transient bind failure).
    let mut socket = UdpSocket::new(stack, rx_meta, rx_buf, tx_meta, tx_buf);
    loop {
        match socket.bind(ULTI_LIGHT_PORT) {
            Ok(()) => break,
            Err(e) => {
                println!("[wifi] UDP bind failed: {:?} — retry in 2s", e);
                crate::wifi_status::signal_fail();
                Timer::after(Duration::from_secs(2)).await;
            }
        }
    }
    crate::ulti_log::ok("udp", "listening 42424 + announce 42425");
    println!("[wifi] UDP listening on {}", ULTI_LIGHT_PORT);

    let mut buf = [0u8; 256];
    let mut last_announce = embassy_time::Instant::now();
    let mut had_ip = true;
    let mut need_rebind = false;

    loop {
        let has_ip = stack.is_link_up() && stack.config_v4().is_some();
        if !has_ip {
            if had_ip {
                println!("[wifi] link/IP lost — pause announce");
                crate::wifi_status::signal_fail();
                had_ip = false;
                need_rebind = true;
            }
            Timer::after(Duration::from_millis(400)).await;
            continue;
        }
        if !had_ip || need_rebind {
            // After IP loss the old socket may be dead; close + rebind before TX/RX.
            if need_rebind {
                socket.close();
                // Re-init metadata/buffers are still valid for the same stack.
                match socket.bind(ULTI_LIGHT_PORT) {
                    Ok(()) => {
                        println!("[wifi] UDP rebound after link restore");
                        need_rebind = false;
                    }
                    Err(e) => {
                        println!("[wifi] UDP rebind failed: {:?} — retry", e);
                        Timer::after(Duration::from_millis(500)).await;
                        continue;
                    }
                }
            }
            if let Some(cfg) = stack.config_v4() {
                let o = cfg.address.address().octets();
                println!(
                    "[wifi] link/IP restored: {}.{}.{}.{}",
                    o[0], o[1], o[2], o[3]
                );
                crate::wifi_status::signal_ok();
                request_immediate_announce();
            }
            had_ip = true;
        }

        let force = take_immediate_announce();
        if force || last_announce.elapsed().as_secs() >= ANNOUNCE_INTERVAL_SECS {
            if stack.config_v4().is_some() {
                let mut payload: heapless::String<32> = heapless::String::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut payload,
                    format_args!("ULTI-HERE {}", crate::device_activity::name()),
                );
                let dest = IpEndpoint::new(Ipv4Address::BROADCAST.into(), ANNOUNCE_PORT);
                // Burst 3 announces on force so hosts that miss one still see us.
                let rounds = if force { 3u8 } else { 1u8 };
                for i in 0..rounds {
                    if let Err(e) = socket.send_to(payload.as_bytes(), dest).await {
                        println!("[wifi] announce send failed: {:?}", e);
                    }
                    if i + 1 < rounds {
                        Timer::after(Duration::from_millis(80)).await;
                    }
                }
            }
            last_announce = embassy_time::Instant::now();
        }

        match embassy_futures::select::select(
            socket.recv_from(&mut buf),
            Timer::after(Duration::from_millis(50)),
        )
        .await
        {
            embassy_futures::select::Either::First(Ok((n, _meta))) => {
                if n < 2 {
                    // ignore
                } else if n >= 2 && buf[0] == 0x02 && buf[1] == 0x4D {
                    // Music binary: enqueue whole frame or drop whole frame.
                    // Partial enqueue desyncs the binary parser and can swallow ASCII.
                    let mut ok = true;
                    for &b in &buf[..n] {
                        if BLE_RX.try_send(b).is_err() {
                            ok = false;
                            break;
                        }
                    }
                    if !ok {
                        // Best-effort: nothing more we can do; next complete frame is fine.
                    }
                } else {
                    // Text / control lines — push what fits; host will resend critical cmds.
                    for &b in &buf[..n] {
                        if BLE_RX.try_send(b).is_err() {
                            break;
                        }
                    }
                }
            }
            embassy_futures::select::Either::First(Err(_)) => {
                Timer::after(Duration::from_millis(5)).await;
            }
            embassy_futures::select::Either::Second(_) => {}
        }
    }
}
