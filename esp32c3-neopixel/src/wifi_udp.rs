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

async fn wifi_controller_task(controller: &mut WifiController<'static>) {
    loop {
        if crate::wifi_creds::take_apply() {
            crate::ulti_log::stage("wifi", "WAPPLY — disconnect + reconnect");
            println!("[wifi] credentials updated — disconnect + reconnect");
            let _ = controller.disconnect_async().await;
            Timer::after(Duration::from_millis(400)).await;
        }

        // Try connect (or reconnect after disconnect).
        let mut ssid = heapless::String::<32>::new();
        let mut pass = heapless::String::<64>::new();
        crate::wifi_creds::copy_creds(&mut ssid, &mut pass);
        crate::ulti_log::stage("wifi", "STA connect attempt");
        println!("[wifi] connecting to SSID: {}", ssid.as_str());
        crate::wifi_status::signal_connecting();

        let station_cfg = StationConfig::default()
            .with_ssid(ssid.as_str())
            .with_password(String::from(pass.as_str()));

        if let Err(e) = controller.set_config(&WifiConfig::Station(station_cfg)) {
            crate::ulti_log::fail("wifi", "set_config failed");
            println!("[wifi] set_config failed: {:?}", e);
            crate::wifi_status::signal_fail();
            Timer::after(Duration::from_secs(2)).await;
            continue;
        }

        match controller.connect_async().await {
            Ok(_info) => {
                crate::ulti_log::ok("wifi", "STA connected");
                println!("[wifi] connected to {}", ssid.as_str());
                crate::wifi_status::signal_ok();
                // Remember last successful join for next power-cycle.
                crate::wifi_creds::save_to_flash();
                // Stay here until disconnect or new credentials.
                loop {
                    if crate::wifi_creds::take_apply() {
                        println!("[wifi] apply while connected — disconnecting");
                        let _ = controller.disconnect_async().await;
                        break;
                    }
                    match embassy_futures::select::select(
                        controller.wait_for_disconnect_async(),
                        Timer::after(Duration::from_secs(1)),
                    )
                    .await
                    {
                        embassy_futures::select::Either::First(Ok(_)) => {
                            println!("[wifi] disconnected by AP/link");
                            break;
                        }
                        embassy_futures::select::Either::First(Err(e)) => {
                            println!("[wifi] wait_for_disconnect err: {:?}", e);
                            break;
                        }
                        embassy_futures::select::Either::Second(_) => {}
                    }
                }
            }
            Err(e) => {
                crate::ulti_log::fail("wifi", "connect_async failed");
                println!("[wifi] connect failed: {:?}", e);
                crate::wifi_status::signal_fail();
                Timer::after(Duration::from_secs(3)).await;
            }
        }
    }
}

async fn udp_task(stack: embassy_net::Stack<'_>) {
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

    loop {
        if last_announce.elapsed().as_secs() >= ANNOUNCE_INTERVAL_SECS {
            if stack.config_v4().is_some() {
                // "ULTI-HERE idle|music|game" — PC parses mode for live status.
                let mut payload: heapless::String<32> = heapless::String::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut payload,
                    format_args!("ULTI-HERE {}", crate::device_activity::name()),
                );
                let dest = IpEndpoint::new(Ipv4Address::BROADCAST.into(), ANNOUNCE_PORT);
                let _ = socket.send_to(payload.as_bytes(), dest).await;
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
