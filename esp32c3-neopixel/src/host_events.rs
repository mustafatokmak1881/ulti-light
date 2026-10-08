use crate::champion_registry::palette_for_wire_prefix;
use crate::led_brightness::{self, set_fx_level, set_idle_level};
use crate::constants::{
    AHRI_E_CHARM_MS, AHRI_R_RUSH_MS, AHRI_W_FOXFIRE_MS, EZREAL_R_TRUESHOT_MS, EZREAL_W_FLUX_MS,
    JINX_E_CHOMPERS_MS, JINX_R_ROCKET_MS, LUX_E_SINGULARITY_MS, LUX_R_FINAL_SPARK_MS,
    LUX_W_BARRIER_MS, MF_E_RAIN_MS, MF_R_RAIN_MS, SHACO_E_POISON_MS, SHACO_Q_DECEIVE_MS,
    SHACO_R_CLONE_MS, THEMED_R_MS, THEMED_W_MS, THRESH_R_BOX_MS, THRESH_W_LANTERN_MS,
    YASUO_R_LAST_BREATH_MS, YASUO_W_WALL_MS, YI_E_WUJU_MS, YI_R_HIGHLANDER_MS, YI_W_MEDITATE_MS,
    ZED_R_DEATH_MARK_MS, ZED_W_SHADOW_MS,
    TEEMO_R_TRAP_MS, TEEMO_W_SPEED_MS,
    ANIVIA_R_STORM_MS, ANIVIA_W_WALL_MS,
};
use crate::death_effect::run_death_heartbeat;
use crate::idle_effect::{IdleAnimator, IDLE_THEME_COUNT};
use crate::effect_log::EffectTrace;
use crate::host_protocol::{ascii_upper_byte, LineAccumulator};
use crate::lcu_effect::run_lcu_milestone;
use crate::led_io::clear_leds;
use crate::primitives::{
    run_ahri_charm, run_ahri_foxfire, run_ahri_orb, run_ahri_spirit_rush, run_blip,
    run_ezreal_arcane_shift, run_ezreal_essence_flux, run_ezreal_mystic_shot, run_ezreal_trueshot,
    run_jinx_chompers, run_jinx_rocket, run_jinx_switcheroo, run_jinx_zap, run_lux_final_spark,
    run_lux_light_binding, run_lux_prismatic_barrier, run_lux_singularity, run_mf_double_up,
    run_shaco_deceive, run_shaco_hallucinate, run_shaco_jack_in_box, run_shaco_two_shiv,
    run_yasuo_last_breath, run_yasuo_steel_tempest, run_yasuo_sweeping_blade, run_yasuo_wind_wall,
    run_zed_death_mark, run_zed_living_shadow, run_zed_shadow_slash, run_zed_shuriken,
    run_teemo_blinding_dart, run_teemo_move_quick, run_teemo_noxious_trap, run_teemo_toxic_shot,
    run_anivia_crystallize, run_anivia_flash_frost, run_anivia_frostbite, run_anivia_glacial_storm,
    run_themed_e, run_themed_q, run_themed_r, run_themed_w, run_thresh_box, run_thresh_flay,
    run_thresh_hook, run_thresh_lantern, run_yi_alpha_strike, run_yi_highlander, run_yi_w_meditate,
    run_yi_wuju_style, ThemePalette, PALETTE_ANNIE, PALETTE_ASHE, PALETTE_BRAND, PALETTE_CAITLYN,
    PALETTE_DARIUS, PALETTE_DIANA, PALETTE_GAREN, PALETTE_JANNA, PALETTE_JHIN, PALETTE_KARMA, PALETTE_LULU,
    PALETTE_MORGANA, PALETTE_SONA, PALETTE_VAYNE, PALETTE_VEIGAR, PALETTE_WARWICK,
};
use crate::rain_effect::run_rain;
use esp_hal::delay::Delay;
use esp_hal::time::Instant;
use esp_println::println;
use smart_leds::{RGB8, SmartLedsWrite};

#[inline]
fn log_slot_duration_ms(label: &str, started: Instant) {
    let ms = started.elapsed().as_millis();
    println!("[neopixel] {} {} ms", label, ms);
}

/// `Bi0`…`Bi100` idle, `Bf0`…`Bf100` game effects.
fn try_brightness_command<W>(
    trimmed: &[u8],
    led: &mut W,
    idle: &mut IdleAnimator,
) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if trimmed.len() < 3 {
        return false;
    }
    let b0 = ascii_upper_byte(trimmed[0]);
    let b1 = ascii_upper_byte(trimmed[1]);
    if b0 != b'B' || (b1 != b'I' && b1 != b'F' && b1 != b'M') {
        return false;
    }
    let digits = &trimmed[2..];
    if digits.is_empty() || !digits.iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut pct = 0u16;
    for &d in digits {
        pct = pct.saturating_mul(10).saturating_add((d - b'0') as u16);
        if pct > led_brightness::BRIGHTNESS_MAX as u16 {
            return false;
        }
    }
    let pct = pct as u8;
    match b1 {
        b'I' => {
            esp_println::println!("[host] Bi{} (idle brightness)", pct);
            set_idle_level(pct);
            idle.render(led);
        }
        b'F' => {
            esp_println::println!("[host] Bf{} (game brightness)", pct);
            set_fx_level(pct);
        }
        b'M' => {
            esp_println::println!("[host] Bm{} (music brightness)", pct);
            crate::led_brightness::set_music_level(pct);
            idle.render(led);
        }
        _ => return false,
    }
    crate::settings::save();
    true
}

/// Music spectrum `M` + 24 hex (12×u8) or legacy `m0`…`m255` decimal.
fn try_music_command(trimmed: &[u8], idle: &mut IdleAnimator) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    let b0 = ascii_upper_byte(trimmed[0]);
    if b0 != b'M' {
        return false;
    }
    let rest = &trimmed[1..];
    if rest.is_empty() {
        return false;
    }

    // Spectrum: exactly 24 hex digits → 12 band levels.
    if rest.len() == 24 && rest.iter().all(|b| b.is_ascii_hexdigit()) {
        let mut bands = [0u8; crate::constants::LED_COUNT];
        for i in 0..crate::constants::LED_COUNT {
            let hi = rest[i * 2];
            let lo = rest[i * 2 + 1];
            bands[i] = (hex_nibble(hi) << 4) | hex_nibble(lo);
        }
        idle.set_music_spectrum(&bands);
        return true;
    }

    // Legacy single level decimal.
    if rest.iter().all(|b| b.is_ascii_digit()) {
        let mut level = 0u16;
        for &d in rest {
            level = level.saturating_mul(10).saturating_add((d - b'0') as u16);
            if level > 255 {
                return false;
            }
        }
        idle.set_music_level(level as u8);
        return true;
    }
    false
}

#[inline]
fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}


/// Idle theme `i0`…`i15` (1 or 2 digit id).
fn try_idle_theme_command<W>(trimmed: &[u8], led: &mut W, idle: &mut IdleAnimator) -> bool
where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
{
    if trimmed.is_empty() {
        return false;
    }
    if ascii_upper_byte(trimmed[0]) != b'I' {
        return false;
    }
    let rest = &trimmed[1..];
    if rest.is_empty() || !rest.iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    // Reject leading junk / overflow past u8 theme space
    let mut id: u16 = 0;
    for &d in rest {
        id = id
            .saturating_mul(10)
            .saturating_add((d - b'0') as u16);
        if id >= 256 {
            return false;
        }
    }
    if id >= IDLE_THEME_COUNT as u16 {
        return false;
    }
    let id = id as u8;
    idle.apply_theme_now(id, led);
    let changed = crate::settings::saved_theme() != id;
    crate::settings::note_theme(id);
    if changed {
        crate::settings::save();
    }
    true
}


/// `Ls0` = allow idle ambient, `Ls1` = suppress idle (game/music only modes).
fn try_led_suppress_command(trimmed: &[u8]) -> bool {
    if trimmed.len() != 3 {
        return false;
    }
    if ascii_upper_byte(trimmed[0]) != b'L' || ascii_upper_byte(trimmed[1]) != b'S' {
        return false;
    }
    match trimmed[2] {
        b'0' => {
            crate::idle_effect::set_suppress_idle(false);
            true
        }
        b'1' => {
            crate::idle_effect::set_suppress_idle(true);
            true
        }
        _ => false,
    }
}

/// Run generic Q/W/E/R effects with themed palette + log slot timing.
fn handle_themed_dispatch<W, F>(
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    raw_slot: u8,
    palette: ThemePalette,
    champion_label: &str,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
{
    let t0 = Instant::now();
    match raw_slot {
        b'Q' => {
            let _ = run_themed_q(led, delay, rx_drain, acc, palette);
        }
        b'W' => {
            let _ = run_themed_w(led, delay, rx_drain, acc, palette, THEMED_W_MS);
        }
        b'E' => {
            let _ = run_themed_e(led, delay, rx_drain, acc, palette);
        }
        b'R' => {
            let _ = run_themed_r(led, delay, rx_drain, acc, palette, THEMED_R_MS);
        }
        _ => return,
    }
    log_slot_duration_ms(champion_label, t0);
}

pub fn handle_host_event<W, F, Tx>(
    trimmed: &[u8],
    led: &mut W,
    delay: &Delay,
    rx_drain: &mut F,
    acc: &mut LineAccumulator,
    _tx: &mut Tx,
    idle: &mut IdleAnimator,
) where
    W: SmartLedsWrite,
    W::Color: From<RGB8>,
    F: FnMut(&mut [u8]) -> usize,
    Tx: embedded_io::Write,
{
    if trimmed.is_empty() {
        return;
    }
    if crate::wifi_creds::try_parse_line(trimmed) {
        return;
    }
    if try_brightness_command(trimmed, led, idle) {
        return;
    }
    if try_music_command(trimmed, idle) {
        return;
    }
    if try_idle_theme_command(trimmed, led, idle) {
        return;
    }
    if try_led_suppress_command(trimmed) {
        return;
    }
    if crate::games::cs2::gunshot_config::try_parse_config_line(trimmed) {
        return;
    }
    if crate::games::cs2::smoke_overlay::try_parse_line(trimmed) {
        return;
    }
    if crate::games::cs2::flash_overlay::try_parse_line(trimmed) {
        return;
    }
    if crate::games::cs2::bomb_ticker::try_parse_line(trimmed) {
        return;
    }
    if trimmed.len() == 3 {
        let b0 = ascii_upper_byte(trimmed[0]);
        let b1 = ascii_upper_byte(trimmed[1]);
        let raw = ascii_upper_byte(trimmed[2]);
        if b0 == b'Z' && b1 == b'D' {
            let _trace = EffectTrace::start("zed");
            let t0 = Instant::now();
            match raw {
                b'Q' => {
                    let _ = run_zed_shuriken(led, delay, rx_drain, acc);
                    log_slot_duration_ms("ZedQ", t0);
                }
                b'W' => {
                    let _ = run_zed_living_shadow(led, delay, rx_drain, acc, ZED_W_SHADOW_MS);
                    log_slot_duration_ms("ZedW", t0);
                }
                b'E' => {
                    let _ = run_zed_shadow_slash(led, delay, rx_drain, acc);
                    log_slot_duration_ms("ZedE", t0);
                }
                b'R' => {
                    let _ = run_zed_death_mark(led, delay, rx_drain, acc, ZED_R_DEATH_MARK_MS);
                    log_slot_duration_ms("ZedR", t0);
                }
                _ => {}
            }
            return;
        }
        if b0 == b'T' && b1 == b'M' {
            let _trace = EffectTrace::start("teemo");
            let t0 = Instant::now();
            match raw {
                b'Q' => {
                    let _ = run_teemo_blinding_dart(led, delay, rx_drain, acc);
                    log_slot_duration_ms("TeemoQ", t0);
                }
                b'W' => {
                    let _ = run_teemo_move_quick(led, delay, rx_drain, acc, TEEMO_W_SPEED_MS);
                    log_slot_duration_ms("TeemoW", t0);
                }
                b'E' => {
                    let _ = run_teemo_toxic_shot(led, delay, rx_drain, acc);
                    log_slot_duration_ms("TeemoE", t0);
                }
                b'R' => {
                    let _ = run_teemo_noxious_trap(led, delay, rx_drain, acc, TEEMO_R_TRAP_MS);
                    log_slot_duration_ms("TeemoR", t0);
                }
                _ => {}
            }
            return;
        }
        if b0 == b'N' && b1 == b'V' {
            let _trace = EffectTrace::start("anivia");
            let t0 = Instant::now();
            match raw {
                b'Q' => {
                    let _ = run_anivia_flash_frost(led, delay, rx_drain, acc);
                    log_slot_duration_ms("AniviaQ", t0);
                }
                b'W' => {
                    let _ = run_anivia_crystallize(led, delay, rx_drain, acc, ANIVIA_W_WALL_MS);
                    log_slot_duration_ms("AniviaW", t0);
                }
                b'E' => {
                    let _ = run_anivia_frostbite(led, delay, rx_drain, acc);
                    log_slot_duration_ms("AniviaE", t0);
                }
                b'R' => {
                    let _ = run_anivia_glacial_storm(led, delay, rx_drain, acc, ANIVIA_R_STORM_MS);
                    log_slot_duration_ms("AniviaR", t0);
                }
                _ => {}
            }
            return;
        }
        if raw.is_ascii_alphabetic() {
            if let Some(palette) = palette_for_wire_prefix(b0, b1) {
                let _trace = EffectTrace::start("registry");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, palette, "Reg");
            }
        }
        return;
    }
    if trimmed.len() == 2 {
        let prefix = ascii_upper_byte(trimmed[0]);
        let raw = ascii_upper_byte(trimmed[1]);
        if prefix == b'C' {
            crate::games::cs2::dispatch::run_cs2_command(raw, led, delay, rx_drain, acc);
            return;
        }
        match prefix {
            b'Y' => {
                let _trace = EffectTrace::start("yi");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_yi_alpha_strike(led, delay, rx_drain, acc);
                        log_slot_duration_ms("YiQ", t0);
                    }
                    b'W' => {
                        run_yi_w_meditate(led, delay, rx_drain, acc, YI_W_MEDITATE_MS);
                        log_slot_duration_ms("YiW", t0);
                    }
                    b'E' => {
                        // Wuju Style buff — red/gold aggressive pulse (~5 s).
                        let _ = run_yi_wuju_style(led, delay, rx_drain, acc, YI_E_WUJU_MS);
                        log_slot_duration_ms("YiE", t0);
                    }
                    b'R' => {
                        // Highlander buff — rotating rainbow (~7 s).
                        let _ = run_yi_highlander(led, delay, rx_drain, acc, YI_R_HIGHLANDER_MS);
                        log_slot_duration_ms("YiR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'S' => {
                let _trace = EffectTrace::start("shaco");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        // Deceive — vanish, invisible ambient, reappear (~3.5 s).
                        let _ = run_shaco_deceive(led, delay, rx_drain, acc, SHACO_Q_DECEIVE_MS);
                        log_slot_duration_ms("ShacoQ", t0);
                    }
                    b'W' => {
                        // Jack In The Box — clown wind-up + POP! + fake laugh (~1.1 s).
                        let _ = run_shaco_jack_in_box(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ShacoW", t0);
                    }
                    b'E' => {
                        // Two-Shiv Poison — dagger flash + poison pulse (~2.5 s).
                        let _ = run_shaco_two_shiv(led, delay, rx_drain, acc, SHACO_E_POISON_MS);
                        log_slot_duration_ms("ShacoE", t0);
                    }
                    b'R' => {
                        // Hallucinate — Shaco ↔ clone alternation (~18 s).
                        let _ = run_shaco_hallucinate(led, delay, rx_drain, acc, SHACO_R_CLONE_MS);
                        log_slot_duration_ms("ShacoR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'L' => {
                let _trace = EffectTrace::start("lux");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_lux_light_binding(led, delay, rx_drain, acc);
                        log_slot_duration_ms("LuxQ", t0);
                    }
                    b'W' => {
                        let _ = run_lux_prismatic_barrier(led, delay, rx_drain, acc, LUX_W_BARRIER_MS);
                        log_slot_duration_ms("LuxW", t0);
                    }
                    b'E' => {
                        let _ = run_lux_singularity(led, delay, rx_drain, acc, LUX_E_SINGULARITY_MS);
                        log_slot_duration_ms("LuxE", t0);
                    }
                    b'R' => {
                        let _ = run_lux_final_spark(led, delay, rx_drain, acc);
                        log_slot_duration_ms("LuxR", t0);
                        let _ = LUX_R_FINAL_SPARK_MS; // keep const referenced.
                    }
                    _ => {}
                }
                return;
            }
            b'J' => {
                let _trace = EffectTrace::start("jinx");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_jinx_switcheroo(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxQ", t0);
                    }
                    b'W' => {
                        let _ = run_jinx_zap(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxW", t0);
                    }
                    b'E' => {
                        let _ = run_jinx_chompers(led, delay, rx_drain, acc, JINX_E_CHOMPERS_MS);
                        log_slot_duration_ms("JinxE", t0);
                    }
                    b'R' => {
                        let _ = run_jinx_rocket(led, delay, rx_drain, acc);
                        log_slot_duration_ms("JinxR", t0);
                        let _ = JINX_R_ROCKET_MS;
                    }
                    _ => {}
                }
                return;
            }
            b'H' => {
                let _trace = EffectTrace::start("ahri");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_ahri_orb(led, delay, rx_drain, acc);
                        log_slot_duration_ms("AhriQ", t0);
                    }
                    b'W' => {
                        let _ = run_ahri_foxfire(led, delay, rx_drain, acc, AHRI_W_FOXFIRE_MS);
                        log_slot_duration_ms("AhriW", t0);
                    }
                    b'E' => {
                        let _ = run_ahri_charm(led, delay, rx_drain, acc);
                        log_slot_duration_ms("AhriE", t0);
                        let _ = AHRI_E_CHARM_MS;
                    }
                    b'R' => {
                        let _ = run_ahri_spirit_rush(led, delay, rx_drain, acc, AHRI_R_RUSH_MS);
                        log_slot_duration_ms("AhriR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'X' => {
                let _trace = EffectTrace::start("ezreal");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_ezreal_mystic_shot(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzQ", t0);
                    }
                    b'W' => {
                        let _ = run_ezreal_essence_flux(led, delay, rx_drain, acc, EZREAL_W_FLUX_MS);
                        log_slot_duration_ms("EzW", t0);
                    }
                    b'E' => {
                        let _ = run_ezreal_arcane_shift(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzE", t0);
                    }
                    b'R' => {
                        let _ = run_ezreal_trueshot(led, delay, rx_drain, acc);
                        log_slot_duration_ms("EzR", t0);
                        let _ = EZREAL_R_TRUESHOT_MS;
                    }
                    _ => {}
                }
                return;
            }
            b'T' => {
                let _trace = EffectTrace::start("thresh");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_thresh_hook(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ThreshQ", t0);
                    }
                    b'W' => {
                        let _ = run_thresh_lantern(led, delay, rx_drain, acc, THRESH_W_LANTERN_MS);
                        log_slot_duration_ms("ThreshW", t0);
                    }
                    b'E' => {
                        let _ = run_thresh_flay(led, delay, rx_drain, acc);
                        log_slot_duration_ms("ThreshE", t0);
                    }
                    b'R' => {
                        let _ = run_thresh_box(led, delay, rx_drain, acc, THRESH_R_BOX_MS);
                        log_slot_duration_ms("ThreshR", t0);
                    }
                    _ => {}
                }
                return;
            }
            b'A' => {
                let _trace = EffectTrace::start("yasuo");
                let t0 = Instant::now();
                match raw {
                    b'Q' => {
                        let _ = run_yasuo_steel_tempest(led, delay, rx_drain, acc);
                        log_slot_duration_ms("YasuoQ", t0);
                    }
                    b'W' => {
                        let _ = run_yasuo_wind_wall(led, delay, rx_drain, acc, YASUO_W_WALL_MS);
                        log_slot_duration_ms("YasuoW", t0);
                    }
                    b'E' => {
                        let _ = run_yasuo_sweeping_blade(led, delay, rx_drain, acc);
                        log_slot_duration_ms("YasuoE", t0);
                    }
                    b'R' => {
                        let _ = run_yasuo_last_breath(led, delay, rx_drain, acc, YASUO_R_LAST_BREATH_MS);
                        log_slot_duration_ms("YasuoR", t0);
                    }
                    _ => {}
                }
                return;
            }
            // ── Themed palette champions (each uses its own character-specific palette) ──
            b'N' => {
                let _trace = EffectTrace::start("annie");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_ANNIE, "Annie");
                return;
            }
            b'O' => {
                let _trace = EffectTrace::start("brand");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_BRAND, "Brand");
                return;
            }
            b'G' => {
                let _trace = EffectTrace::start("veigar");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_VEIGAR, "Veigar");
                return;
            }
            b'F' => {
                let _trace = EffectTrace::start("ashe");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_ASHE, "Ashe");
                return;
            }
            b'I' => {
                let _trace = EffectTrace::start("janna");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_JANNA, "Janna");
                return;
            }
            b'V' => {
                let _trace = EffectTrace::start("vayne");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_VAYNE, "Vayne");
                return;
            }
            b'P' => {
                let _trace = EffectTrace::start("morgana");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_MORGANA, "Morgana");
                return;
            }
            b'K' => {
                let _trace = EffectTrace::start("caitlyn");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_CAITLYN, "Caitlyn");
                return;
            }
            b'U' => {
                let _trace = EffectTrace::start("sona");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_SONA, "Sona");
                return;
            }
            b'M' => {
                let _trace = EffectTrace::start("diana");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_DIANA, "Diana");
                return;
            }
            b'Z' => {
                let _trace = EffectTrace::start("lulu");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_LULU, "Lulu");
                return;
            }
            b'B' => {
                let _trace = EffectTrace::start("karma");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_KARMA, "Karma");
                return;
            }
            b'C' => {
                let _trace = EffectTrace::start("garen");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_GAREN, "Garen");
                return;
            }
            b'D' => {
                let _trace = EffectTrace::start("darius");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_DARIUS, "Darius");
                return;
            }
            b'R' => {
                let _trace = EffectTrace::start("jhin");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_JHIN, "Jhin");
                return;
            }
            b'W' => {
                let _trace = EffectTrace::start("warwick");
                handle_themed_dispatch(led, delay, rx_drain, acc, raw, PALETTE_WARWICK, "Warwick");
                return;
            }
            _ => return,
        }
    }
    if trimmed.len() != 1 {
        return;
    }
    let raw = trimmed[0];
    let _trace = EffectTrace::start("host");

    if raw == b'c' {
        clear_leds(led);
        return;
    }

    if raw == b'i' || raw == b'I' {
        // Explicit idle request: no effect; main loop returns to ambient.
        return;
    }

    if let b'0'..=b'6' = raw {
        run_lcu_milestone(raw, led, delay, rx_drain, acc);
        return;
    }

    match ascii_upper_byte(raw) {
        b'Q' => {
            // MF Double Up — 2 fast random-color strikes (bouncing bullet).
            let t0 = Instant::now();
            let _ = run_mf_double_up(led, delay, rx_drain, acc);
            log_slot_duration_ms("Q", t0);
        }
        b'W' => {
            // MF Strut — quick bright cyan "speed" flash (movement burst).
            let t0 = Instant::now();
            let _ = run_blip(led, delay, rx_drain, acc, 80, 220, 255, 255, 12);
            log_slot_duration_ms("W", t0);
        }
        b'E' => {
            // MF Make It Rain — orange/red bullet rain.
            let t0 = Instant::now();
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_E_RAIN_MS,
                218,
                14,
                32,
                false,
                3,
                false,
            );
            log_slot_duration_ms("E", t0);
        }
        b'R' => {
            // MF Bullet Time — dense fire-colored continuous bullet stream.
            let t0 = Instant::now();
            let _ = run_rain(
                led,
                delay,
                rx_drain,
                acc,
                MF_R_RAIN_MS,
                242,
                11,
                26,
                true,
                0,
                false,
            );
            log_slot_duration_ms("R", t0);
        }
        b'A' => {
            // LoL auto attack — warm yellow short glint (on hit).
            let _ = run_blip(led, delay, rx_drain, acc, 255, 220, 100, 255, 6);
        }
        b'F' => {
            // CS2 gunshot — indoor muzzle flash (see games/cs2/gunshot.rs).
            crate::games::cs2::gunshot::run_gunshot(led, delay, rx_drain, acc);
        }
        b'B' => {
            // Recall — calm blue glint (returning home).
            let _ = run_blip(led, delay, rx_drain, acc, 80, 200, 255, 255, 12);
        }
        b'D' => run_death_heartbeat(led, delay, rx_drain, acc),
        _ => {}
    }
}
