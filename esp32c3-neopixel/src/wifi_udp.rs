//! WiFi UDP via `esp-radio` 0.18 + embassy-net 0.9.
//!
//! Listens on UDP 42424; announces `ULTI-HERE` on 42425.

use alloc::string::String;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config as NetConfig, IpEndpoint, Ipv4Address, StackResources};
use embassy_time::{Duration, Timer};
use esp_println::println;
use esp_radio::wifi::{
    sta::StationConfig, Config as WifiConfig, Interface, WifiController,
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
static RESOURCES: StaticCell<StackResources<8>> = StaticCell::new();

/// Run WiFi STA + UDP forever.
pub async fn run_wifi_udp(
    mut controller: WifiController<'static>,
    station: Interface<'static>,
    seed: u64,
) {
    crate::ulti_log::stage("wifi", "run_wifi_udp entered");
    println!("[wifi] STA + UDP (esp-radio 0.18)");

    let net_config = NetConfig::dhcpv4(Default::default());
    let (stack, mut runner) = embassy_net::new(
        station,
        net_config,
        RESOURCES.init(StackResources::new()),
        seed,
    );

    embassy_futures::join::join(
        runner.run(),
        embassy_futures::join::join3(
            wifi_controller_task(&mut controller),
            udp_task(stack),
            crate::http_info::run_http(stack),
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
    let _ = controller.disconnect_async().await;
    // If already down, wait_for_disconnect may never fire — always time-box.
    match embassy_futures::select::select(
        controller.wait_for_disconnect_async(),
        Timer::after(Duration::from_millis(800)),
    )
    .await
    {
        embassy_futures::select::Either::First(Ok(info)) => {
            println!(
                "[wifi] hard_disconnect: event reason={:?} rssi={}",
                info.reason, info.rssi
            );
        }
        embassy_futures::select::Either::First(Err(e)) => {
            println!("[wifi] hard_disconnect: wait err {:?}", e);
        }
        embassy_futures::select::Either::Second(_) => {
            println!("[wifi] hard_disconnect: settle timeout (link already down or stuck)");
            // Second poke in case the first disconnect was ignored while still associating.
            let _ = controller.disconnect_async().await;
        }
    }
    Timer::after(Duration::from_millis(300)).await;
    println!("[wifi] hard_disconnect: done");
}

async fn wifi_controller_task(controller: &mut WifiController<'static>) {
    let mut attempt: u32 = 0;
    // True after a successful STA join until the next disconnect/APPLY.
    let mut was_connected = false;
    let mut last_applied_gen: u32 = 0;

    loop {
        // ── New credentials: MUST tear down old STA before set_config/connect ──
        let pending = crate::wifi_creds::apply_pending();
        let gen = crate::wifi_creds::cred_generation();
        if pending || gen != last_applied_gen && gen > 0 {
            crate::ulti_log::stage("wifi", "WAPPLY — hard disconnect + rejoin");
            println!(
                "[wifi] credentials updated (pending={} gen={} last_gen={}) — close old link",
                pending, gen, last_applied_gen
            );
            crate::wifi_status::signal_cred_rx();
            hard_disconnect(controller).await;
            attempt = 0;
            was_connected = false;
            // Do NOT clear_apply yet — clear only after set_config accepts new creds.
        }

        attempt = attempt.wrapping_add(1);
        let mut ssid = heapless::String::<32>::new();
        let mut pass = heapless::String::<64>::new();
        crate::wifi_creds::copy_creds(&mut ssid, &mut pass);

        crate::ulti_log::stage("wifi", "STA connect attempt");
        println!(
            "[wifi] attempt #{}: SSID={} pass_len={} was_connected={} apply_pending={}",
            attempt,
            ssid.as_str(),
            pass.len(),
            was_connected,
            crate::wifi_creds::apply_pending()
        );
        if ssid.is_empty() {
            println!("[wifi] rejected: empty SSID — waiting for WSSID/WPASS/WAPPLY");
            crate::wifi_status::signal_fail();
            // Still sticky: don't clear apply while SSID empty.
            if interruptible_wait_secs(5).await {
                continue;
            }
            continue;
        }
        crate::wifi_status::signal_connecting();

        // Fresh APPLY while preparing — restart so we hard-disconnect again.
        if crate::wifi_creds::apply_pending()
            && crate::wifi_creds::cred_generation() != last_applied_gen
            && was_connected
        {
            println!("[wifi] APPLY still pending before scan — hard disconnect again");
            hard_disconnect(controller).await;
            was_connected = false;
        }

        let (seen, best_rssi) = scan_and_log(controller, ssid.as_str()).await;
        if let Some(r) = best_rssi {
            println!(
                "[wifi] target visible: yes rssi={} ({})",
                r,
                rssi_label(r)
            );
        } else if !seen {
            println!("[wifi] target visible: no — connect will likely fail");
        }

        // APPLY may have landed during scan with even newer creds.
        if crate::wifi_creds::cred_generation() != last_applied_gen
            && crate::wifi_creds::apply_pending()
            && crate::wifi_creds::cred_generation() > last_applied_gen
        {
            // Reload ssid/pass after possible mid-scan provision
            ssid.clear();
            pass.clear();
            crate::wifi_creds::copy_creds(&mut ssid, &mut pass);
            println!(
                "[wifi] creds changed during scan — using SSID={} pass_len={}",
                ssid.as_str(),
                pass.len()
            );
            hard_disconnect(controller).await;
        }

        println!("[wifi] stage: set_config(Station)...");
        let station_cfg = StationConfig::default()
            .with_ssid(ssid.as_str())
            .with_password(String::from(pass.as_str()));

        if let Err(e) = controller.set_config(&WifiConfig::Station(station_cfg)) {
            crate::ulti_log::fail("wifi", "set_config failed");
            println!("[wifi] rejected: set_config failed: {:?}", e);
            crate::wifi_status::signal_fail();
            // Keep apply sticky so next loop retries with hard disconnect.
            if interruptible_wait_secs(2).await {
                attempt = 0;
                was_connected = false;
            }
            continue;
        }
        println!("[wifi] stage: set_config ok — calling connect_async...");

        // Remember which gen this connect attempt targets. clear_apply only on success
        // so a failed join keeps sticky APPLY and forces another hard_disconnect.
        let attempt_gen = crate::wifi_creds::cred_generation();

        match controller.connect_async().await {
            Ok(_info) => {
                crate::ulti_log::ok("wifi", "STA connected");
                println!(
                    "[wifi] connected to {} (attempt #{})",
                    ssid.as_str(),
                    attempt
                );
                last_applied_gen = attempt_gen;
                crate::wifi_creds::clear_apply();
                crate::wifi_status::signal_ok();
                crate::wifi_creds::save_to_flash();
                attempt = 0;
                // was_connected is set only when leaving the health loop (drop vs APPLY).

                // Health loop: sticky apply / gen change → tear down and rejoin.
                loop {
                    if crate::wifi_creds::apply_pending()
                        || crate::wifi_creds::cred_generation() != last_applied_gen
                    {
                        println!(
                            "[wifi] APPLY/gen while connected (gen={} last={}) — closing old link",
                            crate::wifi_creds::cred_generation(),
                            last_applied_gen
                        );
                        crate::wifi_status::signal_cred_rx();
                        hard_disconnect(controller).await;
                        was_connected = false;
                        break;
                    }
                    match embassy_futures::select::select(
                        controller.wait_for_disconnect_async(),
                        Timer::after(Duration::from_millis(150)),
                    )
                    .await
                    {
                        embassy_futures::select::Either::First(Ok(info)) => {
                            println!(
                                "[wifi] disconnected by AP/link: {:?} rssi={} ({})",
                                info.reason,
                                info.rssi,
                                rssi_label(info.rssi)
                            );
                            crate::wifi_status::signal_fail();
                            was_connected = true; // prefer fast retry after drop
                            break;
                        }
                        embassy_futures::select::Either::First(Err(e)) => {
                            println!("[wifi] wait_for_disconnect err: {:?}", e);
                            crate::wifi_status::signal_fail();
                            was_connected = true;
                            break;
                        }
                        embassy_futures::select::Either::Second(_) => {}
                    }
                }
            }
            Err(e) => {
                crate::ulti_log::fail("wifi", "connect_async failed");
                match &e {
                    esp_radio::wifi::WifiError::Disconnected(info) => {
                        println!(
                            "[wifi] rejected: reason={:?} ssid={:?} bssid={:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} rssi={} ({})",
                            info.reason,
                            info.ssid,
                            info.bssid[0],
                            info.bssid[1],
                            info.bssid[2],
                            info.bssid[3],
                            info.bssid[4],
                            info.bssid[5],
                            info.rssi,
                            rssi_label(info.rssi)
                        );
                        println!(
                            "[wifi] hint: AuthenticationExpired often = wrong pass, weak RF, or unset max_tx_power (esp-hal#5631)"
                        );
                    }
                    other => {
                        println!("[wifi] rejected: {:?}", other);
                    }
                }
                crate::wifi_status::signal_fail();

                let wait = if was_connected {
                    was_connected = false;
                    if attempt < 5 {
                        2
                    } else if attempt < 12 {
                        5
                    } else {
                        10
                    }
                } else if attempt < 3 {
                    5
                } else if attempt < 8 {
                    12
                } else {
                    20
                };
                println!(
                    "[wifi] backoff {}s before retry (interruptible on APPLY)",
                    wait
                );
                if interruptible_wait_secs(wait).await {
                    attempt = 0;
                    was_connected = false;
                }
            }
        }
    }
}

/// Sleep up to `secs`, waking early if sticky APPLY is set.
/// Returns `true` when apply is pending (caller should restart).
async fn interruptible_wait_secs(secs: u64) -> bool {
    let mut left = secs;
    while left > 0 {
        if crate::wifi_creds::apply_pending() {
            println!("[wifi] APPLY during backoff — abort wait, rejoin");
            return true;
        }
        Timer::after(Duration::from_secs(1)).await;
        left -= 1;
    }
    crate::wifi_creds::apply_pending()
}

async fn udp_task(stack: embassy_net::Stack<'_>) {
    // Wait for first DHCP lease.
    loop {
        if stack.is_link_up() {
            if let Some(cfg) = stack.config_v4() {
                let o = cfg.address.address().octets();
                crate::ulti_log::ok("wifi", "DHCP got IP");
                println!("[wifi] got IP: {}.{}.{}.{}", o[0], o[1], o[2], o[3]);
                crate::wifi_status::signal_ok();
                break;
            }
        }
        Timer::after(Duration::from_millis(400)).await;
    }

    let rx_meta = RX_META.init([PacketMetadata::EMPTY; 8]);
    let rx_buf = RX_BUF.init([0; UDP_RX_BUF]);
    let tx_meta = TX_META.init([PacketMetadata::EMPTY; 4]);
    let tx_buf = TX_BUF.init([0; 64]);

    let mut socket = UdpSocket::new(stack, rx_meta, rx_buf, tx_meta, tx_buf);
    if let Err(e) = socket.bind(ULTI_LIGHT_PORT) {
        println!("[wifi] UDP bind failed: {:?}", e);
        crate::wifi_status::signal_fail();
        return;
    }
    crate::ulti_log::ok("udp", "listening 42424 + announce 42425");
    println!("[wifi] UDP listening on {}", ULTI_LIGHT_PORT);

    let mut buf = [0u8; 256];
    let mut last_announce = embassy_time::Instant::now();
    let mut had_ip = true;
    let mut force_announce = true;

    loop {
        // Modem/AP reboot: link drops, DHCP lease vanishes. Wait for IP again and
        // force an immediate ULTI-HERE so Tauri rediscovers us without a restart.
        let has_ip = stack.is_link_up() && stack.config_v4().is_some();
        if !has_ip {
            if had_ip {
                println!("[wifi] link/IP lost — pausing announce until DHCP returns");
                crate::wifi_status::signal_fail();
                had_ip = false;
            }
            Timer::after(Duration::from_millis(400)).await;
            continue;
        }
        if !had_ip {
            if let Some(cfg) = stack.config_v4() {
                let o = cfg.address.address().octets();
                println!(
                    "[wifi] link/IP restored: {}.{}.{}.{} — announcing now",
                    o[0], o[1], o[2], o[3]
                );
                crate::wifi_status::signal_ok();
                force_announce = true;
            }
            had_ip = true;
        }

        if force_announce || last_announce.elapsed().as_secs() >= ANNOUNCE_INTERVAL_SECS {
            if stack.config_v4().is_some() {
                let mut payload: heapless::String<32> = heapless::String::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut payload,
                    format_args!("ULTI-HERE {}", crate::device_activity::name()),
                );
                let dest = IpEndpoint::new(Ipv4Address::BROADCAST.into(), ANNOUNCE_PORT);
                if let Err(e) = socket.send_to(payload.as_bytes(), dest).await {
                    println!("[wifi] announce send failed: {:?}", e);
                }
            }
            last_announce = embassy_time::Instant::now();
            force_announce = false;
        }

        match embassy_futures::select::select(
            socket.recv_from(&mut buf),
            Timer::after(Duration::from_millis(50)),
        )
        .await
        {
            embassy_futures::select::Either::First(Ok((n, _meta))) => {
                if n >= 2 {
                    for &b in &buf[..n] {
                        let _ = BLE_RX.try_send(b);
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
