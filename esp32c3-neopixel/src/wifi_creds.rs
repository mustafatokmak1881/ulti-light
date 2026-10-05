//! Runtime WiFi credentials — set over BLE/USB (`WSSID` / `WPASS` / `WAPPLY`).
//!
//! Defaults match a typical venue; host can push new values without reflashing.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering};

use critical_section::Mutex;
use heapless::String;
use esp_println::println;

const SSID_CAP: usize = 32;
const PASS_CAP: usize = 64;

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

fn ensure_defaults() {
    if SEEDED.load(Ordering::SeqCst) {
        return;
    }
    SEEDED.store(true, Ordering::SeqCst);
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        if g.ssid.is_empty() {
            let _ = g.ssid.push_str("GS5");
            let _ = g.pass.push_str("Evci1881?");
        }
    });
}

pub fn set_ssid(raw: &[u8]) {
    ensure_defaults();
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
    ensure_defaults();
    let s = core::str::from_utf8(raw).unwrap_or("");
    if s.len() > PASS_CAP - 1 {
        println!("[wifi-cred] password too long");
        return;
    }
    critical_section::with(|cs| {
        let mut g = CREDS.borrow(cs).borrow_mut();
        g.pass.clear();
        let _ = g.pass.push_str(s);
    });
    println!("[wifi-cred] password set ({} bytes)", s.len());
    crate::wifi_status::signal_cred_rx();
}

pub fn request_apply() {
    ensure_defaults();
    APPLY_REQ.store(true, Ordering::SeqCst);
    println!("[wifi-cred] apply requested");
    crate::wifi_status::signal_cred_rx();
    // Connecting LED is driven by wifi_udp when the STA actually joins.
}

/// Returns true once when the host asked to reconnect with the latest credentials.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn take_apply() -> bool {
    if APPLY_REQ.load(Ordering::SeqCst) {
        APPLY_REQ.store(false, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Copy current SSID/password into the provided buffers (UTF-8, truncated).
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn copy_creds(ssid_out: &mut String<SSID_CAP>, pass_out: &mut String<PASS_CAP>) {
    ensure_defaults();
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
        // WSSID:
        if &head == b"WSSID" && trimmed.len() > 6 && trimmed[5] == b':' {
            set_ssid(&trimmed[6..]);
            return true;
        }
        // WPASS:
        if &head == b"WPASS" && trimmed.len() > 6 && trimmed[5] == b':' {
            set_pass(&trimmed[6..]);
            return true;
        }
    }
    // WAPPLY
    if trimmed.len() == 6 {
        let ok = (0..6).all(|i| {
            crate::host_protocol::ascii_upper_byte(trimmed[i]) == b"WAPPLY"[i]
        });
        if ok {
            request_apply();
            return true;
        }
    }
    false
}
