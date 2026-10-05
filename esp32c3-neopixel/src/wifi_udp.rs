//! WiFi UDP via `esp-radio` (same stack as BLE) + embassy-net.
//!
//! Listens on UDP 42424 for music/commands; announces `ULTI-HERE` on 42425.

use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_println::println;
use esp_radio::wifi::{
    ClientConfig, ModeConfig, WifiController, WifiDevice, WifiEvent, WifiStaState,
};
use static_cell::StaticCell;

use crate::ble_nus::BLE_RX;

pub const ULTI_LIGHT_PORT: u16 = 42424;
const ANNOUNCE_PORT: u16 = ULTI_LIGHT_PORT + 1;
const ANNOUNCE_INTERVAL_SECS: u64 = 3;
const UDP_RX_BUF: usize = 512;
const ANNOUNCE_PAYLOAD: &[u8] = b"ULTI-HERE";

static RX_META: StaticCell<[PacketMetadata; 8]> = StaticCell::new();
static RX_BUF: StaticCell<[u8; UDP_RX_BUF]> = StaticCell::new();
static TX_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
static TX_BUF: StaticCell<[u8; 64]> = StaticCell::new();
static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();

/// Run WiFi STA + UDP forever (controller + net stack + announce/RX).
pub async fn run_wifi_udp(
    mut controller: WifiController<'static>,
    device: WifiDevice<'static>,
    seed: u64,
) {
    println!("[wifi] STA + UDP listener starting (esp-radio)");

    let config = Config::dhcpv4(Default::default());
    let (stack, mut runner) = embassy_net::new(
        device,
        config,
        RESOURCES.init(StackResources::new()),
        seed,
    );

    // Drive the IP stack, connection logic, and UDP in parallel.
    embassy_futures::join::join3(
        runner.run(),
        wifi_controller_task(&mut controller),
        udp_task(stack),
    )
    .await;
}

async fn wifi_controller_task(controller: &mut WifiController<'static>) {
    loop {
        if crate::wifi_creds::take_apply() {
            println!("[wifi] credentials updated — reconnecting");
            let _ = controller.disconnect_async().await;
            Timer::after(Duration::from_millis(400)).await;
        }

        match esp_radio::wifi::sta_state() {
            WifiStaState::Connected => {
                // Connected — wait for disconnect or credential change.
                match embassy_futures::select::select(
                    controller.wait_for_event(WifiEvent::StaDisconnected),
                    Timer::after(Duration::from_secs(1)),
                )
                .await
                {
                    embassy_futures::select::Either::First(_) => {
                        println!("[wifi] disconnected");
                        Timer::after(Duration::from_millis(500)).await;
                    }
                    embassy_futures::select::Either::Second(_) => continue,
                }
            }
            _ => {
                let mut ssid = heapless::String::<32>::new();
                let mut pass = heapless::String::<64>::new();
                crate::wifi_creds::copy_creds(&mut ssid, &mut pass);
                println!("[wifi] connecting to SSID: {}", ssid.as_str());
                crate::wifi_status::signal_connecting();

                let client = match ClientConfig::try_from((ssid.as_str(), pass.as_str())) {
                    Ok(c) => c,
                    Err(_) => {
                        // Fallback builder style if try_from unavailable
                        ClientConfig::default()
                            .with_ssid(ssid.clone())
                            .with_password(pass.clone())
                    }
                };

                let mode = ModeConfig::Client(client);
                if let Err(e) = controller.set_config(&mode) {
                    println!("[wifi] set_config failed: {:?}", e);
                    crate::wifi_status::signal_fail();
                    Timer::after(Duration::from_secs(2)).await;
                    continue;
                }

                if !controller.is_started().unwrap_or(false) {
                    if let Err(e) = controller.start_async().await {
                        println!("[wifi] start failed: {:?}", e);
                        crate::wifi_status::signal_fail();
                        Timer::after(Duration::from_secs(2)).await;
                        continue;
                    }
                    println!("[wifi] started");
                }

                match controller.connect_async().await {
                    Ok(()) => {
                        println!("[wifi] connected to {}", ssid.as_str());
                        crate::wifi_status::signal_ok();
                    }
                    Err(e) => {
                        println!("[wifi] connect failed: {:?}", e);
                        crate::wifi_status::signal_fail();
                        Timer::after(Duration::from_secs(3)).await;
                    }
                }
            }
        }
    }
}

async fn udp_task(stack: Stack<'_>) {
    // Wait for DHCP
    loop {
        if stack.is_link_up() {
            if let Some(cfg) = stack.config_v4() {
                let o = cfg.address.address().octets();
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
    println!("[wifi] UDP listening on {}", ULTI_LIGHT_PORT);

    let mut buf = [0u8; 256];
    let mut last_announce = embassy_time::Instant::now();

    loop {
        if last_announce.elapsed().as_secs() >= ANNOUNCE_INTERVAL_SECS {
            if stack.config_v4().is_some() {
                use embassy_net::IpEndpoint;
                use embassy_net::Ipv4Address;
                let dest = IpEndpoint::new(Ipv4Address::BROADCAST.into(), ANNOUNCE_PORT);
                let _ = socket.send_to(ANNOUNCE_PAYLOAD, dest).await;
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
