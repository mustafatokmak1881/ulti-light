//! WiFi STA connection task — console logs every phase.

use embassy_net::{Config, Ipv4Address, Ipv4Cidr, Runner, StackResources, StaticConfigV4};
use embassy_time::{Duration, Timer};
use esp_hal::rng::Rng;
use esp_println::println;
use esp_radio::{
    Controller,
    wifi::{
        AuthMethod, ClientConfig, ModeConfig, WifiController, WifiDevice, WifiEvent, WifiStaState,
    },
};
use heapless::Vec;
use static_cell::StaticCell;

use crate::constants::{
    WIFI_EMBEDDED_PASSWORD, WIFI_EMBEDDED_SSID, WIFI_GATEWAY, WIFI_HTTP_PORT, WIFI_PREFIX_LEN,
    WIFI_STATIC_IP,
};
use crate::wifi_cred::{self, WifiPhase};

macro_rules! mk_static {
    ($t:ty, $val:expr) => {{
        static STATIC_CELL: StaticCell<$t> = StaticCell::new();
        STATIC_CELL.uninit().write(($val))
    }};
}

pub type NetStack = embassy_net::Stack<'static>;

pub fn init_stack(
    radio_ctrl: &'static Controller<'static>,
    wifi: esp_hal::peripherals::WIFI<'static>,
    rng: Rng,
) -> (WifiController<'static>, NetStack, Runner<'static, WifiDevice<'static>>) {
    let (controller, interfaces) =
        esp_radio::wifi::new(radio_ctrl, wifi, Default::default()).expect("wifi new");
    let wifi_interface = interfaces.sta;

    let addr = Ipv4Address::new(
        WIFI_STATIC_IP[0],
        WIFI_STATIC_IP[1],
        WIFI_STATIC_IP[2],
        WIFI_STATIC_IP[3],
    );
    let gw = Ipv4Address::new(
        WIFI_GATEWAY[0],
        WIFI_GATEWAY[1],
        WIFI_GATEWAY[2],
        WIFI_GATEWAY[3],
    );
    let config = Config::ipv4_static(StaticConfigV4 {
        address: Ipv4Cidr::new(addr, WIFI_PREFIX_LEN),
        gateway: Some(gw),
        dns_servers: Vec::new(),
    });

    let seed = (rng.random() as u64) << 32 | rng.random() as u64;
    let (stack, runner) = embassy_net::new(
        wifi_interface,
        config,
        mk_static!(StackResources<3>, StackResources::<3>::new()),
        seed,
    );
    (controller, stack, runner)
}

/// Load embedded SSID/password and queue an immediate connect.
pub fn boot_provision_embedded() {
    println!("[wifi][1/5] gomulu SSID yukleniyor: '{}'", WIFI_EMBEDDED_SSID);
    let ssid_ok = wifi_cred::set_ssid(WIFI_EMBEDDED_SSID.as_bytes());
    let pass_ok = wifi_cred::set_password(WIFI_EMBEDDED_PASSWORD.as_bytes());
    println!(
        "[wifi][2/5] kimlik bilgisi ok={} pass_ok={} (parola loglanmaz)",
        ssid_ok, pass_ok
    );
    wifi_cred::request_connect();
    println!("[wifi][3/5] baglanma istegi kuyruga alindi");
    println!(
        "[wifi] hedef UI http://{}.{}.{}.{}:{}",
        WIFI_STATIC_IP[0],
        WIFI_STATIC_IP[1],
        WIFI_STATIC_IP[2],
        WIFI_STATIC_IP[3],
        WIFI_HTTP_PORT
    );
}

#[embassy_executor::task]
pub async fn net_task(mut runner: Runner<'static, WifiDevice<'static>>) {
    runner.run().await
}

#[embassy_executor::task]
pub async fn wifi_ip_watch_task(stack: NetStack) {
    let mut announced = false;
    loop {
        if stack.is_link_up() {
            if let Some(cfg) = stack.config_v4() {
                if !announced {
                    println!(
                        "[wifi][5/5] IP hazir: {}  | panel: http://{}:{}",
                        cfg.address,
                        cfg.address.address(),
                        WIFI_HTTP_PORT
                    );
                    announced = true;
                }
            }
        } else if announced {
            println!("[wifi] link dustu — IP watch reset");
            announced = false;
        }
        Timer::after(Duration::from_millis(1000)).await;
    }
}

#[embassy_executor::task]
pub async fn wifi_connection_task(mut controller: WifiController<'static>) {
    println!("[wifi] connection task hazir");
    let mut started = false;

    loop {
        while !wifi_cred::take_connect_request() {
            if matches!(esp_radio::wifi::sta_state(), WifiStaState::Connected) {
                controller.wait_for_event(WifiEvent::StaDisconnected).await;
                println!("[wifi] AP baglantisi koptu — 8sn sonra tekrar");
                wifi_cred::set_phase(WifiPhase::Idle);
                Timer::after(Duration::from_secs(8)).await;
                wifi_cred::request_connect();
            }
            Timer::after(Duration::from_millis(250)).await;
        }

        let Some((ssid, pass)) = wifi_cred::copy_credentials() else {
            println!("[wifi] connect istendi ama SSID bos");
            wifi_cred::set_phase(WifiPhase::Failed);
            continue;
        };

        wifi_cred::set_phase(WifiPhase::Connecting);
        // Router screenshot: WPA3-Kişisel only — tek auth.
        let auth = AuthMethod::Wpa3Personal;
        println!(
            "[wifi][4/5] baglanma deneniyor → SSID='{}' auth={:?}",
            ssid.as_str(),
            auth
        );

        if !started {
            // Start radio first so we can scan.
            let boot_cfg = ModeConfig::Client(
                ClientConfig::default()
                    .with_ssid(ssid.as_str().into())
                    .with_password(pass.as_str().into())
                    .with_auth_method(auth),
            );
            if let Err(e) = controller.set_config(&boot_cfg) {
                println!("[wifi] set_config hata: {:?}", e);
                wifi_cred::set_phase(WifiPhase::Failed);
                Timer::after(Duration::from_secs(15)).await;
                wifi_cred::request_connect();
                continue;
            }
            println!("[wifi] radyo baslatiliyor...");
            if let Err(e) = controller.start_async().await {
                println!("[wifi] start hata: {:?}", e);
                wifi_cred::set_phase(WifiPhase::Failed);
                Timer::after(Duration::from_secs(15)).await;
                wifi_cred::request_connect();
                continue;
            }
            started = true;
            println!("[wifi] radyo aktif");
        }

        // Scan: SSID görünüyor mu / hangi auth?
        {
            use esp_radio::wifi::ScanConfig;
            println!("[wifi] tarama...");
            match controller
                .scan_with_config_async(ScanConfig::default().with_max(20))
                .await
            {
                Ok(aps) => {
                    let mut found = false;
                    for ap in aps.iter() {
                        if ap.ssid.as_str() == ssid.as_str() {
                            found = true;
                            println!(
                                "[wifi] AP BULUNDU ssid='{}' ch={} rssi={} auth={:?}",
                                ap.ssid, ap.channel, ap.signal_strength, ap.auth_method
                            );
                        }
                    }
                    if !found {
                        println!(
                            "[wifi] UYARI: '{}' taramada YOK — 2.4GHz mi, SSID dogru mu?",
                            ssid.as_str()
                        );
                    }
                }
                Err(e) => println!("[wifi] tarama hata: {:?}", e),
            }
        }

        if matches!(esp_radio::wifi::sta_state(), WifiStaState::Connected) {
            let _ = controller.disconnect_async().await;
            Timer::after(Duration::from_millis(500)).await;
        }

        let client_config = ModeConfig::Client(
            ClientConfig::default()
                .with_ssid(ssid.as_str().into())
                .with_password(pass.as_str().into())
                .with_auth_method(auth),
        );
        if let Err(e) = controller.set_config(&client_config) {
            println!("[wifi] set_config hata: {:?}", e);
            wifi_cred::set_phase(WifiPhase::Failed);
            Timer::after(Duration::from_secs(15)).await;
            wifi_cred::request_connect();
            continue;
        }

        println!("[wifi] AP'ye baglaniliyor...");
        match controller.connect_async().await {
            Ok(()) => {
                println!("[wifi] baglandi (STA up) — IP watch bekleniyor");
                wifi_cred::set_phase(WifiPhase::Connected);
            }
            Err(e) => {
                println!("[wifi] baglanti BASARISIZ: {:?}", e);
                println!("[wifi] === MODEM AYARI GEREKIYOR ===");
                println!("[wifi] Windows: Galatasaray_2.4GHz = WPA3-Kisisel (AES)");
                println!("[wifi] ESP32-C3 bu agda 'Disconnected' veriyor.");
                println!("[wifi] Cozum: modemde bu SSIDi WPA2/WPA3 veya WPA2-Kisisel yap.");
                println!("[wifi] Kod/parola degil — router guvenlik turu.");
                wifi_cred::set_phase(WifiPhase::Failed);
                let _ = controller.disconnect_async().await;
                Timer::after(Duration::from_secs(20)).await;
                wifi_cred::request_connect();
            }
        }
    }
}
