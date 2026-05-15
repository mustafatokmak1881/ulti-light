//! ESP `lcu_effect` / `death_effect` ile aynı sekanslar → `F:` / `W:` / `c`.

use super::{flash_steps, f_line, wire_script_flat};

fn solid(rgb: [u8; 3]) -> [[u8; 3]; super::LED_COUNT] {
    [rgb; super::LED_COUNT]
}

fn solid_hold(r: u8, g: u8, b: u8, br: u8, hold_ms: u16) -> (String, u64) {
    (
        f_line(&solid([r, g, b]), br),
        u64::from(hold_ms),
    )
}

/// Eski `death_effect::run_death_heartbeat`.
pub fn death_heartbeat_steps() -> Vec<(String, u64)> {
    let mut o = Vec::new();
    o.push(solid_hold(255, 0, 0, 255, 820));
    o.push(solid_hold(0, 0, 0, 255, 95));

    let cycles: [((u8, u8, u8), u8, u16, u16, u16, u16, u16); 7] = [
        ((248, 0, 0), 248, 105, 108, 78, 118, 360),
        ((228, 0, 0), 230, 118, 128, 84, 138, 440),
        ((195, 0, 0), 205, 138, 158, 94, 172, 540),
        ((155, 0, 0), 170, 158, 185, 104, 200, 630),
        ((118, 0, 0), 130, 172, 225, 118, 248, 740),
        ((72, 0, 0), 88, 205, 270, 138, 310, 980),
        ((38, 0, 0), 58, 238, 310, 158, 368, 1180),
    ];

    for (rgb, br, lub_on, lub_off, dub_on, dub_off, rest_dark) in cycles {
        let (r, g, b) = rgb;
        let dr = (r as u16 * 85 / 100).min(255) as u8;
        let dg = (g as u16 * 85 / 100).min(255) as u8;
        let db = (b as u16 * 85 / 100).min(255) as u8;
        let dub_br = (br as u16 * 78 / 100).min(255) as u8;
        o.extend(flash_steps(r, g, b, br, lub_on, lub_off, 1));
        o.extend(flash_steps(dr, dg, db, dub_br, dub_on, dub_off, 1));
        o.push(solid_hold(0, 0, 0, 255, rest_dark));
        o.push((String::new(), 40));
    }
    o.push(("c".to_string(), 0));
    o
}

#[must_use]
pub fn death_wire() -> Vec<String> {
    wire_script_flat(&death_heartbeat_steps())
}

/// Eski `lcu_effect::run_lcu_milestone`.
#[must_use]
pub fn lcu_milestone_steps(digit: u8) -> Vec<(String, u64)> {
    match digit {
        b'0' => {
            let mut a = flash_steps(40, 160, 255, 220, 70, 70, 2);
            a.extend(flash_steps(20, 100, 200, 200, 50, 50, 2));
            a
        }
        b'1' => {
            let mut a = flash_steps(255, 160, 40, 230, 32, 28, 2);
            a.extend(flash_steps(255, 160, 40, 230, 32, 28, 2));
            a
        }
        b'2' => flash_steps(160, 100, 255, 210, 38, 32, 2),
        b'3' => {
            let mut a = flash_steps(255, 200, 90, 245, 55, 55, 3);
            a.extend(flash_steps(255, 200, 90, 235, 40, 36, 2));
            a
        }
        b'4' => {
            let mut v = flash_steps(50, 190, 215, 215, 36, 32, 2);
            v.extend(flash_steps(210, 235, 255, 195, 45, 50, 2));
            v.push((f_line(&solid([30, 120, 150]), 120), 180));
            v
        }
        b'5' => {
            let mut v = Vec::new();
            v.push((f_line(&solid([30, 255, 95]), 255), 180));
            v.extend(flash_steps(255, 245, 80, 245, 38, 34, 4));
            v.extend(flash_steps(70, 255, 130, 240, 32, 28, 2));
            v.extend(flash_steps(240, 255, 255, 230, 48, 40, 3));
            v.push((f_line(&solid([40, 200, 100]), 200), 420));
            v
        }
        b'6' => {
            let mut v = Vec::new();
            v.push((f_line(&solid([90, 40, 120]), 245), 220));
            v.extend(flash_steps(140, 80, 200, 200, 95, 95, 2));
            v.extend(flash_steps(60, 55, 110, 175, 40, 36, 2));
            v.extend(flash_steps(40, 50, 95, 150, 120, 130, 2));
            v.push((f_line(&solid([15, 25, 55]), 95), 650));
            v
        }
        _ => vec![("c".to_string(), 0)],
    }
}

#[must_use]
pub fn lcu_milestone_wire(digit: u8) -> Vec<String> {
    wire_script_flat(&lcu_milestone_steps(digit))
}

/// Eski `run_blip` — oto atış.
#[must_use]
pub fn basic_attack_wire() -> Vec<String> {
    wire_script_flat(&super::blip_timeline(255, 220, 100, 255, 6))
}

/// Eski `run_blip` — recall.
#[must_use]
pub fn recall_wire() -> Vec<String> {
    wire_script_flat(&super::blip_timeline(80, 200, 255, 255, 12))
}
