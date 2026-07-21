//! In-match events: **Q/W/E/R**, **auto attack (physical damage counter)**, HP / mana thresholds (`allgamedata`). **Not LCU** — abilities are derived from **`127.0.0.1:2999/liveclientdata/allgamedata`** CD/mana/events.
//!
//! - **HTTPS 2999** — short-interval poll (no official WebSocket for this API). Default **`ULTI_LIGHT_GAME_POLL_MS=50`**; use **`ULTI_LIGHT_GAME_DIFF_LOG=1`** to print `[GAME-DIFF]` lines vs the previous sample. When MF Q/W/E has **multiple candidates in the same tick**, uncertainty warning: **`ULTI_LIGHT_UNCERTAIN_ABILITY_LOG=1`** → `[ABILITY-UNCERTAIN]`.
//! - Champion theme LED (`themed_ability_wire_line`): when written to serial, HTTP inside **`spawn_gameplay_event_feed`** **pauses until the hold expires** (`ability_serial_led_hold`); prevents collisions. Disable with **`ULTI_LIGHT_GAME_POLL_HOLD_OFF=1`**.
//! - Abilities: CD increase near zero, spike thresholds, nested JSON CD reads; extra Q/W/E spikes
//!   and (while CD still reads ~0) **mana drop** hints when other slots are stable (`QWE_MANA_CD_NOW_MAX` is relaxed for delayed API).
//!   Master Yi **E**: mana path + CD kept together; Wuju often omits mana/CD → toggle also caught via `abilities.E` JSON fingerprint. R also uses event list + mana hint.
//! - **Miss Fortune Q/W/E:** Multiple `fire` in one poll → candidate list; **edge (ready→CD)**, then **largest Δ**, then (if separated enough) **typical cost near mana drop**. If multiple candidates still tie, **none is chosen**. For **MF R event feed + continuous `Events` updates**, combine event hint with **ΔR CD ≥ `MF_R_CD_DELTA_MIN`** to stop fake ults from small R CD noise (`r_hint` alone cannot clear the QWE list). **E vs R:** QWE mana/E spikes use `mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN` (~98); R uses separate mana/CD.
//! - **Auto attack:** increase in `physicalDamageDealt` / `physicalDamageDealtToChampions` inside `championStats` (if present);
//!   emits when no ability detected in the same tick and debounce elapsed (silent if API fields missing).
//! - **Champion hit:** `*DealtToChampions` + `totalDamageDealtToChampions` (if present). In Swiftplay / some modes these fields **never arrive** → strike LED cannot fire; optional fallback: **`ULTI_LIGHT_STRIKE_TOTAL_DEALT=1`** (damage to all targets, minion noise possible).
//! - **No cooldown:** if `abilities` lacks CD fields, all CDs stay 0; for Master Yi use **mana cost + priority** for single-slot guess (Wuju / Swiftplay).
//! - Q/W/E and R **mana drop** hints only when `resourceType == MANA`; on resources like Yasuo (WIND/flow),
//!   changing `resourceValue` would cause wrong ability + no LED on cast (ability assumed, AA suppressed).
//! - **Recall:** snapshot (`isRecalling`/`isBacking`…) + event feed; if player name mismatches, still tries summoner/`riotId` strings due to localization.
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use crate::services::champions::helpers::{
    active_player_champion_name, live_player_row_matches_active,
};
use crate::services::champions::{
    ChampionLedVisual, THEMED_POST_ABILITY_STRIKE_SUPPRESS, champion_led_for_active,
    champions_needs_led_theme,
    cooldown::other_slots_stable_for_qwe,
    master_yi::{
        has_alpha_strike_q, has_wuju_style_e, is_master_yi_for_mana_infer,
        yi_infer_mana_spell_slot_ex, yi_w_cd_spiked, yi_w_on_cooldown, yi_wuju_e_mana_fallback_ex,
    },
    miss_fortune::{
        MF_MISS_FORTUNE_R_MANA_DROP_MIN, MF_R_CD_DELTA_MIN, MF_R_CD_PREV_READY_MAX,
        active_player_is_miss_fortune, mf_pick_best_qwe_candidate, other_slots_stable_for_mf_qwe,
    },
    teemo::{
        TEEMO_Q_MANA_HINT_MAX, TEEMO_R_MANA_DROP_MIN, TEEMO_R_MANA_HINT_MIN, active_player_is_teemo,
    },
    themed_qwe::{
        THEMED_QWE_R_CD_DELTA_MIN, active_player_uses_strict_qwe, themed_pick_best_qwe_candidate,
        themed_qwe_fire_ok,
    },
};

const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
const PLAYER_SUMMONER_SPELLS: &str = "https://127.0.0.1:2999/liveclientdata/playersummonerspells";
const ABILITY_KEYS: [&str; 4] = ["Q", "W", "E", "R"];
/// Treat as "ready" (API float + one-tick delay).
const CD_EPS: f64 = 0.08;
/// Previous CD was small, large jump in one frame = cast (missed zero read).
const CD_SPIKE_PREV_MAX: f64 = 0.35;
const CD_SPIKE_DELTA_MIN: f64 = 0.55;
const CD_SPIKE_NOW_MIN: f64 = 0.45;
/// Q/W/E: CD arrives as a small single-frame increase (API delay); R uses general `CD_SPIKE_*` + ult rules.
const QWE_SPIKE_PREV_MAX: f64 = 1.6;
const QWE_SPIKE_DELTA_MIN: f64 = 0.18;
const QWE_SPIKE_NOW_MIN: f64 = 0.28;
/// Q/W/E: mana drop while API CD ~0 (other slots' CD did not spike this tick).
const QWE_MANA_DROP_MIN: f64 = 38.0;
const QWE_MANA_DROP_MAX: f64 = 118.0;
/// Q/W/E mana hint: still treat API CD as very small (Live Client sometimes lags one tick).
const QWE_MANA_CD_NOW_MAX: f64 = 0.55;
/// E-slot mana hint floor (lower-cost E than Q/W; e.g. Master Yi Wuju ~50).
const QWE_MANA_DROP_MIN_E_SLOT: f64 = 18.0;
/// R: typical single-tick mana drop floor seen with ult (generic champions).
const R_MANA_DROP_MIN: f64 = 90.0;

const AA_DAMAGE_STAT_KEYS: [&str; 2] = ["physicalDamageDealt", "physicalDamageDealtToChampions"];
/// Single-poll "physical damage increased" threshold (noise / floating point).
const AA_DAMAGE_DELTA_MIN: f64 = 2.5;
/// Do not count as auto attack when huge spikes merge in one tick (ability burst etc.).
const AA_DAMAGE_DELTA_MAX: f64 = 900.0;
/// Minimum time between consecutive auto-attack LEDs.
const AA_DEBOUNCE: Duration = Duration::from_millis(170);
/// Filter repeat LED triggers for the same skill.
const ABILITY_DEBOUNCE: Duration = Duration::from_millis(120);
/// Yi **Meditate (W)**: mana drains continuously during channel → same slot mana-path fires again; back-to-back `YW` and long display.
/// Firmware YI_W_MEDITATE_MS (4000) + small margin.
const YI_W_LED_DEBOUNCE: Duration = Duration::from_millis(4100);
const RECALL_LED_DEBOUNCE: Duration = Duration::from_millis(2500);
/// In no-CD modes mana drop may split across ticks (~12 + ~38 etc.); accumulation window for Yi inference.
const YI_MANA_ACC_WINDOW: Duration = Duration::from_millis(220);
/// Champion damage counter increase (excluding minions); floor to cut DoT noise.
const STRIKE_DELTA_MIN: f64 = 2.0;
const STRIKE_DELTA_MAX: f64 = 4000.0;
const STRIKE_DEBOUNCE: Duration = Duration::from_millis(95);
/// After themed MF/Yi LED, suppress **`ChampionStrike`** — `crate::services::champions::THEMED_POST_ABILITY_STRIKE_SUPPRESS`
/// (inside `update`).
/// When `ULTI_LIGHT_STRIKE_TOTAL_DEALT=1`: phys+magic+true total damage threshold (minions included).
const STRIKE_TOTAL_DEALT_DELTA_MIN: f64 = 45.0;

#[inline]
fn ability_emit_debounce(champion_led: ChampionLedVisual, slot_index: usize) -> Duration {
    if champion_led == ChampionLedVisual::MasterYi && slot_index == 1 {
        YI_W_LED_DEBOUNCE
    } else {
        ABILITY_DEBOUNCE
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilitySlot {
    Q,
    W,
    E,
    R,
}

impl AbilitySlot {
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::Q),
            1 => Some(Self::W),
            2 => Some(Self::E),
            3 => Some(Self::R),
            _ => None,
        }
    }

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Q => 0,
            Self::W => 1,
            Self::E => 2,
            Self::R => 3,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::Q => 'Q',
            Self::W => 'W',
            Self::E => 'E',
            Self::R => 'R',
        }
    }
}

/// Keyboard **D** / **F** slots (usually left/right summoner; API is typically first / second summoner).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummonerSlot {
    D,
    F,
}

impl SummonerSlot {
    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Self::D),
            1 => Some(Self::F),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::D => 'D',
            Self::F => 'F',
        }
    }
}

#[derive(Debug, Clone)]
pub enum GameplayEvent {
    AbilityCast {
        slot: AbilitySlot,
        /// In-match themed NeoPixel: MF `Q`…`R`, Master Yi `YQ`…`YR`; `None` = console only.
        champion_led: ChampionLedVisual,
    },
    /// Right-click / auto-attack hint (`physicalDamageDealt*`).
    BasicAttack,
    /// Recall channel / return to base (Live Client event or rising edge on `recall` field).
    RecallStarted,
    /// Total damage to champions increased (not to minions).
    ChampionStrike,
    Died,
    HpLow {
        pct: u8,
    },
    HpRecovered {
        pct: u8,
    },
    ManaLow {
        pct: u8,
    },
    ManaRecovered {
        pct: u8,
    },
    /// Summoner D or F cast (CD rising edge / spike); logged to console, no NeoPixel.
    SummonerCast {
        slot: SummonerSlot,
        champion_led: ChampionLedVisual,
    },
}

#[derive(Clone, Copy)]
struct GameDiffSnapshot {
    cds: [f64; 4],
    levels: [u64; 4],
    mp: f64,
    hp_pct: u8,
    mp_pct: u8,
    recall_shallow: bool,
    recall_blob: bool,
    events_max_id: i64,
    abilities_fp: u64,
    focal_lc_len: usize,
}

impl GameDiffSnapshot {
    fn capture(json: &Value) -> Self {
        let (hp_pct, mp_pct, current_mp) = read_hp_mp_pct(json);
        let (levels, cds) = read_ability_levels_cds(json);
        let focal_lc = focal_player_recall_snapshot_lc(json);
        let focal_lc_len = focal_lc.len();
        let recall_blob = snapshot_hints_recalling_active(&focal_lc);
        Self {
            cds,
            levels,
            mp: current_mp,
            hp_pct,
            mp_pct,
            recall_shallow: shallow_recalling_active(json),
            recall_blob,
            events_max_id: json_events_max_id(json),
            abilities_fp: json_subtree_fp(json, &["activePlayer", "abilities"]),
            focal_lc_len,
        }
    }
}

fn game_diff_log_enabled() -> bool {
    std::env::var("ULTI_LIGHT_GAME_DIFF_LOG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn uncertain_ability_log_enabled() -> bool {
    std::env::var("ULTI_LIGHT_UNCERTAIN_ABILITY_LOG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn hash_json_str(s: &str) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn json_subtree_fp(json: &Value, path: &[&str]) -> u64 {
    let mut cur = json;
    for seg in path {
        let Some(next) = cur.get(*seg) else {
            return 0;
        };
        cur = next;
    }
    serde_json::to_string(cur)
        .map(|s| hash_json_str(&s))
        .unwrap_or(0)
}

fn json_events_max_id(json: &Value) -> i64 {
    json.get("events")
        .and_then(|e| e.get("Events"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|ev| ev.get("EventID").and_then(|x| x.as_i64()))
                .max()
                .unwrap_or(-1)
        })
        .unwrap_or(-1)
}

fn diff_game_snapshots(prev: &GameDiffSnapshot, cur: &GameDiffSnapshot) -> Vec<String> {
    let mut lines = Vec::new();
    const CD_EPS_DIFF: f64 = 0.03;

    if prev.recall_shallow != cur.recall_shallow {
        lines.push(format!(
            "recall_shallow: {} → {}",
            prev.recall_shallow, cur.recall_shallow
        ));
    }
    if prev.recall_blob != cur.recall_blob {
        lines.push(format!(
            "recall_blob_hint: {} → {}",
            prev.recall_blob, cur.recall_blob
        ));
    }

    if cur.events_max_id != prev.events_max_id {
        lines.push(format!(
            "events_max_id: {} → {}",
            prev.events_max_id, cur.events_max_id
        ));
    }

    if prev.abilities_fp != cur.abilities_fp {
        lines.push(format!(
            "abilities_fp: {:016x} → {:016x}",
            prev.abilities_fp, cur.abilities_fp
        ));
    }

    if prev.focal_lc_len != cur.focal_lc_len {
        lines.push(format!(
            "focal_recall_snippet_chars: {} → {}",
            prev.focal_lc_len, cur.focal_lc_len
        ));
    }

    let slots = ['Q', 'W', 'E', 'R'];
    for i in 0..4 {
        if prev.levels[i] != cur.levels[i] {
            lines.push(format!(
                "{} level: {} → {}",
                slots[i], prev.levels[i], cur.levels[i]
            ));
        }
        if (prev.cds[i] - cur.cds[i]).abs() > CD_EPS_DIFF {
            lines.push(format!(
                "{} cd_s: {:.3} → {:.3} (Δ{:+.3})",
                slots[i],
                prev.cds[i],
                cur.cds[i],
                cur.cds[i] - prev.cds[i]
            ));
        }
    }

    const MP_EPS: f64 = 0.5;
    if (prev.mp - cur.mp).abs() > MP_EPS {
        lines.push(format!(
            "resource_value: {:.1} → {:.1} (Δ{:+.1})",
            prev.mp,
            cur.mp,
            cur.mp - prev.mp
        ));
    }

    let hp_delta = hp_pct_delta_signed(prev.hp_pct, cur.hp_pct);
    if hp_delta.unsigned_abs() >= 4 {
        lines.push(format!(
            "hp_pct: {} → {} (Δ{hp_delta:+})",
            prev.hp_pct, cur.hp_pct
        ));
    }

    let mp_delta = mp_pct_delta_signed(prev.mp_pct, cur.mp_pct);
    if mp_delta.unsigned_abs() >= 5 {
        lines.push(format!(
            "mp_pct: {} → {} (Δ{mp_delta:+})",
            prev.mp_pct, cur.mp_pct
        ));
    }

    lines
}

fn hp_pct_delta_signed(a: u8, b: u8) -> i32 {
    i32::from(a) - i32::from(b)
}

fn mp_pct_delta_signed(a: u8, b: u8) -> i32 {
    i32::from(a) - i32::from(b)
}

#[derive(Default)]
struct GameMachine {
    last_cd: [f64; 4],
    cd_warmed_up: bool,
    last_mp: f64,
    last_hp: f64,
    /// Highest processed `events.Events[].EventID` (R hint + recall scan).
    last_event_id: i64,
    first_sample: bool,
    hp_low: bool,
    dead: bool,
    mana_low: bool,
    /// Peak `physicalDamageDealt*` value (`None` = auto attack disabled).
    last_physical_damage: Option<f64>,
    last_basic_attack_led: Option<Instant>,
    last_ability_led: [Option<Instant>; 4],
    last_damage_to_champions: Option<f64>,
    last_champion_strike_led: Option<Instant>,
    /// `ULTI_LIGHT_STRIKE_TOTAL_DEALT` fallback: total damage to all targets.
    last_total_damage_dealt: Option<f64>,
    /// Swiftplay: mana cost split across samples → short-lived sum for Yi.
    yi_mana_acc: f64,
    yi_mana_acc_since: Option<Instant>,
    recall_flag_prev: bool,
    last_recall_led: Option<Instant>,
    /// On first successful `events.Events`, max EventID is set — past events are not replayed as recall.
    events_bootstrapped: bool,
    /// Consecutive poll comparison (`ULTI_LIGHT_GAME_DIFF_LOG`).
    diff_prev: Option<GameDiffSnapshot>,
    yi_e_fp_initialized: bool,
    last_yi_e_fingerprint: u64,
    /// Summoner D (0) / F (1) remaining CD (same `ability_cooldown` family as abilities).
    last_sum_cd: [f64; 2],
    last_summoner_led: [Option<Instant>; 2],
    /// Themed ability LED (MF / Master Yi) fired — `ChampionStrike` suppressed briefly.
    last_themed_champion_ability_led_at: Option<Instant>,
    /// Teemo / Anivia: last Q/W/E LED — blocks weak cross-slot CD noise for a short window.
    last_strict_qwe_led_at: Option<Instant>,
    last_strict_qwe_led_slot: Option<usize>,
}

impl GameMachine {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn try_emit_recall(&mut self, out: &mut Vec<GameplayEvent>) {
        let now = Instant::now();
        let ok = match self.last_recall_led {
            None => true,
            Some(t) => now.duration_since(t) >= RECALL_LED_DEBOUNCE,
        };
        if !ok {
            return;
        }
        self.last_recall_led = Some(now);
        out.push(GameplayEvent::RecallStarted);
    }

    fn update(&mut self, json: &Value, summoner_spell_doc: Option<&Value>) -> Vec<GameplayEvent> {
        let mut out = Vec::new();

        if game_diff_log_enabled() {
            let snap = GameDiffSnapshot::capture(json);
            if let Some(ref prev) = self.diff_prev {
                for line in diff_game_snapshots(prev, &snap) {
                    println!("[GAME-DIFF] {line}");
                }
            }
            self.diff_prev = Some(snap);
        } else {
            self.diff_prev = None;
        }

        let (hp_pct, mp_pct, current_mp) = read_hp_mp_pct(json);
        let current_hp = json["activePlayer"]["championStats"]["currentHealth"]
            .as_f64()
            .unwrap_or(0.0);
        let (levels, cds) = read_ability_levels_cds(json);
        let yi_hp_healing =
            self.first_sample && self.last_hp > 1.0 && current_hp > self.last_hp + 0.5;
        let yi_w_channel = yi_w_on_cooldown(cds[1]) || yi_w_cd_spiked(self.last_cd[1], cds[1]);

        if !self.cd_warmed_up {
            self.last_cd = cds;
            self.last_sum_cd = read_summoner_spell_cds(json, summoner_spell_doc);
            self.cd_warmed_up = true;
        } else if self.first_sample {
            let r_from_events =
                process_event_feed_for_r_and_recall(json, self, &levels, &cds, &mut out);
            self.detect_recall_snapshot_edges(json, &mut out);
            self.detect_ability_casts(
                json,
                levels,
                cds,
                current_mp,
                current_hp,
                r_from_events,
                &mut out,
            );
            let e_led_this_tick = out.iter().any(|e| {
                matches!(
                    e,
                    GameplayEvent::AbilityCast {
                        slot: AbilitySlot::E,
                        ..
                    }
                )
            });
            if !e_led_this_tick
                && !(is_master_yi_for_mana_infer(json) && (yi_hp_healing || yi_w_channel))
            {
                self.detect_yi_wuju_e_fingerprint(json, levels, &mut out);
            }
            let ability_fired = out
                .iter()
                .any(|e| matches!(e, GameplayEvent::AbilityCast { .. }));
            if !ability_fired {
                self.detect_basic_attack_damage(json, &mut out);
            }
            // Summoner D/F first: if damage increase in same sample would emit `ChampionStrike`, keep
            // `last_themed_champion_ability_led_at` current so MF LED does not double (summoner + sword).
            self.detect_summoner_casts(json, summoner_spell_doc, &mut out);
            self.detect_champion_strike(json, &mut out);
            self.last_cd = cds;
        }

        self.last_mp = current_mp;
        self.last_hp = current_hp;
        self.first_sample = true;
        push_hp_mana_threshold_events(self, hp_pct, mp_pct, &mut out);
        // Themed ability and sword in same sample/tick — suppress double LED / MF+Yi overlap.
        if out.iter().any(|e| match e {
            GameplayEvent::AbilityCast {
                champion_led: l, ..
            } => champions_needs_led_theme(*l),
            GameplayEvent::SummonerCast {
                champion_led: l, ..
            } => champions_needs_led_theme(*l),
            _ => false,
        }) {
            out.retain(|e| !matches!(e, GameplayEvent::ChampionStrike));
        }
        out
    }

    fn detect_recall_snapshot_edges(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let now_act = shallow_recalling_active(json);
        if now_act && !self.recall_flag_prev {
            self.try_emit_recall(out);
        }
        self.recall_flag_prev = now_act;
    }

    fn detect_ability_casts(
        &mut self,
        json: &Value,
        levels: [u64; 4],
        cds: [f64; 4],
        current_mp: f64,
        current_hp: f64,
        r_from_events: bool,
        out: &mut Vec<GameplayEvent>,
    ) {
        let resource_type = json["activePlayer"]["championStats"]["resourceType"]
            .as_str()
            .unwrap_or("");
        let champ_led = champion_led_for_active(json);
        let use_mana_drop_hints = resource_type.eq_ignore_ascii_case("mana")
            || (champ_led == ChampionLedVisual::Zed
                && resource_type.eq_ignore_ascii_case("energy"));

        let mana_lost = (self.last_mp - current_mp).max(0.0);
        let hp_healing = self.first_sample && self.last_hp > 1.0 && current_hp > self.last_hp + 0.5;
        let w_cd_spiked = yi_w_cd_spiked(self.last_cd[1], cds[1]);
        let w_on_cd = yi_w_on_cooldown(cds[1]);
        let is_yi = is_master_yi_for_mana_infer(json);
        // Master Yi always uses mana path + R guards (W meditate must not fake ult).
        let yi_mana_path = use_mana_drop_hints && is_yi;
        let yi_mana_for_infer = if yi_mana_path {
            let now_t = Instant::now();
            let reset_window = self
                .yi_mana_acc_since
                .map(|t| now_t.duration_since(t) > YI_MANA_ACC_WINDOW)
                .unwrap_or(true);
            if reset_window {
                self.yi_mana_acc_since = Some(now_t);
                self.yi_mana_acc = mana_lost;
            } else {
                self.yi_mana_acc += mana_lost;
            }
            self.yi_mana_acc
        } else {
            self.yi_mana_acc = 0.0;
            self.yi_mana_acc_since = None;
            mana_lost
        };
        let yi_mana_pick = if yi_mana_path {
            yi_infer_mana_spell_slot_ex(
                yi_mana_for_infer,
                &levels,
                w_cd_spiked,
                hp_healing,
                w_on_cd,
            )
            .or_else(|| yi_wuju_e_mana_fallback_ex(yi_mana_for_infer, &levels, w_on_cd, hp_healing))
        } else {
            None
        };

        // champ_led computed above (before mana/energy hints).
        let strict_qwe = active_player_uses_strict_qwe(json);
        let is_teemo = active_player_is_teemo(json);

        // Miss Fortune: Q/W/E all `fire` in same poll → candidate list; `mf_pick_best_qwe_candidate` picks only with a clear single winner.
        let mf_r_cd_tick = active_player_is_miss_fortune(json)
            && levels[3] > 0
            && self.last_cd[3] <= MF_R_CD_PREV_READY_MAX
            && (cds[3] - self.last_cd[3]) >= MF_R_CD_DELTA_MIN;
        let teemo_r_cd_tick = is_teemo
            && levels[3] > 0
            && self.last_cd[3] <= MF_R_CD_PREV_READY_MAX
            && (cds[3] - self.last_cd[3]) >= THEMED_QWE_R_CD_DELTA_MIN;
        let mut mf_qwe_cands: Vec<(usize, f64, bool)> = Vec::new();
        let mut mf_qwe_clear_for_r = mf_r_cd_tick;
        let mut strict_qwe_cands: Vec<(usize, f64, bool)> = Vec::new();
        let mut strict_qwe_clear_for_r = false;

        for i in 0..4 {
            if levels[i] == 0 {
                self.last_cd[i] = cds[i];
                continue;
            }

            let prev = self.last_cd[i];
            let now = cds[i];

            let edge_ready_to_cd = prev <= CD_EPS && now > CD_EPS;
            let spike_generic = prev <= CD_SPIKE_PREV_MAX
                && (now - prev) >= CD_SPIKE_DELTA_MIN
                && now >= CD_SPIKE_NOW_MIN;
            let spike_qwe = i <= 2
                && prev <= QWE_SPIKE_PREV_MAX
                && (now - prev) >= QWE_SPIKE_DELTA_MIN
                && now >= QWE_SPIKE_NOW_MIN;

            let mut fire = edge_ready_to_cd || spike_generic || spike_qwe;

            if i <= 2 && levels[i] > 0 && use_mana_drop_hints && !yi_mana_path {
                let mana_min = if i == 2 {
                    QWE_MANA_DROP_MIN_E_SLOT
                } else {
                    QWE_MANA_DROP_MIN
                };
                let others_ok = if active_player_is_miss_fortune(json) {
                    other_slots_stable_for_mf_qwe(i, &self.last_cd, &cds)
                } else {
                    other_slots_stable_for_qwe(i, &self.last_cd, &cds)
                };
                let qwe_mana_hint = prev <= CD_EPS * 1.5
                    && now <= QWE_MANA_CD_NOW_MAX
                    && mana_lost >= mana_min
                    && mana_lost <= QWE_MANA_DROP_MAX
                    && others_ok;
                // MF R ~100 mana: same tick E (high mana) hint was mistaken for R.
                let mf_mana_looks_like_r = active_player_is_miss_fortune(json)
                    && mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN;
                let mut mana_hint_fire = qwe_mana_hint && !mf_mana_looks_like_r;
                // Teemo Q ~70 vs R ~75: mana-only Q hint only in the low band; overlap needs CD edge/spike.
                if is_teemo && i == 0 && mana_hint_fire && mana_lost > TEEMO_Q_MANA_HINT_MAX {
                    mana_hint_fire = edge_ready_to_cd || spike_qwe;
                }
                fire |= mana_hint_fire;
            }

            if i == 3 && levels[3] > 0 {
                let pr = self.last_cd[3];
                let nr = cds[3];
                let r_cd_jump = nr - pr;
                let r_mana_floor = if active_player_is_miss_fortune(json) {
                    MF_MISS_FORTUNE_R_MANA_DROP_MIN
                } else if is_teemo {
                    TEEMO_R_MANA_DROP_MIN
                } else {
                    R_MANA_DROP_MIN
                };
                if use_mana_drop_hints
                    && pr <= CD_EPS
                    && (self.last_mp - current_mp) >= r_mana_floor
                {
                    let block_r_for_yi_w = is_yi
                        && (w_on_cd
                            || w_cd_spiked
                            || self.last_ability_led[1].is_some_and(|t| {
                                Instant::now().duration_since(t) < YI_W_LED_DEBOUNCE
                            }));
                    let strict_r_mana_ok = !strict_qwe
                        || edge_ready_to_cd
                        || r_cd_jump >= THEMED_QWE_R_CD_DELTA_MIN
                        || (is_teemo && mana_lost >= TEEMO_R_MANA_HINT_MIN);
                    if !block_r_for_yi_w && strict_r_mana_ok {
                        fire = true;
                    }
                }
                // MF: new Events every tick; small noise at R zero `nr> eps` looked like ult → QWE candidates cleared.
                // Yi: Events update in same sample as Meditate (W); like MF, no R hint without meaningful ΔR CD.
                let r_ev_hint = if active_player_is_miss_fortune(json) {
                    r_from_events && (nr - pr) >= MF_R_CD_DELTA_MIN
                } else if is_yi {
                    r_from_events && (nr - pr) >= MF_R_CD_DELTA_MIN
                } else if strict_qwe {
                    r_from_events && r_cd_jump >= THEMED_QWE_R_CD_DELTA_MIN
                } else {
                    r_from_events
                };
                fire |= r_ev_hint;
                fire |= mf_r_cd_tick;
                fire |= teemo_r_cd_tick;
                // Clear QWE when R has real cast evidence (edge or meaningful ΔR CD).
                if strict_qwe
                    && i == 3
                    && fire
                    && (edge_ready_to_cd || r_cd_jump >= THEMED_QWE_R_CD_DELTA_MIN)
                {
                    strict_qwe_clear_for_r = true;
                }
            }

            if strict_qwe
                && i <= 2
                && fire
                && !themed_qwe_fire_ok(
                    i,
                    edge_ready_to_cd,
                    now - prev,
                    self.last_strict_qwe_led_at,
                    self.last_strict_qwe_led_slot,
                    is_teemo,
                )
            {
                fire = false;
            }

            if strict_qwe
                && i == 3
                && fire
                && !edge_ready_to_cd
                && (now - prev) < THEMED_QWE_R_CD_DELTA_MIN
            {
                let teemo_r_mana_cast = is_teemo
                    && use_mana_drop_hints
                    && mana_lost >= TEEMO_R_MANA_HINT_MIN
                    && prev <= CD_EPS;
                if !teemo_r_mana_cast {
                    fire = false;
                }
            }

            if let Some(only) = yi_mana_pick {
                let mana_fire = only == i && yi_mana_for_infer >= 4.0;
                fire = mana_fire || fire;
            }

            // MF: on ~R mana drop, E spike from API delay arrives before R; only real ready→CD edge.
            if active_player_is_miss_fortune(json)
                && i == 2
                && use_mana_drop_hints
                && !yi_mana_path
                && mana_lost >= MF_MISS_FORTUNE_R_MANA_DROP_MIN
                && !edge_ready_to_cd
            {
                fire = false;
            }

            if yi_mana_path && i == 2 {
                if w_on_cd || hp_healing || w_cd_spiked || yi_mana_pick == Some(1) {
                    if yi_mana_pick != Some(2) {
                        fire = false;
                    }
                }
            }

            if is_yi && i == 3 {
                let r_mana_ok = yi_mana_pick == Some(3) && yi_mana_for_infer >= (100.0 - 14.0);
                if !r_mana_ok {
                    fire = false;
                }
                if let Some(w_at) = self.last_ability_led[1] {
                    if Instant::now().duration_since(w_at) < YI_W_LED_DEBOUNCE {
                        fire = false;
                    }
                }
                if w_on_cd || w_cd_spiked {
                    fire = false;
                }
            }

            if fire {
                if active_player_is_miss_fortune(json) && i == 3 {
                    // Do not emit QWE winner even if R `can_emit` false (debounce + E mana hint).
                    mf_qwe_clear_for_r = true;
                }
                if active_player_is_miss_fortune(json) && i <= 2 {
                    mf_qwe_cands.push((i, now - prev, edge_ready_to_cd));
                } else if strict_qwe && i <= 2 {
                    strict_qwe_cands.push((i, now - prev, edge_ready_to_cd));
                } else {
                    let now_t = Instant::now();
                    let debounce = ability_emit_debounce(champ_led, i);
                    let can_emit = self.last_ability_led[i]
                        .map(|t| now_t.duration_since(t) >= debounce)
                        .unwrap_or(true);
                    if can_emit {
                        self.last_ability_led[i] = Some(now_t);
                        out.push(GameplayEvent::AbilityCast {
                            slot: AbilitySlot::from_index(i).unwrap(),
                            champion_led: champ_led,
                        });
                        if champions_needs_led_theme(champ_led) {
                            self.last_themed_champion_ability_led_at = Some(now_t);
                        }
                        if yi_mana_pick == Some(i) {
                            self.yi_mana_acc = 0.0;
                            self.yi_mana_acc_since = None;
                        }
                    }
                }
            }
        }

        if mf_qwe_clear_for_r {
            mf_qwe_cands.clear();
        }
        if strict_qwe_clear_for_r {
            strict_qwe_cands.clear();
        }
        let mf_qwe_same_tick_fire_count = mf_qwe_cands.len().min(255) as u8;

        let mf_qwe_winner: Option<(usize, f64, bool)> =
            if active_player_is_miss_fortune(json) && !mf_qwe_cands.is_empty() {
                mf_pick_best_qwe_candidate(
                    &mf_qwe_cands,
                    mana_lost,
                    use_mana_drop_hints && !yi_mana_path,
                )
            } else {
                None
            };

        if uncertain_ability_log_enabled()
            && active_player_is_miss_fortune(json)
            && mf_qwe_same_tick_fire_count > 1
        {
            match mf_qwe_winner {
                Some((wi, wd, we)) => {
                    let slot_ch = ['Q', 'W', 'E'][wi];
                    println!(
                        "[ABILITY-UNCERTAIN] MF: {} QWE candidates in same poll → picked={} (ΔCD={:.3}, ready→CD edge={})",
                        mf_qwe_same_tick_fire_count, slot_ch, wd, we
                    );
                }
                None => println!(
                    "[ABILITY-UNCERTAIN] MF: {} QWE candidates in same poll → no pick (tied thresholds, no default)",
                    mf_qwe_same_tick_fire_count
                ),
            }
        }

        if let Some((wi, _, _)) = mf_qwe_winner {
            let now_t = Instant::now();
            let can_emit = self.last_ability_led[wi]
                .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                .unwrap_or(true);
            if can_emit {
                self.last_ability_led[wi] = Some(now_t);
                out.push(GameplayEvent::AbilityCast {
                    slot: AbilitySlot::from_index(wi).unwrap(),
                    champion_led: ChampionLedVisual::MissFortune,
                });
                self.last_themed_champion_ability_led_at = Some(now_t);
                if yi_mana_pick == Some(wi) {
                    self.yi_mana_acc = 0.0;
                    self.yi_mana_acc_since = None;
                }
            }
        }

        let r_emitted_this_tick = out.iter().any(|e| {
            matches!(
                e,
                GameplayEvent::AbilityCast {
                    slot: AbilitySlot::R,
                    ..
                }
            )
        });
        let strict_qwe_winner: Option<(usize, f64, bool)> =
            if strict_qwe && !strict_qwe_cands.is_empty() && !r_emitted_this_tick {
                themed_pick_best_qwe_candidate(
                    &strict_qwe_cands,
                    mana_lost,
                    use_mana_drop_hints && !yi_mana_path,
                    is_teemo,
                )
            } else {
                None
            };

        if let Some((wi, _, _)) = strict_qwe_winner {
            let now_t = Instant::now();
            let debounce = ability_emit_debounce(champ_led, wi);
            let can_emit = self.last_ability_led[wi]
                .map(|t| now_t.duration_since(t) >= debounce)
                .unwrap_or(true);
            if can_emit {
                self.last_ability_led[wi] = Some(now_t);
                self.last_strict_qwe_led_at = Some(now_t);
                self.last_strict_qwe_led_slot = Some(wi);
                out.push(GameplayEvent::AbilityCast {
                    slot: AbilitySlot::from_index(wi).unwrap(),
                    champion_led: champ_led,
                });
                if champions_needs_led_theme(champ_led) {
                    self.last_themed_champion_ability_led_at = Some(now_t);
                }
            }
        }
    }

    /// Yi WujuStyle (E): toggle sometimes shows no CD/mana hint — fire when `abilities.E` JSON summary changes.
    fn detect_yi_wuju_e_fingerprint(
        &mut self,
        json: &Value,
        levels: [u64; 4],
        out: &mut Vec<GameplayEvent>,
    ) {
        if levels[2] == 0 {
            return;
        }
        if !is_master_yi_for_mana_infer(json) {
            return;
        }
        if !has_wuju_style_e(json) && !has_alpha_strike_q(json) {
            return;
        }
        let fp = json_subtree_fp(json, &["activePlayer", "abilities", "E"]);
        if fp == 0 {
            return;
        }
        if !self.yi_e_fp_initialized {
            self.last_yi_e_fingerprint = fp;
            self.yi_e_fp_initialized = true;
            return;
        }
        if fp == self.last_yi_e_fingerprint {
            return;
        }
        self.last_yi_e_fingerprint = fp;
        let now_t = Instant::now();
        let can_emit = self.last_ability_led[2]
            .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
            .unwrap_or(true);
        if !can_emit {
            return;
        }
        self.last_ability_led[2] = Some(now_t);
        let themed = champion_led_for_active(json);
        out.push(GameplayEvent::AbilityCast {
            slot: AbilitySlot::E,
            champion_led: themed,
        });
        if champions_needs_led_theme(themed) {
            self.last_themed_champion_ability_led_at = Some(now_t);
        }
    }

    /// Summoner D/F: remaining CD increase (Flash ~300 s; same spike thresholds as abilities).
    fn detect_summoner_casts(
        &mut self,
        json: &Value,
        summoner_spell_doc: Option<&Value>,
        out: &mut Vec<GameplayEvent>,
    ) {
        let cur = read_summoner_spell_cds(json, summoner_spell_doc);
        let themed = champion_led_for_active(json);

        for i in 0..2 {
            let prev = self.last_sum_cd[i];
            let now = cur[i];
            let edge_ready_to_cd = prev <= CD_EPS && now > CD_EPS;
            let spike_generic = prev <= CD_SPIKE_PREV_MAX
                && (now - prev) >= CD_SPIKE_DELTA_MIN
                && now >= CD_SPIKE_NOW_MIN;
            let fire = edge_ready_to_cd || spike_generic;
            if !fire {
                continue;
            }
            let now_t = Instant::now();
            let can_emit = self.last_summoner_led[i]
                .map(|t| now_t.duration_since(t) >= ABILITY_DEBOUNCE)
                .unwrap_or(true);
            if !can_emit {
                continue;
            }
            self.last_summoner_led[i] = Some(now_t);
            out.push(GameplayEvent::SummonerCast {
                slot: SummonerSlot::from_index(i).unwrap(),
                champion_led: themed,
            });
            if champions_needs_led_theme(themed) {
                self.last_themed_champion_ability_led_at = Some(now_t);
            }
        }
        self.last_sum_cd = cur;
    }

    /// `physicalDamageDealt*` increase; not called if API field missing or ability in same tick (caller checks).
    fn detect_basic_attack_damage(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let stats = match json
            .get("activePlayer")
            .and_then(|p| p.get("championStats"))
        {
            Some(s) => s,
            None => return,
        };
        let Some(cur) = max_physical_damage_stats(stats) else {
            return;
        };

        let prev = match self.last_physical_damage {
            None => {
                self.last_physical_damage = Some(cur);
                return;
            }
            Some(p) => p,
        };

        if cur < prev {
            self.last_physical_damage = Some(cur);
            return;
        }

        let delta = cur - prev;
        self.last_physical_damage = Some(cur);

        if delta < AA_DAMAGE_DELTA_MIN || delta > AA_DAMAGE_DELTA_MAX {
            return;
        }

        if let Some(t) = self.last_basic_attack_led {
            if t.elapsed() < AA_DEBOUNCE {
                return;
            }
        }
        self.last_basic_attack_led = Some(Instant::now());
        out.push(GameplayEvent::BasicAttack);
    }

    /// Total damage to champions (phys+magic+true) increased → sword effect.
    fn detect_champion_strike(&mut self, json: &Value, out: &mut Vec<GameplayEvent>) {
        let led = champion_led_for_active(json);
        if champions_needs_led_theme(led) {
            if let Some(t) = self.last_themed_champion_ability_led_at {
                if Instant::now().duration_since(t) < THEMED_POST_ABILITY_STRIKE_SUPPRESS {
                    return;
                }
            }
        }
        let stats = match json
            .get("activePlayer")
            .and_then(|p| p.get("championStats"))
        {
            Some(s) => s,
            None => return,
        };

        if let Some(cur) = total_damage_to_champions(stats) {
            let prev = match self.last_damage_to_champions {
                None => {
                    self.last_damage_to_champions = Some(cur);
                    return;
                }
                Some(p) => p,
            };
            if cur < prev {
                self.last_damage_to_champions = Some(cur);
                return;
            }
            let delta = cur - prev;
            self.last_damage_to_champions = Some(cur);
            if delta < STRIKE_DELTA_MIN || delta > STRIKE_DELTA_MAX {
                return;
            }
            if let Some(t) = self.last_champion_strike_led {
                if t.elapsed() < STRIKE_DEBOUNCE {
                    return;
                }
            }
            self.last_champion_strike_led = Some(Instant::now());
            out.push(GameplayEvent::ChampionStrike);
            return;
        }

        if !strike_total_dealt_env() {
            return;
        }
        let Some(cur) = total_all_damage_dealt(stats) else {
            return;
        };
        let prev = match self.last_total_damage_dealt {
            None => {
                self.last_total_damage_dealt = Some(cur);
                return;
            }
            Some(p) => p,
        };
        if cur < prev {
            self.last_total_damage_dealt = Some(cur);
            return;
        }
        let delta = cur - prev;
        self.last_total_damage_dealt = Some(cur);
        if delta < STRIKE_TOTAL_DEALT_DELTA_MIN || delta > STRIKE_DELTA_MAX {
            return;
        }
        if let Some(t) = self.last_champion_strike_led {
            if t.elapsed() < STRIKE_DEBOUNCE {
                return;
            }
        }
        self.last_champion_strike_led = Some(Instant::now());
        out.push(GameplayEvent::ChampionStrike);
    }
}

/// Recall events + R hint: scan all records with EventID > `prev_cursor`; `last_event_id` advances to global max EventID.
fn process_event_feed_for_r_and_recall(
    json: &Value,
    machine: &mut GameMachine,
    levels: &[u64; 4],
    cds: &[f64; 4],
    out: &mut Vec<GameplayEvent>,
) -> bool {
    let Some(events) = json
        .get("events")
        .and_then(|e| e.get("Events"))
        .and_then(|v| v.as_array())
    else {
        return false;
    };
    if events.is_empty() {
        return false;
    }
    let max_id = events
        .iter()
        .filter_map(|e| e.get("EventID").and_then(|v| v.as_i64()))
        .max()
        .unwrap_or(-1);
    if !machine.events_bootstrapped {
        machine.events_bootstrapped = true;
        if max_id >= 0 {
            machine.last_event_id = machine.last_event_id.max(max_id);
        }
        return false;
    }
    let prev_cursor = machine.last_event_id;
    for ev in events {
        let id = match ev.get("EventID").and_then(|v| v.as_i64()) {
            Some(i) => i,
            None => continue,
        };
        if id <= prev_cursor {
            continue;
        }
        if recall_game_event_maybe_local(ev, json) {
            machine.try_emit_recall(out);
        }
    }
    let last_id = events
        .last()
        .and_then(|e| e.get("EventID").and_then(|v| v.as_i64()))
        .unwrap_or(-1);
    let mut r_hint = false;
    if last_id > prev_cursor {
        let pr = machine.last_cd[3];
        let nr = cds[3];
        r_hint = levels[3] > 0 && pr <= CD_EPS && nr > CD_EPS;
    }
    if max_id > machine.last_event_id {
        machine.last_event_id = max_id;
    }
    r_hint
}

#[inline]
fn event_name_hints_recall_start(ev: &Value) -> bool {
    let Some(n) = ev.get("EventName").and_then(|v| v.as_str()) else {
        return false;
    };
    let l = n.to_ascii_lowercase();
    if l.contains("cancel") || l.contains("interrupt") || l.contains("stopped") {
        return false;
    }
    l.contains("recall")
        || l.contains("teleporthome")
        || l.contains("teleport_home")
        || l.contains("return_to_base")
        || l.contains("backing")
}

/// On some patches recall appears outside `EventName` only (e.g. raw name / spell id).
fn event_feed_object_hints_recall(ev: &Value) -> bool {
    if ev
        .get("EventName")
        .and_then(|v| v.as_str())
        .is_some_and(|n| {
            let l = n.to_ascii_lowercase();
            l.contains("cancel") || l.contains("interrupt")
        })
    {
        return false;
    }
    if event_name_hints_recall_start(ev) {
        return true;
    }
    let Ok(s) = serde_json::to_string(ev) else {
        return false;
    };
    let l = s.to_ascii_lowercase();
    if l.contains("recallcancel") || l.contains("cancel_recall") {
        return false;
    }
    l.contains("\"recall\"")
        || l.contains("summonertimebacktobase")
        || l.contains("timebacktobase")
        || (l.contains("teleporthome") && !l.contains("gate"))
}

fn lowercase_json_truthy_kv(hay: &str, key_lower: &str) -> bool {
    // `hay` is lowercase; camelCase keys are searched in the lowercased slice.
    if !hay.contains(key_lower) {
        return false;
    }
    hay.contains(&format!("\"{key_lower}\":true"))
        || hay.contains(&format!("\"{key_lower}\": true"))
}

/// `activePlayer` + matching `allPlayers` row — reduces catching a teammate's recall by mistake.
fn focal_player_recall_snapshot_lc(json: &Value) -> String {
    let mut parts: Vec<u8> = Vec::with_capacity(24_576);
    if let Some(ap) = json.get("activePlayer") {
        if let Ok(mut s) = serde_json::to_string(ap) {
            s.make_ascii_lowercase();
            parts.extend_from_slice(s.as_bytes());
        }
    }
    if let (Some(rows), Some(ap)) = (
        json.get("allPlayers").and_then(|p| p.as_array()),
        json.get("activePlayer"),
    ) {
        for row in rows {
            if live_player_row_matches_active(row, ap) {
                if let Ok(mut s) = serde_json::to_string(row) {
                    s.make_ascii_lowercase();
                    parts.extend_from_slice(s.as_bytes());
                }
                break;
            }
        }
    }
    String::from_utf8_lossy(&parts).into_owned()
}

fn snapshot_hints_recalling_active(lc: &str) -> bool {
    lowercase_json_truthy_kv(lc, "isrecalling")
        || lowercase_json_truthy_kv(lc, "recalling")
        || lowercase_json_truthy_kv(lc, "isbacking")
}

fn event_actor_champion_name(ev: &Value) -> Option<String> {
    for k in [
        "ChampionName",
        "championName",
        "CasterName",
        "ActorName",
        "SourceName",
    ] {
        if let Some(s) = ev.get(k).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() && t.ne("-") {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn serialized_event_maybe_has_active_aliases(ev: &Value, aliases: &[String]) -> bool {
    let Ok(s) = serde_json::to_string(ev) else {
        return false;
    };
    aliases
        .iter()
        .any(|a| !a.is_empty() && s.contains(a.as_str()))
}

fn active_aliases_for_match(json: &Value) -> Vec<String> {
    let mut raw: Vec<&str> = Vec::new();
    if let Some(ap) = json.get("activePlayer") {
        for k in ["summonerName", "riotId", "riotIdGameName"] {
            if let Some(s) = ap.get(k).and_then(|v| v.as_str()) {
                if !s.trim().is_empty() {
                    raw.push(s.trim());
                }
            }
        }
    }
    if let Some(n) = active_player_champion_name(json) {
        if !n.trim().is_empty() {
            raw.push(n.trim());
        }
    }
    let mut seen = Vec::new();
    for s in raw {
        if seen.iter().all(|existing| *existing != s) {
            seen.push(s.to_string());
            if let Some(short) = s.split_once('#').map(|x| x.0.trim()) {
                if !short.is_empty() && seen.iter().all(|e| e.as_str() != short) {
                    seen.push(short.to_string());
                }
            }
        }
    }
    seen
}

fn recall_game_event_maybe_local(ev: &Value, json: &Value) -> bool {
    if !event_feed_object_hints_recall(ev) {
        return false;
    }
    if let (Some(actor), Some(me)) = (
        event_actor_champion_name(ev),
        active_player_champion_name(json),
    ) {
        if actor.trim().eq_ignore_ascii_case(me.trim()) {
            return true;
        }
        // Localized `championName` (e.g. TR) often mismatches event name; fall back to summoner.
    }
    let aliases = active_aliases_for_match(json);
    if !aliases.is_empty() {
        if serialized_event_maybe_has_active_aliases(ev, &aliases) {
            return true;
        }
        return ev.as_object().map(|m| m.len()).unwrap_or(99) <= 5;
    }
    ev.as_object().map(|m| m.len()).unwrap_or(99) <= 8
}

fn shallow_recalling_active(json: &Value) -> bool {
    let snap_lc = focal_player_recall_snapshot_lc(json);
    if snapshot_hints_recalling_active(&snap_lc) {
        return true;
    }
    if let Some(ap) = json.get("activePlayer") {
        if subtree_has_truthy_recall_flag(ap, 0, 14) {
            return true;
        }
    }
    let Some(pl) = json.get("allPlayers").and_then(|p| p.as_array()) else {
        return false;
    };
    let Some(ap) = json.get("activePlayer") else {
        return false;
    };
    for row in pl {
        if live_player_row_matches_active(row, ap) && subtree_has_truthy_recall_flag(row, 0, 14) {
            return true;
        }
    }
    false
}

fn subtree_has_truthy_recall_flag(v: &Value, depth: u8, max_depth: u8) -> bool {
    if depth > max_depth {
        return false;
    }
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                let kl = k.to_ascii_lowercase();
                if kl.contains("recall")
                    || kl.contains("teleporthome")
                    || kl.contains("backing")
                    || kl.contains("backtobase")
                    || kl.contains("timebacktobase")
                    || kl.contains("isbacking")
                    || kl.contains("isrecalling")
                {
                    if recall_signal_truthy(child) {
                        return true;
                    }
                }
                match child {
                    Value::Object(_) | Value::Array(_) => {
                        if subtree_has_truthy_recall_flag(child, depth + 1, max_depth) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        Value::Array(a) => a
            .iter()
            .any(|x| subtree_has_truthy_recall_flag(x, depth + 1, max_depth)),
        _ => false,
    }
}

fn recall_signal_truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() => x.abs() >= 1.0,
            _ => false,
        },
        Value::String(s) => {
            let l = s.to_ascii_lowercase();
            !(l.is_empty())
                && (matches!(l.as_str(), "true" | "1" | "yes" | "casting" | "channeling")
                    || l.contains("recall"))
        }
        _ => false,
    }
}

/// Auto-attack hint: Riot sometimes fills only one field; use the largest value if present.
fn max_physical_damage_stats(stats: &Value) -> Option<f64> {
    let mut best: Option<f64> = None;
    for k in AA_DAMAGE_STAT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                best = Some(best.map(|b| b.max(n)).unwrap_or(n));
            }
        }
    }
    best
}

const CHAMPION_STRIKE_STAT_KEYS: [&str; 3] = [
    "physicalDamageDealtToChampions",
    "magicDamageDealtToChampions",
    "trueDamageDealtToChampions",
];

fn total_damage_to_champions(stats: &Value) -> Option<f64> {
    if let Some(n) = stats
        .get("totalDamageDealtToChampions")
        .and_then(json_as_f64)
    {
        if n.is_finite() && n >= 0.0 {
            return Some(n);
        }
    }
    let mut sum = 0.0f64;
    let mut any = false;
    for k in CHAMPION_STRIKE_STAT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    if any {
        return Some(sum);
    }
    scan_dealt_to_champions_sum(stats)
}

fn scan_dealt_to_champions_sum(stats: &Value) -> Option<f64> {
    let obj = stats.as_object()?;
    let mut sum = 0.0f64;
    let mut any = false;
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if !kl.contains("champion") || !kl.contains("damage") || !kl.contains("dealt") {
            continue;
        }
        if let Some(n) = json_as_f64(v) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    any.then_some(sum)
}

const ALL_DEALT_KEYS: [&str; 3] = ["physicalDamageDealt", "magicDamageDealt", "trueDamageDealt"];

fn total_all_damage_dealt(stats: &Value) -> Option<f64> {
    let mut sum = 0.0f64;
    let mut any = false;
    for k in ALL_DEALT_KEYS {
        if let Some(n) = stats.get(k).and_then(json_as_f64) {
            if n.is_finite() && n >= 0.0 {
                sum += n;
                any = true;
            }
        }
    }
    any.then_some(sum)
}

fn strike_total_dealt_env() -> bool {
    std::env::var("ULTI_LIGHT_STRIKE_TOTAL_DEALT")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn read_hp_mp_pct(json: &Value) -> (u8, u8, f64) {
    let stats = &json["activePlayer"]["championStats"];
    let current_hp = stats["currentHealth"].as_f64().unwrap_or(0.0);
    let max_hp = stats["maxHealth"].as_f64().unwrap_or(1.0);
    let hp_pct = ((current_hp / max_hp) * 100.0).clamp(0.0, 100.0) as u8;

    let current_mp = stats["resourceValue"].as_f64().unwrap_or(0.0);
    let max_mp = stats["resourceMax"].as_f64().unwrap_or(1.0);
    let mp_pct = if max_mp > 0.0 {
        ((current_mp / max_mp) * 100.0).clamp(0.0, 100.0) as u8
    } else {
        100
    };

    (hp_pct, mp_pct, current_mp)
}

fn summoner_extra_http_enabled() -> bool {
    !std::env::var("ULTI_LIGHT_SUMMONER_HTTP")
        .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
}

/// Query name for Live Client `playersummonerspells` (`riotId` / `game#tag` if `summonerName` mismatches).
fn active_player_summoner_query_name(json: &Value) -> Option<String> {
    let ap = json.get("activePlayer")?;
    if let Some(s) = ap.get("summonerName").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(s) = ap.get("riotId").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let game = ap
        .get("riotIdGameName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tag = ap
        .get("riotIdTagLine")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (game, tag) {
        (Some(g), Some(t)) => Some(format!("{g}#{t}")),
        (Some(g), None) => Some(g.to_string()),
        _ => None,
    }
}

async fn fetch_playersummonerspells(client: &reqwest::Client, game: &Value) -> Option<Value> {
    if !summoner_extra_http_enabled() {
        return None;
    }
    let name = active_player_summoner_query_name(game)?;
    let mut u = url::Url::parse(PLAYER_SUMMONER_SPELLS).ok()?;
    u.query_pairs_mut()
        .append_pair("summonerName", name.as_str());
    let resp = client.get(u.as_str()).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

#[inline]
fn normalize_summoner_cooldown(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    let x = if raw > 650.0 && raw <= 720_000.0 {
        raw / 1000.0
    } else {
        raw
    };
    x.clamp(0.0, 600.0)
}

#[inline]
fn spell_cd_from_value(spell: &Value) -> f64 {
    normalize_summoner_cooldown(ability_cooldown(spell))
}

fn merge_max_summoner_cds(acc: &mut [f64; 2], b: &[f64; 2]) {
    for i in 0..2 {
        acc[i] = acc[i].max(b[i]);
    }
}

/// Single node: `[spell, spell]`, `summonerSpells`, `summonerSpellOne`/`Two`, etc.
fn summoner_cds_from_container(container: &Value) -> [f64; 2] {
    let mut out = [0.0f64; 2];

    if let Some(arr) = container.as_array() {
        for (i, spell) in arr.iter().take(2).enumerate() {
            out[i] = spell_cd_from_value(spell);
        }
        return out;
    }

    let Value::Object(_) = container else {
        return out;
    };

    if let Some(arr) = container.get("summonerSpells").and_then(|v| v.as_array()) {
        for (i, spell) in arr.iter().take(2).enumerate() {
            out[i] = spell_cd_from_value(spell);
        }
        if out.iter().any(|&x| x > 0.0) {
            return out;
        }
    }

    if let Some(obj) = container.get("summonerSpells").and_then(|v| v.as_object()) {
        let slot_keys = [
            (
                0usize,
                [
                    "summonerSpellOne",
                    "SummonerSpellOne",
                    "spell1",
                    "spellOne",
                    "spellOneCast",
                ],
            ),
            (
                1usize,
                [
                    "summonerSpellTwo",
                    "SummonerSpellTwo",
                    "spell2",
                    "spellTwo",
                    "spellTwoCast",
                ],
            ),
        ];
        for (i, keys) in slot_keys {
            for k in keys {
                if let Some(sp) = obj.get(k) {
                    out[i] = spell_cd_from_value(sp);
                    break;
                }
            }
        }
        if out.iter().any(|&x| x > 0.0) {
            return out;
        }
    }

    let direct = [
        (
            0usize,
            &["summonerSpellOne", "SummonerSpell1", "summonerSpell1"][..],
        ),
        (
            1usize,
            &["summonerSpellTwo", "SummonerSpell2", "summonerSpell2"][..],
        ),
    ];
    for (i, keys) in direct {
        for k in keys {
            if let Some(sp) = container.get(k) {
                out[i] = spell_cd_from_value(sp);
                break;
            }
        }
    }

    out
}

/// `playersummonerspells` response: if layout unknown, first two child objects whose key contains `summoner`/`spell`.
fn summoner_cds_from_endpoint_doc(doc: &Value) -> [f64; 2] {
    let base = summoner_cds_from_container(doc);
    if base.iter().any(|&x| x > 0.0) {
        return base;
    }
    let Value::Object(map) = doc else {
        return base;
    };
    let mut keys: Vec<String> = map
        .keys()
        .filter(|k| {
            let l = k.to_ascii_lowercase();
            l.contains("summoner") || l.contains("spell")
        })
        .cloned()
        .collect();
    keys.sort();
    let mut cds: Vec<f64> = Vec::new();
    for k in keys {
        if cds.len() >= 2 {
            break;
        }
        if let Some(v) = map.get(&k) {
            cds.push(spell_cd_from_value(v));
        }
    }
    match cds.len() {
        2 => [cds[0], cds[1]],
        1 => [cds[0], 0.0],
        _ => base,
    }
}

/// First summoner = **D**, second = **F**; sources merged (`max` per slot).
fn read_summoner_spell_cds(json: &Value, summoner_endpoint: Option<&Value>) -> [f64; 2] {
    let mut out = [0.0f64; 2];

    if let Some(ap) = json.get("activePlayer") {
        merge_max_summoner_cds(&mut out, &summoner_cds_from_container(ap));
    }

    if let (Some(rows), Some(ap)) = (
        json.get("allPlayers").and_then(|p| p.as_array()),
        json.get("activePlayer"),
    ) {
        for row in rows {
            if live_player_row_matches_active(row, ap) {
                merge_max_summoner_cds(&mut out, &summoner_cds_from_container(row));
                break;
            }
        }
    }

    if let Some(doc) = summoner_endpoint {
        merge_max_summoner_cds(&mut out, &summoner_cds_from_endpoint_doc(doc));
    }

    out
}

fn read_ability_levels_cds(json: &Value) -> ([u64; 4], [f64; 4]) {
    let mut levels = [0u64; 4];
    let mut cds = [0.0f64; 4];
    for i in 0..4 {
        if let Some(ab) = ability_ref(json, ABILITY_KEYS[i]) {
            levels[i] = ability_level(ab);
            cds[i] = ability_cooldown(ab);
        }
    }
    (levels, cds)
}

fn push_hp_mana_threshold_events(
    machine: &mut GameMachine,
    hp_pct: u8,
    mp_pct: u8,
    out: &mut Vec<GameplayEvent>,
) {
    let low_hp = low_hp_pct();
    let low_mana = low_mana_pct();
    let hp_recover = low_hp.saturating_add(5);
    let mana_recover = low_mana.saturating_add(5);

    if hp_pct == 0 && !machine.dead {
        machine.dead = true;
        out.push(GameplayEvent::Died);
    } else if hp_pct > 0 && machine.dead {
        machine.dead = false;
    }

    if hp_pct <= low_hp && !machine.hp_low {
        machine.hp_low = true;
        out.push(GameplayEvent::HpLow { pct: hp_pct });
    } else if hp_pct > hp_recover && machine.hp_low {
        machine.hp_low = false;
        out.push(GameplayEvent::HpRecovered { pct: hp_pct });
    }

    if mp_pct <= low_mana && !machine.mana_low {
        machine.mana_low = true;
        out.push(GameplayEvent::ManaLow { pct: mp_pct });
    } else if mp_pct > mana_recover && machine.mana_low {
        machine.mana_low = false;
        out.push(GameplayEvent::ManaRecovered { pct: mp_pct });
    }
}

fn json_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_i64().map(|i| i as f64))
        .or_else(|| v.as_u64().map(|u| u as f64))
}

fn ability_ref<'a>(json: &'a Value, slot: &str) -> Option<&'a Value> {
    let m = json.get("activePlayer")?.get("abilities")?.as_object()?;
    m.get(slot).or_else(|| m.get(&slot.to_ascii_lowercase()))
}

fn ability_level(ab: &Value) -> u64 {
    if let Some(u) = ab.get("abilityLevel").and_then(|v| v.as_u64()) {
        return u;
    }
    ab.get("abilityLevel")
        .and_then(json_as_f64)
        .map(|x| x.round().clamp(0.0, 6.0) as u64)
        .unwrap_or(0)
}

/// Most reliable large value for **remaining time** across all possible CD fields.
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
                    if k2l.contains("cool") || k2l.contains("remain") || k2l.contains("timer") {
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

fn low_hp_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_HP_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(30)
}

fn low_mana_pct() -> u8 {
    std::env::var("ULTI_LIGHT_LOW_MANA_PCT")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 100)
        .unwrap_or(25)
}

fn poll_ms() -> u64 {
    std::env::var("ULTI_LIGHT_GAME_POLL_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| (8..=250).contains(&n))
        .unwrap_or(50)
}

fn game_poll_hold_during_ability_led_enabled() -> bool {
    !matches!(
        std::env::var("ULTI_LIGHT_GAME_POLL_HOLD_OFF")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(|s| {
                s.eq_ignore_ascii_case("1")
                    | s.eq_ignore_ascii_case("true")
                    | s.eq_ignore_ascii_case("yes")
                    | s.eq_ignore_ascii_case("on")
            }),
        Some(true)
    )
}

/// LED duration matching ability line sent on serial (must match `esp32c3-neopixel`).
#[must_use]
pub fn ability_serial_led_hold(line: &str) -> Option<Duration> {
    let s = line.trim();
    if s.len() == 3 {
        let b = s.as_bytes();
        let prefix0 = b[0].to_ascii_uppercase();
        let prefix1 = b[1].to_ascii_uppercase();
        let slot = b[2].to_ascii_uppercase();
        if prefix0 == b'Z' && prefix1 == b'D' {
            return match slot {
                b'Q' => Some(Duration::from_millis(450)),
                b'W' => Some(Duration::from_millis(2600)),
                b'E' => Some(Duration::from_millis(400)),
                b'R' => Some(Duration::from_millis(2100)),
                _ => None,
            };
        }
        if prefix0 == b'T' && prefix1 == b'M' {
            return match slot {
                b'Q' => Some(Duration::from_millis(550)),
                b'W' => Some(Duration::from_millis(3600)),
                b'E' => Some(Duration::from_millis(1100)),
                b'R' => Some(Duration::from_millis(1900)),
                _ => None,
            };
        }
        if prefix0 == b'N' && prefix1 == b'V' {
            return match slot {
                b'Q' => Some(Duration::from_millis(550)),
                b'W' => Some(Duration::from_millis(3100)),
                b'E' => Some(Duration::from_millis(500)),
                b'R' => Some(Duration::from_millis(4900)),
                _ => None,
            };
        }
        return match slot {
            b'Q' => Some(Duration::from_millis(400)),
            b'W' => Some(Duration::from_millis(3600)),
            b'E' => Some(Duration::from_millis(450)),
            b'R' => Some(Duration::from_millis(4600)),
            _ => None,
        };
    }
    if s.len() == 2 {
        let b = s.as_bytes();
        let prefix = b[0].to_ascii_uppercase();
        let slot = b[1].to_ascii_uppercase();
        match prefix {
            b'Y' => {
                return match slot {
                    // run_yi_alpha_strike: 4 hits × 125 ms ≈ 500 ms + margin
                    b'Q' => Some(Duration::from_millis(600)),
                    // YI_W_MEDITATE_MS (4000) + margin
                    b'W' => Some(Duration::from_millis(4100)),
                    // YI_E_WUJU_MS (5000) + margin
                    b'E' => Some(Duration::from_millis(5100)),
                    // YI_R_HIGHLANDER_MS (7000) + margin
                    b'R' => Some(Duration::from_millis(7100)),
                    _ => None,
                };
            }
            b'S' => {
                return match slot {
                    // SHACO_Q_DECEIVE_MS (3500) — invisibility duration + margin
                    b'Q' => Some(Duration::from_millis(3600)),
                    // SHACO_W_JACK_MS (1100) — box deploy animation + margin
                    b'W' => Some(Duration::from_millis(1200)),
                    // SHACO_E_POISON_MS (2500) — poison slow duration + margin
                    b'E' => Some(Duration::from_millis(2600)),
                    // SHACO_R_CLONE_MS (18000) — clone lifetime + margin
                    b'R' => Some(Duration::from_millis(18100)),
                    _ => None,
                };
            }
            // Lux: Light Binding ~1.5 sn, Prismatic Barrier ~3 sn, Lucent Singularity ~5 sn, Final Spark ~1 sn.
            b'L' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(1600)),
                    b'W' => Some(Duration::from_millis(3100)),
                    b'E' => Some(Duration::from_millis(5100)),
                    b'R' => Some(Duration::from_millis(1100)),
                    _ => None,
                };
            }
            // Jinx: Switcheroo burst ~0.8 sn, Zap ~0.6 sn, Chompers ~1.5 sn, Death Rocket ~2 sn.
            b'J' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(900)),
                    b'W' => Some(Duration::from_millis(700)),
                    b'E' => Some(Duration::from_millis(1600)),
                    b'R' => Some(Duration::from_millis(2200)),
                    _ => None,
                };
            }
            // Ahri: Orb ~1.2 sn, Fox-Fire ~3 sn, Charm ~1.5 sn, Spirit Rush ~7 sn.
            b'H' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(1300)),
                    b'W' => Some(Duration::from_millis(3100)),
                    b'E' => Some(Duration::from_millis(1600)),
                    b'R' => Some(Duration::from_millis(7100)),
                    _ => None,
                };
            }
            // Ezreal: Mystic Shot ~0.5 sn, Essence Flux mark ~3.5 sn, Arcane Shift ~0.4 sn, Trueshot ~1.5 sn.
            b'X' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(600)),
                    b'W' => Some(Duration::from_millis(3600)),
                    b'E' => Some(Duration::from_millis(500)),
                    b'R' => Some(Duration::from_millis(1600)),
                    _ => None,
                };
            }
            // Thresh: Hook ~1.75 sn, Lantern ~6 sn, Flay ~1 sn, The Box ~4 sn.
            b'T' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(1850)),
                    b'W' => Some(Duration::from_millis(6100)),
                    b'E' => Some(Duration::from_millis(1100)),
                    b'R' => Some(Duration::from_millis(4100)),
                    _ => None,
                };
            }
            // Yasuo: Steel Tempest ~0.35 sn, Wind Wall ~2.5 sn, Sweep ~0.4 sn, Last Breath ~1.8 sn.
            b'A' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(400)),
                    b'W' => Some(Duration::from_millis(2600)),
                    b'E' => Some(Duration::from_millis(450)),
                    b'R' => Some(Duration::from_millis(1900)),
                    _ => None,
                };
            }
            // Shared hold durations for themed-effect champions:
            //   themed Q ≈ 280 ms, W ≈ 3500 ms, E ≈ 350 ms, R ≈ 4500 ms (+ margin)
            // Annie, Brand, Veigar, Ashe, Caitlyn, Vayne, Diana, Morgana, Sona, Janna, Lulu,
            // Zed, Garen, Darius, Jhin, Warwick, Karma
            b'N' | b'O' | b'G' | b'F' | b'K' | b'V' | b'M' | b'P' | b'U' | b'I' | b'Z' | b'B'
            | b'C' | b'D' | b'R' | b'W' => {
                return match slot {
                    b'Q' => Some(Duration::from_millis(400)),
                    b'W' => Some(Duration::from_millis(3600)),
                    b'E' => Some(Duration::from_millis(450)),
                    b'R' => Some(Duration::from_millis(4600)),
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    if s.len() == 1 {
        return match s.as_bytes()[0].to_ascii_uppercase() {
            // MF Q (run_mf_double_up): 2 hits × 85 ms ≈ 170 ms + margin
            b'Q' => Some(Duration::from_millis(220)),
            // MF W (run_blip): short flash
            b'W' => Some(Duration::from_millis(120)),
            // MF_E_RAIN_MS + margin
            b'E' => Some(Duration::from_millis(2100)),
            // MF_R_RAIN_MS + margin
            b'R' => Some(Duration::from_millis(3100)),
            _ => None,
        };
    }
    None
}

/// Extend 2999 polling for LED ability duration (`hold_until` = latest end time).
pub fn game_poll_extend_hold(hold_until: &Arc<Mutex<Option<Instant>>>, hold: Duration) {
    let end = Instant::now() + hold;
    let mut g = hold_until.lock().unwrap();
    *g = Some(match *g {
        Some(t) if t > end => t,
        _ => end,
    });
}

/// True while a themed ability LED hold is still active (suppress AA blips on serial).
pub fn game_poll_hold_active(h: &Arc<Mutex<Option<Instant>>>) -> bool {
    game_poll_hold_remaining_or_clear(h).is_some()
}

fn game_poll_hold_remaining_or_clear(h: &Arc<Mutex<Option<Instant>>>) -> Option<Duration> {
    let mut g = h.lock().unwrap();
    let u = (*g)?;
    let now = Instant::now();
    if now >= u {
        *g = None;
        return None;
    }
    Some(u.duration_since(now))
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .pool_max_idle_per_host(1)
        .build()
}

pub fn spawn_gameplay_event_feed(
    ability_led_hold_until: Arc<Mutex<Option<Instant>>>,
) -> mpsc::Receiver<GameplayEvent> {
    let (tx, rx) = mpsc::channel(256);
    let hold_enabled = game_poll_hold_during_ability_led_enabled();
    tokio::spawn(async move {
        let Ok(client) = http_client() else {
            return;
        };
        let mut machine = GameMachine::default();
        let mut interval = tokio::time::interval(Duration::from_millis(poll_ms()));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;

            if hold_enabled {
                while let Some(rem) = game_poll_hold_remaining_or_clear(&ability_led_hold_until) {
                    tokio::time::sleep(rem.min(Duration::from_millis(100))).await;
                }
            }

            let resp = client.get(ALL_GAME_DATA).send().await;
            let json = match resp {
                Ok(r) if r.status().is_success() => match r.json::<Value>().await {
                    Ok(v) => Some(v),
                    Err(_) => None,
                },
                _ => None,
            };

            let Some(ref doc) = json else {
                machine.reset();
                continue;
            };

            let sum_doc = fetch_playersummonerspells(&client, doc).await;
            let events = machine.update(doc, sum_doc.as_ref());
            for ev in events {
                if tx.send(ev).await.is_err() {
                    return;
                }
            }
        }
    });
    rx
}
