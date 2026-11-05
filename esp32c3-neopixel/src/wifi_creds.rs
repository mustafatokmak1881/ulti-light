//! WiFi credentials — RAM + flash (survives power-cycle).
//!
//! Load order at boot:
//!   1. Flash sector (last applied WSSID/WPASS — success or fail)
//!   2. Compile-time venue default only if flash empty
//!
//! BLE/USB `WSSID` / `WPASS` / `WAPPLY` update RAM; **WAPPLY always writes flash**
//! so the next boot retries the last entered network until new credentials arrive.

#![allow(dead_code)]
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use critical_section::Mutex;
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_println::println;
use esp_storage::FlashStorage;
use heapless::String;

const SSID_CAP: usize = 32;
const PASS_CAP: usize = 64;

/// Magic for WiFi blob (settings uses "ULS1" on the *last* sector).
const MAGIC: [u8; 4] = *b"ULW1";
const SECTOR: u32 = 4096;
/// Fixed layout: magic(4) + ssid_len(1) + pass_len(1) + ssid(32) + pass(64) + checksum(1) = 103
const BLOB_LEN: usize = 103;

struct Creds {
    ssid: String<SSID_CAP>,
    pass: String<PASS_CAP>,
}

static CREDS: Mutex<RefCell<Creds>> = Mutex::new(RefCell::new(Creds {
    ssid: String::new(),
    pass: String::new(),
}));
static SEEDED: AtomicBool = AtomicBool::new(false);
static APPLY_REQ: AtomicBool = AtomicBool::new(false);
/// Bumped on every WAPPLY so the controller can detect a new join request
/// even if a previous clear raced.
static CRED_GEN: AtomicU32 = AtomicU32::new(0);

/// Second-to-last flash sector (last sector is used by `settings`).
fn wifi_flash_addr(flash: &FlashStorage) -> Option<u32> {
    let cap = flash.capacity();
    if cap < SECTOR as usize * 3 {
        return None;
    }
    Some((cap as u32).saturating_sub(SECTOR * 2))
}

fn checksum(bytes: &[u8]) -> u8 {
    let mut x = 0u8;
    for &b in bytes {
        x ^= b;
        x = x.wrapping_add(0x5A);
    }
    x
}

fn pack_blob(ssid: &str, pass: &str) -> [u8; BLOB_LEN] {
    let mut buf = [0u8; BLOB_LEN];
    buf[0..4].copy_from_slice(&MAGIC);
    let sl = ssid.len().min(SSID_CAP);
    let pl = pass.len().min(PASS_CAP);
    buf[4] = sl as u8;
    buf[5] = pl as u8;
    buf[6..6 + sl].copy_from_slice(ssid.as_bytes());
    buf[38..38 + pl].copy_from_slice(pass.as_bytes());
    buf[BLOB_LEN - 1] = checksum(&buf[..BLOB_LEN - 1]);
    buf
}

fn unpack_blob(buf: &[u8; BLOB_LEN]) -> Option<(String<SSID_CAP>, String<PASS_CAP>)> {
    if buf[0..4] != MAGIC {
        return None;
    }
    if checksum(&buf[..BLOB_LEN - 1]) != buf[BLOB_LEN - 1] {
        return None;
    }
    let sl = buf[4] as usize;
    let pl = buf[5] as usize;
    if sl > SSID_CAP || pl > PASS_CAP {
        return None;
    }
    let ssid_bytes = &buf[6..6 + sl];
    let pass_bytes = &buf[38..38 + pl];
    let ssid_str = core::str::from_utf8(ssid_bytes).ok()?;
    let pass_str = core::str::from_utf8(pass_bytes).ok()?;
    if ssid_str.is_empty() {
        return None;
    }
    let mut ssid = String::new();
    let mut pass = String::new();
    let _ = ssid.push_str(ssid_str);
    let _ = pass.push_str(pass_str);
    Some((ssid, pass))
}

/// Write current RAM credentials to flash (best-effort).
pub fn save_to_flash() {
    let (ssid, pass) = critical_section::with(|cs| {
        let g = CREDS.borrow(cs).borrow();
        (g.ssid.clone(), g.pass.clone())
    });
    if ssid.is_empty() {
        println!("[wifi-cred] skip flash save — empty SSID");
        return;
    }
    let blob = pack_blob(ssid.as_str(), pass.as_str());
    let mut flash = FlashStorage::new();
    let Some(addr) = wifi_flash_addr(&flash) else {
        println!("[wifi-cred] flash too small for WiFi blob");
        return;
    };
    if flash.erase(addr, addr + SECTOR).is_err() {
        println!("[wifi-cred] flash erase failed");
        return;
    }
    if flash.write(addr, &blob).is_err() {
        println!("[wifi-cred] flash write failed");
        return;
    }
    println!(
        "[wifi-cred] saved to flash SSID=\"{}\" (pass {} bytes)",
        ssid.as_str(),
        pass.len()
    );
}

/// Load flash → RAM. Returns true if a valid blob was found.
fn load_from_flash() -> bool {
    let mut flash = FlashStorage::new();
    let Some(addr) = wifi_flash_addr(&flash) else {
        return false;
    };
    let mut buf = [0u8; BLOB_LEN];
    if flash.read(addr, &mut buf).is_err() {
        return false;
    }
    let Some((ssid, pass)) = unpack_blob(&buf) else {
        return false;
    };
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        g.ssid = ssid.clone();
        g.pass = pass;
    });
    println!("[wifi-cred] loaded from flash SSID=\"{}\"", ssid.as_str());
    true
}

fn ensure_seeded() {
    if SEEDED.load(Ordering::SeqCst) {
        return;
    }
    SEEDED.store(true, Ordering::SeqCst);

    if load_from_flash() {
        return;
    }

    // Factory / first boot: venue default (can be overwritten by BT).
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        if g.ssid.is_empty() {
            let _ = g.ssid.push_str("SUPERONLINE_WiFi_5G_1597");
            let _ = g.pass.push_str("sF2jJjqVN75a");
        }
    });
    println!("[wifi-cred] using factory default SSID=SUPERONLINE_WiFi_5G_1597");
}

/// Call once from `main` after settings load (optional — also lazy on first use).
pub fn load_at_boot() {
    ensure_seeded();
}

pub fn set_ssid(raw: &[u8]) {
    ensure_seeded();
    let s = core::str::from_utf8(raw).unwrap_or("").trim();
    if s.is_empty() || s.len() > SSID_CAP {
        println!("[wifi-cred] bad SSID len {}", s.len());
        return;
    }
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        g.ssid.clear();
        let _ = g.ssid.push_str(s);
    });
    println!("[wifi-cred] SSID set ({} bytes)", s.len());
    crate::wifi_status::signal_cred_rx();
}

pub fn set_pass(raw: &[u8]) {
    ensure_seeded();
    let s = core::str::from_utf8(raw).unwrap_or("");
    if s.len() > PASS_CAP {
        println!("[wifi-cred] password too long");
        return;
    }
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        g.pass.clear();
        let _ = g.pass.push_str(s);
    });
    if !s.is_empty() && s.len() < 8 {
        println!(
            "[wifi-cred] password set ({} bytes) — WARNING: WPA needs 8-63 (join will fail)",
            s.len()
        );
    } else {
        println!("[wifi-cred] password set ({} bytes)", s.len());
    }
    crate::wifi_status::signal_cred_rx();
}

pub fn request_apply() {
    ensure_seeded();
    // Always persist last entered creds (join OK or fail) so reboot retries them.
    save_to_flash();
    APPLY_REQ.store(true, Ordering::SeqCst);
    // ESP32-C3 (RV32IMC): core AtomicU32 has load/store but not RMW (fetch_add).
    let gen = CRED_GEN.load(Ordering::SeqCst).wrapping_add(1);
    CRED_GEN.store(gen, Ordering::SeqCst);
    println!("[wifi-cred] apply requested (flash saved, gen={})", gen);
    // Release music/game black ring immediately so WAPPLY never freezes on clear_leds.
    crate::idle_effect::set_suppress_idle(false);
    crate::wifi_status::signal_cred_rx();
}

/// Sticky: true until `clear_apply` after the controller has loaded the new config.
pub fn apply_pending() -> bool {
    APPLY_REQ.load(Ordering::SeqCst)
}

pub fn clear_apply() {
    APPLY_REQ.store(false, Ordering::SeqCst);
}

pub fn cred_generation() -> u32 {
    CRED_GEN.load(Ordering::SeqCst)
}

pub fn copy_creds(ssid_out: &mut String<SSID_CAP>, pass_out: &mut String<PASS_CAP>) {
    ensure_seeded();
    critical_section::with(|cs| {
        let g = CREDS.borrow(cs).borrow();
        ssid_out.clear();
        pass_out.clear();
        let _ = ssid_out.push_str(g.ssid.as_str());
        let _ = pass_out.push_str(g.pass.as_str());
    });
}

/// Parse host lines: `WSSID:…`, `WPASS:…`, `WAPPLY`.
pub fn try_parse_line(trimmed: &[u8]) -> bool {
    if trimmed.len() >= 6 {
        let head = [
            crate::host_protocol::ascii_upper_byte(trimmed[0]),
            crate::host_protocol::ascii_upper_byte(trimmed[1]),
            crate::host_protocol::ascii_upper_byte(trimmed[2]),
            crate::host_protocol::ascii_upper_byte(trimmed[3]),
            crate::host_protocol::ascii_upper_byte(trimmed[4]),
        ];
        if &head == b"WSSID" && trimmed.len() > 6 && trimmed[5] == b':' {
            set_ssid(&trimmed[6..]);
            return true;
        }
        if &head == b"WPASS" && trimmed.len() > 6 && trimmed[5] == b':' {
            set_pass(&trimmed[6..]);
            return true;
        }
    }
    // WAPPLY — exact or leading token (hosts sometimes append spaces that trim missed)
    if trimmed.len() >= 6 {
        let ok = (0..6).all(|i| {
            crate::host_protocol::ascii_upper_byte(trimmed[i]) == b"WAPPLY"[i]
        });
        // Must not be WSSID/WPASS (already handled). Reject if 7th char is ':' (unknown cmd).
        if ok && (trimmed.len() == 6 || trimmed[6] != b':') {
            request_apply();
            return true;
        }
    }
    false
}
