//! Persistent settings in the last flash sector (survives power-cycle without Tauri).
//!
//! Stores: idle theme, Bi/Bf/Bm brightness, CS2 gunshot RGB + random flags.

use core::sync::atomic::{AtomicU8, Ordering};

use crate::games::cs2::gunshot_config;
use crate::idle_effect::IDLE_THEME_COUNT;
use crate::led_brightness::{
    self, DEFAULT_FX_BRIGHTNESS, DEFAULT_IDLE_BRIGHTNESS, DEFAULT_MUSIC_BRIGHTNESS,
};
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_println::println;
use esp_storage::FlashStorage;

const MAGIC: [u8; 4] = *b"ULS1";
const BLOB_LEN: usize = 16;
const SECTOR: u32 = 4096;

/// Last theme applied (also mirrored for save without IdleAnimator).
static SAVED_THEME: AtomicU8 = AtomicU8::new(0);

#[repr(C)]
#[derive(Clone, Copy)]
struct Blob {
    magic: [u8; 4],
    version: u8,
    theme: u8,
    idle_br: u8,
    fx_br: u8,
    music_br: u8,
    gun_r: u8,
    gun_g: u8,
    gun_b: u8,
    gun_random: u8,
    gun_vivid: u8,
    reserved: [u8; 2],
    checksum: u8,
}

impl Blob {
    fn pack_from_runtime() -> Self {
        let (r, g, b) = gunshot_config::color();
        let mut bblob = Self {
            magic: MAGIC,
            version: 1,
            theme: SAVED_THEME.load(Ordering::Relaxed).min(IDLE_THEME_COUNT - 1),
            idle_br: led_brightness::idle_level(),
            fx_br: led_brightness::fx_level(),
            music_br: led_brightness::music_level(),
            gun_r: r,
            gun_g: g,
            gun_b: b,
            gun_random: if gunshot_config::random() { 1 } else { 0 },
            gun_vivid: if gunshot_config::random_vivid() { 1 } else { 0 },
            reserved: [0; 2],
            checksum: 0,
        };
        bblob.checksum = bblob.compute_checksum();
        bblob
    }

    fn compute_checksum(&self) -> u8 {
        let bytes = self.as_bytes();
        let mut x = 0u8;
        for &b in &bytes[..BLOB_LEN - 1] {
            x ^= b;
            x = x.wrapping_add(0x3C);
        }
        x
    }

    fn as_bytes(&self) -> [u8; BLOB_LEN] {
        [
            self.magic[0],
            self.magic[1],
            self.magic[2],
            self.magic[3],
            self.version,
            self.theme,
            self.idle_br,
            self.fx_br,
            self.music_br,
            self.gun_r,
            self.gun_g,
            self.gun_b,
            self.gun_random,
            self.gun_vivid,
            self.reserved[0],
            self.checksum,
        ]
    }

    fn from_bytes(buf: &[u8; BLOB_LEN]) -> Option<Self> {
        if buf[0..4] != MAGIC {
            return None;
        }
        let b = Self {
            magic: MAGIC,
            version: buf[4],
            theme: buf[5],
            idle_br: buf[6],
            fx_br: buf[7],
            music_br: buf[8],
            gun_r: buf[9],
            gun_g: buf[10],
            gun_b: buf[11],
            gun_random: buf[12],
            gun_vivid: buf[13],
            reserved: [buf[14], 0],
            checksum: buf[15],
        };
        if b.version != 1 {
            return None;
        }
        if b.checksum != b.compute_checksum() {
            return None;
        }
        Some(b)
    }
}

fn settings_addr(flash: &FlashStorage) -> Option<u32> {
    let cap = flash.capacity();
    if cap < SECTOR as usize * 2 {
        return None;
    }
    Some((cap as u32).saturating_sub(SECTOR))
}

/// Load flash blob into runtime atomics. Call once at boot before idle render.
pub fn load_at_boot() {
    let mut flash = FlashStorage::new();
    let Some(addr) = settings_addr(&flash) else {
        println!("[settings] flash too small — using defaults");
        return;
    };
    let mut buf = [0u8; BLOB_LEN];
    if flash.read(addr, &mut buf).is_err() {
        println!("[settings] read failed — defaults");
        return;
    }
    let Some(blob) = Blob::from_bytes(&buf) else {
        println!("[settings] no valid blob — defaults");
        return;
    };

    let theme = blob.theme.min(IDLE_THEME_COUNT - 1);
    SAVED_THEME.store(theme, Ordering::Relaxed);
    if blob.idle_br == 0 {
        // Flash can store intentional mute; log clearly — LEDs stay black until host sends Bi>0.
        println!("[settings] WARNING: flash Bi=0 → idle LEDs will be BLACK until Bi is raised");
    }
    led_brightness::set_idle_level(blob.idle_br);
    led_brightness::set_fx_level(blob.fx_br);
    led_brightness::set_music_level(blob.music_br);
    gunshot_config::set_color(blob.gun_r, blob.gun_g, blob.gun_b);
    gunshot_config::set_random(blob.gun_random != 0);
    gunshot_config::set_random_vivid(blob.gun_vivid != 0);

    println!(
        "[settings] loaded theme={} Bi={} Bf={} Bm={} gun=({},{},{}) rand={} vivid={}",
        theme,
        blob.idle_br,
        blob.fx_br,
        blob.music_br,
        blob.gun_r,
        blob.gun_g,
        blob.gun_b,
        blob.gun_random,
        blob.gun_vivid
    );
}

pub fn note_theme(id: u8) {
    SAVED_THEME.store(id.min(IDLE_THEME_COUNT - 1), Ordering::Relaxed);
}

pub fn saved_theme() -> u8 {
    SAVED_THEME.load(Ordering::Relaxed).min(IDLE_THEME_COUNT - 1)
}

/// Persist current runtime settings to flash (best-effort).
/// Skips erase/write when the blob is identical — important because the host
/// may re-push theme/brightness on every WiFi rediscovery (20s cadence).
pub fn save() {
    let blob = Blob::pack_from_runtime();
    let bytes = blob.as_bytes();

    let mut flash = FlashStorage::new();
    let Some(addr) = settings_addr(&flash) else {
        return;
    };

    // Skip wear if nothing changed (read is cheap; erase is not).
    let mut existing = [0u8; BLOB_LEN];
    if flash.read(addr, &mut existing).is_ok() && existing == bytes {
        return;
    }

    // Sector erase then program (NOR flash rules).
    if flash.erase(addr, addr + SECTOR).is_err() {
        println!("[settings] erase failed");
        return;
    }
    if flash.write(addr, &bytes).is_err() {
        println!("[settings] write failed");
        return;
    }
    println!(
        "[settings] saved theme={} Bi={} Bf={} Bm={}",
        blob.theme, blob.idle_br, blob.fx_br, blob.music_br
    );
}

/// Defaults when flash empty (matches desktop defaults).
#[allow(dead_code)]
pub fn ensure_defaults_noted() {
    let _ = (
        DEFAULT_IDLE_BRIGHTNESS,
        DEFAULT_FX_BRIGHTNESS,
        DEFAULT_MUSIC_BRIGHTNESS,
    );
}
