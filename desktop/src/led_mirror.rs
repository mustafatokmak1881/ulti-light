//! UI mirror payloads — emitted when a wire line is sent to the ESP32 so Tauri can
//! replay the same visual on a 12-LED strip preview (diagnostics).

use serde::Serialize;

pub const LED_COUNT: usize = 12;

#[derive(Clone, Debug, Serialize)]
pub struct LedMirrorEvent {
    /// Wire line sent (or `BOOT` for firmware boot RGB sanity).
    pub wire_line: String,
    pub label: String,
    pub sent_to_device: bool,
    /// Burst count (e.g. spray `F` lines batched together).
    #[serde(default)]
    pub repeat: u8,
    /// CS2 gunshot random mode (mirror picks palette like ESP).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gunshot_random: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gunshot_vivid: Option<bool>,
    /// Fixed gunshot RGB when random is off (`F` events only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gunshot_rgb: Option<[u8; 3]>,
}

pub fn mirror_label_for_line(line: &str) -> &'static str {
    match line {
        "0" => "LoL client ready",
        "1" => "LoL lobby / queue",
        "2" => "LoL champ select",
        "3" => "LoL champion locked",
        "4" => "LoL exit match",
        "5" => "LoL victory",
        "6" => "LoL defeat",
        "A" => "LoL auto attack",
        "B" => "LoL recall",
        "D" => "LoL death",
        "Q" => "LoL Q",
        "W" => "LoL W",
        "E" => "LoL E",
        "R" => "LoL R",
        "F" => "CS2 gunshot",
        "CK" => "CS2 kill",
        "CH" => "CS2 headshot",
        "CI" => "CS2 hit",
        "CX" => "CS2 death",
        "CV" => "CS2 hurt",
        "CA" => "CS2 assist",
        "CR" => "CS2 round live",
        "CW" => "CS2 round won",
        "CL" => "CS2 round lost",
        "CB" | "CB0" => "CS2 bomb ticker",
        "CD" => "CS2 bomb defused",
        "CM" => "CS2 smoke thrown",
        "CJ" => "CS2 flash thrown",
        "CE" => "CS2 HE grenade",
        "CU000" => "CS2 smoked (off)",
        "CF000" => "CS2 flashed (off)",
        "BOOT" => "Boot RGB test",
        _ if line.starts_with("CU") => "CS2 smoked overlay",
        _ if line.starts_with("CF") => "CS2 flashed overlay",
        _ if line.starts_with("CB") => "CS2 bomb ticker",
        _ if line.starts_with("CG") => "CS2 gunshot color",
        _ if line.starts_with('i') || line.starts_with('I') => "Idle theme",
        _ if line.starts_with('M') || line.starts_with('m') => "Music spectrum",
        _ if line.ends_with('Q') => "LoL Q",
        _ if line.ends_with('W') => "LoL W",
        _ if line.ends_with('E') => "LoL E",
        _ if line.ends_with('R') => "LoL R",
        _ => "LED effect",
    }
}

/// Emit a mirror event only when the wire line was actually queued to the ESP32.
pub fn emit_mirror_if_sent(
    mirror: Option<&(dyn Fn(LedMirrorEvent) + Send + Sync)>,
    line: &str,
    sent: bool,
    repeat: u8,
) {
    if !sent {
        return;
    }
    if let Some(hook) = mirror {
        hook(mirror_event(line, true, repeat));
    }
}

pub fn mirror_event(line: &str, sent: bool, repeat: u8) -> LedMirrorEvent {
    LedMirrorEvent {
        label: mirror_label_for_line(line).to_string(),
        wire_line: line.to_string(),
        sent_to_device: sent,
        repeat: repeat.max(1),
        gunshot_random: None,
        gunshot_vivid: None,
        gunshot_rgb: None,
    }
}

pub fn mirror_gunshot_event(sent: bool, repeat: u8) -> LedMirrorEvent {
    use crate::games::cs2::{color_for_shot, gunshot_random, gunshot_random_vivid};

    let rgb = if gunshot_random() {
        None
    } else {
        let (r, g, b) = color_for_shot();
        Some([r, g, b])
    };

    LedMirrorEvent {
        label: mirror_label_for_line("F").to_string(),
        wire_line: "F".into(),
        sent_to_device: sent,
        repeat: repeat.max(1),
        gunshot_random: Some(gunshot_random()),
        gunshot_vivid: Some(gunshot_random_vivid()),
        gunshot_rgb: rgb,
    }
}

pub fn mirror_boot_event() -> LedMirrorEvent {
    LedMirrorEvent {
        wire_line: "BOOT".into(),
        label: mirror_label_for_line("BOOT").into(),
        sent_to_device: false,
        repeat: 1,
        gunshot_random: None,
        gunshot_vivid: None,
        gunshot_rgb: None,
    }
}
