//! WiFi UDP listener — receives music frames and commands over the network.
//!
//! Only compiled when the `wifi` feature is enabled.
//! Connects to the configured AP via DHCP, listens on port 42424 for binary
//! music frames (same 10-byte format as BLE) and text commands.
//!
//! Every 3 seconds it broadcasts "ULTI-HERE" to the desktop listener so the
//! host can discover the device and start unicasting reliable commands.

use embassy_futures::select::{select, Either};
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_hal::rng::Rng;
use esp_println::println;
use esp_wifi::wifi::{
    ClientConfiguration, Configuration, WifiController, WifiDevice, WifiEvent, WifiStaDevice,
};
use static_cell::StaticCell;

use crate::ble_nus::BLE_RX;

/// Credentials live in `wifi_creds` (defaults GS5 / Evci1881?, overridable via BLE/USB).

/// Port the desktop broadcasts to and the ESP listens on.
pub const ULTI_LIGHT_PORT: u16 = 42424;
/// Port the desktop listens on for "ULTI-HERE" announcements.
const ANNOUNCE_PORT: u16 = ULTI_LIGHT_PORT + 1;
/// Announce every 3s so the host discovers us within a few seconds.
const ANNOUNCE_INTERVAL_SECS: u64 = 3;

/// RX buffer for incoming UDP packets (max typical MTU payload).
const UDP_RX_BUF: usize = 512;

/// Announce string sent to the desktop listener.
const ANNOUNCE_PAYLOAD: &[u8] = b"ULTI-HERE";

/// Static cells for the network stack (must outlive 'static).
static RX_META: StaticCell<[PacketMetadata; 8]> = StaticCell::new();
static RX_BUF: StaticCell<[u8; UDP_RX_BUF]> = StaticCell::new();
static TX_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
static TX_BUF: StaticCell<[u8; 64]> = StaticCell::new();
static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
// Stack must live for 'static — held in StaticCell after init.
static STACK: StaticCell<Stack<WifiDevice<'static, WifiStaDevice>>> = StaticCell::new();

/// Initialize the WiFi stack and run the UDP listener.
/// This function never returns under normal operation.
pub async fn run_wifi_udp(
    controller: WifiController<'_>,
    device: WifiDevice<'_, WifiStaDevice>,
    rng_seed: u64,
) {
    println!("[wifi] initializing WiFi STA + UDP listener");

    let config = Config::dhcpv4(Default::default());
    let seed = rng_seed;

    // SAFETY: run_wifi_udp is only called once; StaticCell is initialized once.
    let stack = STACK.init(Stack::new(
        device,
        config,
        RESOURCES.init(StackResources::new()),
        seed,
    ));

    // Spawn the WiFi controller task
    let controller_task = wifi_controller_task(controller);
    let net_task = stack.run();

    // UDP listener task
    let udp_task = async {
        // Wait for IP address
        loop {
            if stack.is_link_up() {
                if let Some(config) = stack.config_v4() {
                    println!(
                        "[wifi] got IP: {}.{}.{}.{}",
                        config.address.address().octets()[0],
                        config.address.address().octets()[1],
                        config.address.address().octets()[2],
                        config.address.address().octets()[3]
                    );
                    crate::wifi_status::signal_ok();
                    break;
                }
            }
            Timer::after(Duration::from_millis(500)).await;
        }

        let rx_meta = RX_META.init([PacketMetadata::EMPTY; 8]);
        let rx_buf = RX_BUF.init([0; UDP_RX_BUF]);
        let tx_meta = TX_META.init([PacketMetadata::EMPTY; 4]);
        let tx_buf = TX_BUF.init([0; 64]);

        let mut socket = UdpSocket::new(stack, rx_meta, rx_buf, tx_meta, tx_buf);
        socket.bind(ULTI_LIGHT_PORT).expect("[wifi] UDP bind failed");

        let mut announce_buf = [0u8; 64];
        let mut last_announce = embassy_time::Instant::from_ticks(0);

        loop {
            // Announce ourselves periodically
            let now = embassy_time::Instant::now();
            if now.duration_since(last_announce).as_secs() >= ANNOUNCE_INTERVAL_SECS {
                if let Some(config) = stack.config_v4() {
                    let _ = socket.send_to(
                        ANNOUNCE_PAYLOAD,
                        (smoltcp::wire::Ipv4Address::BROADCAST, ANNOUNCE_PORT),
                    );
                    let _ = config; // suppress unused warning
                }
                last_announce = now;
            }

            // Receive incoming packets (non-blocking with short timeout)
            match socket.recv_from(&mut announce_buf).await {
                Ok((n, _remote)) => {
                    if n >= 2 {
                        // Feed bytes into the same BLE_RX channel that process_host_byte reads
                        for &b in &announce_buf[..n] {
                            let _ = BLE_RX.try_send(b);
                        }
                    }
                }
                Err(_) => {
                    Timer::after(Duration::from_millis(5)).await;
                }
            }
        }
    };

    // Run all three tasks concurrently
    select(controller_task, select(net_task, udp_task)).await;
}

async fn wifi_controller_task(mut controller: WifiController<'_>) {
    loop {
        // Host pushed new credentials → force reconnect.
        if crate::wifi_creds::take_apply() {
            println!("[wifi] credentials updated — disconnecting to rejoin");
            let _ = controller.disconnect().await;
            Timer::after(Duration::from_millis(300)).await;
        }

        if esp_wifi::wifi::wifi_state() == esp_wifi::wifi::WifiState::StaConnected {
            // Stay connected; poll apply flag periodically.
            match embassy_futures::select::select(
                controller.wait_for_event(WifiEvent::StaDisconnected),
                Timer::after(Duration::from_secs(1)),
            )
            .await
            {
                embassy_futures::select::Either::First(Ok(_)) => {
                    println!("[wifi] disconnected, reconnecting…");
                    Timer::after(Duration::from_millis(500)).await;
                }
                embassy_futures::select::Either::First(Err(e)) => {
                    println!("[wifi] wait_for_event error: {:?}", e);
                    Timer::after(Duration::from_secs(1)).await;
                }
                embassy_futures::select::Either::Second(_) => {
                    // timer — loop back to check take_apply
                    continue;
                }
            }
        }

        let mut ssid: heapless::String<32> = heapless::String::new();
        let mut pass: heapless::String<64> = heapless::String::new();
        crate::wifi_creds::copy_creds(&mut ssid, &mut pass);
        println!("[wifi] connecting to SSID: {}", ssid.as_str());
        crate::wifi_status::signal_connecting();

        let client_config = Configuration::Client(ClientConfiguration {
            ssid: ssid.clone(),
            password: pass,
            ..Default::default()
        });

        if let Err(e) = controller.set_configuration(&client_config).await {
            println!("[wifi] set_configuration failed: {:?}", e);
            crate::wifi_status::signal_fail();
            Timer::after(Duration::from_secs(2)).await;
            continue;
        }

        match controller.start().await {
            Ok(_) => println!("[wifi] WiFi started"),
            Err(e) => {
                println!("[wifi] WiFi start failed: {:?}", e);
                crate::wifi_status::signal_fail();
                Timer::after(Duration::from_secs(2)).await;
                continue;
            }
        }

        match controller.connect().await {
            Ok(_) => {
                println!("[wifi] connected to {}", ssid.as_str());
                // Green briefly; IP acquisition will refresh Ok again.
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
