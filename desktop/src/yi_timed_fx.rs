//! Master Yi **W meditate** kanalı ve **R Highlander** buff süresi: `allgamedata` ile poll —
//! W için ilk ~4sn boyunca cooldown tabanlı erken çıkış kapatılır (`ULTI_LIGHT_YI_MEDITATE_HOLD_MS`);
//! sonra CD ≥ eşik ile bitiş tahmin edilir (`ULTI_LIGHT_YI_MEDITATE_CD_END`). R süresi: JSON + fallback 7s;
//! gösteriş sonu (`ULTI_LIGHT_YI_HIGHLANDER_THEATER_TRIM_MS`) ile encore süresi telafi edilir.
//! İkinci W olayı / R basışı: W ve R ayrı nesil sayaçları; W için `ULTI_LIGHT_YI_MEDITATE_DEBOUNCE_MS` ile çift spawn yok sayılır.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use reqwest::Client;
use serde_json::Value;
use tokio::time::{sleep, Duration};

use crate::serial_link::AutoSerialPort;
use crate::ult_theater::run_dramatic_show;

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

static YI_MEDITATE_GENERATION: AtomicU64 = AtomicU64::new(0);
static YI_HIGHLANDER_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Aynı W basışı için Live Client birden çok `AbilityCast` üretebiliyor; ikinci spawn önceki
/// meditasyon görevini nesil sayacıyla öldürüp ~1 sn’lik “pat” hissi veriyor.
static LAST_MEDITATE_SPAWN: Mutex<Option<Instant>> = Mutex::new(None);

fn http_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

fn poll_interval_ms() -> u64 {
    std::env::var("ULTI_LIGHT_YI_POLL_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (50..=400).contains(&n))
        .unwrap_or(95)
}

fn meditate_max_ms() -> u64 {
    std::env::var("ULTI_LIGHT_YI_MEDITATE_MAX_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (1_500..=12_000).contains(&n))
        .unwrap_or(6_200)
}

fn meditate_cd_end_threshold() -> f64 {
    std::env::var("ULTI_LIGHT_YI_MEDITATE_CD_END")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&x| (0.05..=2.0).contains(&x))
        .unwrap_or(0.17)
}

/// Meditasyon kanalı ~4 sn; önce ilk saniyelerde API çoğu patch’te W için sahte “yüksek cooldown” veriyor
/// — bu yüzden bu süre dolmadan `cd`-ile erken çıkılmaz (tam kanal yaklaşıyor).
fn meditate_hold_ms_before_cd_exit() -> u64 {
    std::env::var("ULTI_LIGHT_YI_MEDITATE_HOLD_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_600..=5_800).contains(&n))
        .unwrap_or(3_920)
}

/// Aynı meditasyon boyunca ikinci `spawn_yi_meditate_timed` çağrısını yok say (varsayılan ≈ tam kanal).
fn meditate_spawn_debounce_ms() -> u64 {
    std::env::var("ULTI_LIGHT_YI_MEDITATE_DEBOUNCE_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_700..=5_999).contains(&n))
        .unwrap_or_else(|| meditate_hold_ms_before_cd_exit().saturating_add(40))
}

fn highlander_fallback_ms(r_level: u64) -> u64 {
    std::env::var("ULTI_LIGHT_YI_HIGHLANDER_FALLBACK_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (2_000..=25_000).contains(&n))
        .unwrap_or_else(|| {
            let _ = r_level;
            // Highlander baz süresi tüm sıralarda 7 sn (+ kil ile uzar; yakalama güç ise yedek).
            7_000
        })
}

/// `run_dramatic_show` süresi içinde başlıyor ama süre dolunca encore + SOLID şov süresi **ekstra** sürdüğü
/// için Highlander süresinden düşülür (~gerçek buff ile hizalı).
fn highlander_theater_trim_ms() -> u64 {
    std::env::var("ULTI_LIGHT_YI_HIGHLANDER_THEATER_TRIM_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (400..=2_600).contains(&n))
        .unwrap_or(850)
}

/// Büyük yanlış okumaları (tam R CD vb.) reddet — kil uzatması için üst band ~21sn.
fn highlander_parsed_ms_sane(ms: u64) -> Option<u64> {
    const MAX_BUFF_MS: u64 = 21_600;
    const MIN_BUFF_MS: u64 = 1_300;
    if ms > MAX_BUFF_MS || ms < MIN_BUFF_MS {
        return None;
    }
    Some(ms)
}

async fn fetch_game(client: &Client) -> Option<Value> {
    let r = client.get(ALL_GAME_DATA).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    r.json::<Value>().await.ok()
}

fn json_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|i| i as f64))
        .or_else(|| v.as_u64().map(|u| u as f64))
}

fn ability_ref<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json
        .get("activePlayer")?
        .get("abilities")?
        .as_object()?;
    m.get(slot).or_else(|| m.get(&slot.to_ascii_lowercase()))
}

fn ability_cooldown(ab: &Value) -> f64 {
    let mut best = 0.0f64;
    let explicit = [
        "cooldownRawValue",
        "cooldown",
        "cooldownRemaining",
        "remainingCooldown",
        "timeRemaining",
    ];
    for k in explicit {
        if let Some(n) = ab.get(k).and_then(json_as_f64) {
            if n.is_finite() && n > best {
                best = n;
            }
        }
    }
    if let Some(obj) = ab.as_object() {
        for (k, v) in obj {
            let kl = k.to_ascii_lowercase();
            if kl.contains("cooldown") || kl == "timeremaining" {
                if let Some(n) = json_as_f64(v) {
                    if n.is_finite() && n < 900.0 && n > best {
                        best = n;
                    }
                }
            }
            if let Some(inner) = v.as_object() {
                for (k2, v2) in inner {
                    let k2l = k2.to_ascii_lowercase();
                    if k2l.contains("cool")
                        || k2l.contains("remain")
                        || k2l.contains("timer")
                    {
                        if let Some(n) = json_as_f64(v2) {
                            if n.is_finite() && n < 900.0 && n > best {
                                best = n;
                            }
                        }
                    }
                }
            }
        }
    }
    if best.is_finite() {
        best.max(0.0).min(900.0)
    } else {
        0.0
    }
}

fn w_cooldown_seconds(json: &Value) -> f64 {
    ability_ref(json, "W").map(ability_cooldown).unwrap_or(0.0)
}

fn r_level(json: &Value) -> u64 {
    ability_ref(json, "R")
        .and_then(|a| {
            a.get("abilityLevel")
                .and_then(|v| v.as_u64().or_else(|| json_as_f64(v).map(|x| x.round().clamp(0.0, 6.0) as u64)))
        })
        .unwrap_or(1)
}

fn sibling_time_hints(map: &serde_json::Map<String, Value>) -> Option<f64> {
    for k in [
        "timeRemaining",
        "remaining",
        "duration",
        "timer",
        "countdown",
        "remainingTime",
    ] {
        if let Some(v) = map.get(k).and_then(json_as_f64) {
            if v.is_finite() && v > 0.08 && v < 900.0 {
                return Some(v);
            }
        }
    }
    None
}

/// JSON içinde "Highlander" metni + aynı objede zaman alanı ara (saniye veya ms).
fn deep_highlander_remaining(v: &Value, depth: u8) -> Option<f64> {
    if depth > 18 {
        return None;
    }
    match v {
        Value::Object(map) => {
            let mut named = false;
            for (_, val) in map.iter() {
                if let Some(s) = val.as_str() {
                    if s.to_ascii_lowercase().contains("highlander") {
                        named = true;
                        break;
                    }
                }
            }
            if named {
                if let Some(t) = sibling_time_hints(map) {
                    return Some(t);
                }
            }
            for (_, val) in map.iter() {
                if let Some(t) = deep_highlander_remaining(val, depth + 1) {
                    return Some(t);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(|x| deep_highlander_remaining(x, depth + 1)),
        _ => None,
    }
}

fn highlander_remaining_ms_from_json(json: &Value) -> Option<u64> {
    let t = json
        .get("activePlayer")
        .and_then(|ap| deep_highlander_remaining(ap, 0))
        .or_else(|| {
            json.get("allPlayers")?.as_array()?.iter().find_map(|row| {
                // Tüm oyuncuda aramak yerine yine de küçük tarama — çoğu patch’te activePlayer’da çıkar.
                deep_highlander_remaining(row, 0)
            })
        })?;

    let ms = if (400.0..=45_000.0).contains(&t) {
        t.round() as u64
    } else if t <= 90.0 {
        (t * 1000.0).round() as u64
    } else {
        t.round() as u64
    };
    highlander_parsed_ms_sane(ms)
}

pub fn spawn_yi_meditate_timed(serial: AutoSerialPort) {
    {
        let mut g = LAST_MEDITATE_SPAWN
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let gap = Duration::from_millis(meditate_spawn_debounce_ms());
        if let Some(prev) = *g {
            if now.duration_since(prev) < gap {
                return;
            }
        }
        *g = Some(now);
    }

    let generation = YI_MEDITATE_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::spawn(async move { run_yi_meditate_poll(serial, generation).await });
}

pub fn spawn_yi_highlander_timed(serial: AutoSerialPort) {
    let generation = YI_HIGHLANDER_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::spawn(async move { run_yi_highlander_timed(serial, generation).await });
}

fn yi_meditate_current(generation: u64) -> bool {
    YI_MEDITATE_GENERATION.load(Ordering::SeqCst) == generation
}

fn yi_highlander_current(generation: u64) -> bool {
    YI_HIGHLANDER_GENERATION.load(Ordering::SeqCst) == generation
}

async fn run_yi_meditate_poll(serial: AutoSerialPort, generation: u64) {
    let Ok(client) = http_client() else {
        return;
    };

    let start = Instant::now();
    let max_wait = Duration::from_millis(meditate_max_ms());
    let hold_before_cd = Duration::from_millis(meditate_hold_ms_before_cd_exit());
    let step = Duration::from_millis(poll_interval_ms());
    let cd_end = meditate_cd_end_threshold();
    // İlk birkaç örneklemde yanlış “CD var” titreşimi yok sayıyoruz.
    let grace_ticks: u32 = 5;

    let mut ticks: u32 = 0;
    while start.elapsed() < max_wait {
        if !yi_meditate_current(generation) {
            let _ = serial.send_line("NPX:CLEAR");
            return;
        }

        match ticks % 5 {
            0 => {
                let _ = serial.send_line("NPX:CHASE:40,170,240,218,42,8");
            }
            1 => {
                let _ = serial.send_line("NPX:SOLID:20,110,185,205,240");
            }
            2 => {
                let _ = serial.send_line("NPX:FLASH:140,230,255,200,52,72,2");
            }
            3 => {
                let _ = serial.send_line("NPX:CHASE:55,155,235,212,52,9");
            }
            _ => {
                let _ = serial.send_line("NPX:SOLID:25,105,165,178,260");
            }
        }

        sleep(step).await;

        let Some(doc) = fetch_game(&client).await else {
            ticks = ticks.wrapping_add(1);
            continue;
        };

        let cd = w_cooldown_seconds(&doc);
        let past_hold = start.elapsed() >= hold_before_cd;
        if ticks >= grace_ticks && past_hold && cd >= cd_end {
            break;
        }

        ticks = ticks.wrapping_add(1);
    }

    if yi_meditate_current(generation) {
        let _ = serial.send_line("NPX:SOLID:15,95,155,155,340");
        let _ = serial.send_line("NPX:CLEAR");
    }
}

async fn run_yi_highlander_timed(serial: AutoSerialPort, generation: u64) {
    let Ok(client) = http_client() else {
        return;
    };

    // İlk iki poll ile buff/timer veya fallback süre seç (Highlander hemen başlar).
    let mut chosen_ms: Option<u64> = None;
    for _ in 0..4 {
        if let Some(doc) = fetch_game(&client).await {
            chosen_ms = highlander_remaining_ms_from_json(&doc)
                .or_else(|| Some(highlander_fallback_ms(r_level(&doc))));
            if chosen_ms.is_some() {
                break;
            }
        }
        sleep(Duration::from_millis(70)).await;
    }

    let duration_ms = chosen_ms
        .unwrap_or_else(|| highlander_fallback_ms(1))
        .saturating_sub(highlander_theater_trim_ms())
        .max(450);

    run_dramatic_show(serial, duration_ms, || yi_highlander_current(generation)).await;
}
