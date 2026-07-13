//! WiFi credentials + connection phase (USB provisioning → STA task).

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use critical_section::Mutex;
use heapless::String;

pub const SSID_MAX: usize = 32;
pub const PASS_MAX: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WifiPhase {
    Idle = 0,
    Connecting = 1,
    Connected = 2,
    Failed = 3,
}

impl WifiPhase {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Connecting,
            2 => Self::Connected,
            3 => Self::Failed,
            _ => Self::Idle,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Failed => "failed",
        }
    }
}

static PHASE: AtomicU8 = AtomicU8::new(WifiPhase::Idle as u8);
static CONNECT_REQ: AtomicBool = AtomicBool::new(false);
static SSID: Mutex<RefCell<String<SSID_MAX>>> = Mutex::new(RefCell::new(String::new()));
static PASS: Mutex<RefCell<String<PASS_MAX>>> = Mutex::new(RefCell::new(String::new()));

/// Pending idle theme from HTTP (0xFF = none).
pub static PENDING_THEME: AtomicU8 = AtomicU8::new(0xFF);

pub fn set_phase(p: WifiPhase) {
    PHASE.store(p as u8, Ordering::Relaxed);
}

pub fn phase() -> WifiPhase {
    WifiPhase::from_u8(PHASE.load(Ordering::Relaxed))
}

pub fn set_ssid(s: &[u8]) -> bool {
    let Ok(t) = core::str::from_utf8(s) else {
        return false;
    };
    critical_section::with(|cs| {
        let mut g = SSID.borrow(cs).borrow_mut();
        g.clear();
        g.push_str(t).is_ok()
    })
}

pub fn set_password(s: &[u8]) -> bool {
    let Ok(t) = core::str::from_utf8(s) else {
        return false;
    };
    critical_section::with(|cs| {
        let mut g = PASS.borrow(cs).borrow_mut();
        g.clear();
        g.push_str(t).is_ok()
    })
}

pub fn request_connect() {
    CONNECT_REQ.store(true, Ordering::Relaxed);
    set_phase(WifiPhase::Connecting);
}

pub fn take_connect_request() -> bool {
    critical_section::with(|_| {
        let v = CONNECT_REQ.load(Ordering::Relaxed);
        CONNECT_REQ.store(false, Ordering::Relaxed);
        v
    })
}

pub fn copy_credentials() -> Option<(String<SSID_MAX>, String<PASS_MAX>)> {
    critical_section::with(|cs| {
        let ssid = SSID.borrow(cs).borrow();
        let pass = PASS.borrow(cs).borrow();
        if ssid.is_empty() {
            None
        } else {
            Some((ssid.clone(), pass.clone()))
        }
    })
}

pub fn take_pending_theme() -> Option<u8> {
    let v = critical_section::with(|_| {
        let v = PENDING_THEME.load(Ordering::Relaxed);
        PENDING_THEME.store(0xFF, Ordering::Relaxed);
        v
    });
    if v == 0xFF {
        None
    } else {
        Some(v)
    }
}

pub fn queue_theme(id: u8) {
    PENDING_THEME.store(id, Ordering::Relaxed);
}
