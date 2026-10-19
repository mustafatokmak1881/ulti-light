//! Nordic UART Service (NUS) peripheral — advertises as ULTI-LIGHT.

use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::join::join;
use embassy_futures::select::{select, Either};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Timer};
use esp_println::println;
use esp_radio::ble::controller::BleConnector;
use heapless::Vec;
use trouble_host::prelude::*;

use crate::ble_trace;

pub const DEVICE_NAME: &str = "ULTI-LIGHT";

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 2;
const BLE_RX_CAP: usize = 512;
const BLE_TX_CAP: usize = 4;
const NUS_PAYLOAD: usize = 180;

/// Faster than default 160 ms — Windows / phone scans catch ULTI-LIGHT more reliably.
const ADV_INTERVAL_MIN_MS: u64 = 50;
const ADV_INTERVAL_MAX_MS: u64 = 100;
/// Restart advertising periodically so a stuck accept/controller state recovers.
const ADV_REFRESH_SECS: u64 = 25;

/// Host → device bytes (NUS RX writes).
pub static BLE_RX: Channel<CriticalSectionRawMutex, u8, BLE_RX_CAP> = Channel::new();
/// Device → host payloads (NUS TX notifications).
static BLE_TX: Channel<CriticalSectionRawMutex, Vec<u8, NUS_PAYLOAD>, BLE_TX_CAP> = Channel::new();

static BLE_LINK_UP: AtomicBool = AtomicBool::new(false);

pub fn ble_connected() -> bool {
    BLE_LINK_UP.load(Ordering::Relaxed)
}

pub fn queue_tx(data: &[u8]) {
    if !ble_connected() {
        return;
    }
    let mut v = Vec::new();
    if v.extend_from_slice(data).is_err() {
        return;
    }
    let _ = BLE_TX.try_send(v);
}

#[gatt_server]
struct Server {
    nus: NusService,
}

#[gatt_service(uuid = "6e400001-b5a3-f393-e0a9-e50e24dcca9e")]
struct NusService {
    #[characteristic(
        uuid = "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
        write,
        write_without_response,
        value = [0; NUS_PAYLOAD]
    )]
    rx: [u8; NUS_PAYLOAD],
    #[characteristic(uuid = "6e400003-b5a3-f393-e0a9-e50e24dcca9e", read, notify, value = [0; NUS_PAYLOAD])]
    tx: [u8; NUS_PAYLOAD],
}

type EspController<'d> = ExternalController<BleConnector<'d>, 20>;

/// Per-chip static-random BLE address from eFuse MAC.
/// Keeps the name "ULTI-LIGHT" shared while every unit is uniquely addressable
/// so multi-device centrals (Tauri) can hold several links at once.
fn unique_ble_address() -> Address {
    let mac = esp_hal::efuse::base_mac_address();
    let b = mac.as_bytes();
    let mut addr = [0u8; 6];
    addr.copy_from_slice(b);
    // BLE static random: two MSBs of the first octet must be 1.
    addr[0] |= 0xC0;
    Address::random(addr)
}

pub async fn run<'d>(connector: BleConnector<'d>) {
    ble_trace::stage("1/9 run() started");

    let controller: EspController<'_> = ExternalController::new(connector);
    ble_trace::ok("2/9 BleConnector -> ExternalController");

    let address = unique_ble_address();
    println!("[ble][stage] 3/9 unique BLE address: {:?}", address);

    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    ble_trace::ok("4/9 HostResources ready");

    let stack = trouble_host::new(controller, &mut resources).set_random_address(address);
    ble_trace::ok("5/9 trouble_host::new + set_random_address");

    let Host {
        mut peripheral,
        runner,
        ..
    } = stack.build();
    ble_trace::ok("6/9 stack.build() — runner + peripheral ready");

    let server = match Server::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: DEVICE_NAME,
        appearance: &appearance::power_device::GENERIC_POWER_DEVICE,
    })) {
        Ok(s) => {
            ble_trace::ok("7/9 GATT NUS server created");
            s
        }
        Err(e) => {
            println!("[ble][fail] 7/9 GATT server error: {:?}", e);
            return;
        }
    };

    ble_trace::stage("8/9 runner + advertise loop starting");
    let _ = join(ble_task(runner), advertise_loop(&mut peripheral, &server)).await;
    ble_trace::warn("9/9 run() ended unexpectedly");
}

async fn advertise_loop<'values, 'server, C: Controller>(
    peripheral: &mut Peripheral<'values, C, DefaultPacketPool>,
    server: &'server Server<'values>,
) {
    let mut round: u32 = 0;
    loop {
        round = round.wrapping_add(1);
        println!("[ble][stage] adv round #{}: calling advertise()", round);

        match advertise(peripheral, server, round).await {
            Ok(AdvOutcome::Connected(conn)) => {
                BLE_LINK_UP.store(true, Ordering::Relaxed);
                println!("[ble][ok] adv round #{}: central connected", round);
                let a = gatt_events_task(&server, &conn);
                let b = tx_notify_task(&server, &conn);
                select(a, b).await;
                BLE_LINK_UP.store(false, Ordering::Relaxed);
                println!(
                    "[ble][warn] adv round #{}: connection dropped, re-advertising",
                    round
                );
                // Brief gap helps the controller settle before re-advertise.
                Timer::after_millis(400).await;
            }
            Ok(AdvOutcome::Refresh) => {
                println!(
                    "[ble][ok] adv round #{}: {}s refresh — advertising restarting",
                    round, ADV_REFRESH_SECS
                );
            }
            Err(e) => {
                println!("[ble][fail] adv round #{}: error -> {:?}", round, e);
                Timer::after_secs(2).await;
            }
        }
    }
}

enum AdvOutcome<'values, 'server> {
    Connected(GattConnection<'values, 'server, DefaultPacketPool>),
    Refresh,
}

async fn ble_task<C: Controller, P: PacketPool>(mut runner: Runner<'_, C, P>) {
    ble_trace::stage("runner task started");
    let mut ticks: u32 = 0;
    loop {
        ticks = ticks.wrapping_add(1);
        if ticks == 1 {
            ble_trace::ok("runner first run() — HCI should be active");
        } else if ticks % 100 == 0 {
            println!("[ble][stage] runner.run() tick #{}", ticks);
        }
        if let Err(e) = runner.run().await {
            println!("[ble][fail] runner error (tick #{}): {:?}", ticks, e);
            Timer::after_secs(1).await;
        }
    }
}

async fn advertise<'values, 'server, C: Controller>(
    peripheral: &mut Peripheral<'values, C, DefaultPacketPool>,
    server: &'server Server<'values>,
    round: u32,
) -> Result<AdvOutcome<'values, 'server>, BleHostError<C::Error>> {
    println!("[ble][stage] adv #{}: preparing advertisement packet", round);

    let mut advertiser_data = [0u8; 31];
    let len = match AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteLocalName(DEVICE_NAME.as_bytes()),
        ],
        &mut advertiser_data[..],
    ) {
        Ok(n) => n,
        Err(e) => {
            println!("[ble][fail] adv #{}: encode_slice error: {:?}", round, e);
            return Err(e.into());
        }
    };

    // Some scanners only surface the name from the scan response.
    let mut scan_data = [0u8; 31];
    let scan_len = match AdStructure::encode_slice(
        &[AdStructure::CompleteLocalName(DEVICE_NAME.as_bytes())],
        &mut scan_data[..],
    ) {
        Ok(n) => n,
        Err(e) => {
            println!("[ble][fail] adv #{}: scan_data encode error: {:?}", round, e);
            return Err(e.into());
        }
    };
    println!(
        "[ble][ok] adv #{}: advertisement {} bytes, scan rsp {} bytes",
        round, len, scan_len
    );

    let params = AdvertisementParameters {
        interval_min: Duration::from_millis(ADV_INTERVAL_MIN_MS),
        interval_max: Duration::from_millis(ADV_INTERVAL_MAX_MS),
        tx_power: TxPower::Plus8dBm,
        ..Default::default()
    };

    println!("[ble][stage] adv #{}: peripheral.advertise()...", round);
    let advertiser = match peripheral
        .advertise(
            &params,
            Advertisement::ConnectableScannableUndirected {
                adv_data: &advertiser_data[..len],
                scan_data: &scan_data[..scan_len],
            },
        )
        .await
    {
        Ok(a) => a,
        Err(e) => {
            println!("[ble][fail] adv #{}: advertise() error: {:?}", round, e);
            return Err(e);
        }
    };

    println!(
        "[ble][ok] adv #{}: ADVERTISING — '{}' should appear on Windows ({}–{} ms)",
        round, DEVICE_NAME, ADV_INTERVAL_MIN_MS, ADV_INTERVAL_MAX_MS
    );
    println!(
        "[ble][stage] adv #{}: waiting for connection (max {}s, then refresh)...",
        round, ADV_REFRESH_SECS
    );

    // Dropping `accept` on timer cancels the Advertiser and stops this round cleanly.
    let conn = match select(
        advertiser.accept(),
        Timer::after_secs(ADV_REFRESH_SECS),
    )
    .await
    {
        Either::First(Ok(c)) => c,
        Either::First(Err(e)) => {
            println!("[ble][fail] adv #{}: accept() error: {:?}", round, e);
            return Err(BleHostError::BleHost(e));
        }
        Either::Second(_) => {
            return Ok(AdvOutcome::Refresh);
        }
    };
    println!("[ble][ok] adv #{}: accept() done", round);

    let conn = match conn.with_attribute_server(server) {
        Ok(c) => c,
        Err(e) => {
            println!("[ble][fail] adv #{}: GATT attach error: {:?}", round, e);
            return Err(BleHostError::BleHost(e));
        }
    };
    println!("[ble][ok] adv #{}: GATT server connected", round);
    Ok(AdvOutcome::Connected(conn))
}

async fn gatt_events_task<P: PacketPool>(
    server: &Server<'_>,
    conn: &GattConnection<'_, '_, P>,
) -> Result<(), Error> {
    ble_trace::stage("gatt_events_task started");
    let rx_handle = server.nus.rx.handle;
    // Line assembly so WSSID/WPASS/WAPPLY can be applied *here* without competing
    // with UDP music flooding BLE_RX. Binary music frames (0x02 0x4D …) pass through.
    let mut line = [0u8; 128];
    let mut line_len: usize = 0;
    let mut binary_left: u8 = 0;
    let reason = loop {
        match conn.next().await {
            GattConnectionEvent::Disconnected { reason } => break reason,
            GattConnectionEvent::Gatt { event } => {
                match &event {
                    GattEvent::Write(write) if write.handle() == rx_handle => {
                        let n = write.data().len();
                        if n > 0 {
                            println!("[ble][stage] NUS RX: {} bytes", n);
                        }
                        for &b in write.data() {
                            if binary_left > 0 {
                                let _ = BLE_RX.try_send(b);
                                binary_left -= 1;
                                continue;
                            }
                            // Start of binary music frame — pass 10 bytes raw to device_loop.
                            if line_len == 0 && b == 0x02 {
                                let _ = BLE_RX.try_send(b);
                                binary_left = 9;
                                continue;
                            }
                            if b == b'\r' {
                                continue;
                            }
                            if b == b'\n' {
                                if line_len > 0 {
                                    let trimmed = trim_ble_line(&line[..line_len]);
                                    if crate::wifi_creds::try_parse_line(trimmed) {
                                        // Applied immediately (flash + APPLY flag). Do not
                                        // enqueue — avoids drop when BLE_RX is full of music.
                                        println!(
                                            "[ble] wifi cmd applied ({} bytes) — bypass BLE_RX",
                                            trimmed.len()
                                        );
                                    } else {
                                        for &x in &line[..line_len] {
                                            let _ = BLE_RX.try_send(x);
                                        }
                                        let _ = BLE_RX.try_send(b'\n');
                                    }
                                    line_len = 0;
                                }
                                continue;
                            }
                            if line_len < line.len() {
                                line[line_len] = b;
                                line_len += 1;
                            } else {
                                // Overflow — drop partial line.
                                line_len = 0;
                            }
                        }
                    }
                    _ => {}
                }
                match event.accept() {
                    Ok(reply) => {
                        let _ = reply.send().await;
                    }
                    Err(e) => println!("[ble][warn] gatt reply error: {:?}", e),
                }
            }
            _ => {}
        }
    };
    println!("[ble][warn] gatt connection closed: {:?}", reason);
    Ok(())
}

fn trim_ble_line(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && (s[a] == b' ' || s[a] == b'\t') {
        a += 1;
    }
    while b > a && (s[b - 1] == b' ' || s[b - 1] == b'\t') {
        b -= 1;
    }
    &s[a..b]
}

async fn tx_notify_task<P: PacketPool>(
    server: &Server<'_>,
    conn: &GattConnection<'_, '_, P>,
) {
    ble_trace::stage("tx_notify_task started");
    let tx = server.nus.tx;
    loop {
        let payload = BLE_TX.receive().await;
        println!("[ble][stage] NUS TX: sending {} bytes", payload.len());
        for chunk in payload.as_slice().chunks(NUS_PAYLOAD) {
            let mut frame = [0u8; NUS_PAYLOAD];
            frame[..chunk.len()].copy_from_slice(chunk);
            if tx.notify(conn, &frame).await.is_err() {
                ble_trace::fail("NUS TX notify failed");
                return;
            }
        }
    }
}
