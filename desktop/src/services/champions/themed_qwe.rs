//! Strict Q/W/E inference for hand-tuned champions whose API CD/mana signals cascade
//! across polls (Teemo, Anivia).

use std::time::{Duration, Instant};

use serde_json::Value;

use super::anivia::active_player_is_anivia;
use super::miss_fortune::mf_qwe_strictly_prefers;
use super::teemo::active_player_is_teemo;

/// R: ignore event/mana noise unless ΔCD is at least this.
pub const THEMED_QWE_R_CD_DELTA_MIN: f64 = 1.5;
/// Teemo E toggle: ignore tiny CD jitter unless spike is this large.
pub const THEMED_QWE_E_CD_SPIKE_MIN: f64 = 0.32;
/// After a Q/W/E LED, block weak CD spikes on *other* slots (API lag across polls).
pub const THEMED_QWE_POST_EMIT_SUPPRESS: Duration = Duration::from_millis(320);
/// Within post-emit window, only accept spikes at least this large on other slots.
pub const THEMED_QWE_STRONG_DELTA_MIN: f64 = 0.30;
/// Fallback pick when MF-style tie logic returns none but ΔCD gap is clear.
const THEMED_QWE_FALLBACK_GAP: f64 = 0.10;

pub fn active_player_uses_strict_qwe(json: &Value) -> bool {
    active_player_is_teemo(json) || active_player_is_anivia(json)
}

#[must_use]
pub fn themed_qwe_hint_costs(is_teemo: bool) -> [f64; 3] {
    if is_teemo {
        [70.0, 40.0, 0.0]
    } else {
        [85.0, 70.0, 50.0]
    }
}

/// Pick a single Q/W/E winner from CD + optional mana evidence.
pub fn themed_pick_best_qwe_candidate(
    cands: &[(usize, f64, bool)],
    mana_lost: f64,
    use_mana_for_tie: bool,
    is_teemo: bool,
) -> Option<(usize, f64, bool)> {
    if cands.is_empty() {
        return None;
    }
    let costs = themed_qwe_hint_costs(is_teemo);
    if let Some(w) = themed_pick_with_costs(cands, mana_lost, use_mana_for_tie, &costs) {
        return Some(w);
    }
    // Last resort: largest ΔCD if clearly ahead of runner-up.
    let mut sorted = cands.to_vec();
    sorted.sort_by(|a, b| {
        b.1
            .partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    if sorted[0].1 > sorted[1].1 + THEMED_QWE_FALLBACK_GAP {
        return Some(sorted[0]);
    }
    None
}

fn themed_pick_with_costs(
    cands: &[(usize, f64, bool)],
    mana_lost: f64,
    use_mana_for_tie: bool,
    costs: &[f64; 3],
) -> Option<(usize, f64, bool)> {
    if cands.is_empty() {
        return None;
    }
    const UNIQUE_MAX_GAP: f64 = 0.02;
    let edged: Vec<(usize, f64, bool)> = cands.iter().filter(|c| c.2).copied().collect();
    let pool: &[(usize, f64, bool)] = if !edged.is_empty() {
        edged.as_slice()
    } else {
        cands
    };
    if pool.len() == 1 {
        return Some(pool[0]);
    }
    let undominated: Vec<(usize, f64, bool)> = pool
        .iter()
        .copied()
        .filter(|&c| {
            !pool.iter().any(|&o| {
                o != c && mf_qwe_strictly_prefers(o, c, mana_lost, use_mana_for_tie, costs)
            })
        })
        .collect();
    if undominated.len() == 1 {
        return Some(undominated[0]);
    }
    let edge_only: Vec<(usize, f64, bool)> = undominated.iter().filter(|c| c.2).copied().collect();
    if edge_only.len() == 1 {
        return Some(edge_only[0]);
    }
    let mut sorted = undominated;
    sorted.sort_by(|a, b| {
        b.1
            .partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    if sorted.len() >= 2 && sorted[0].1 > sorted[1].1 + UNIQUE_MAX_GAP {
        return Some(sorted[0]);
    }
    None
}

/// Gate Q/W/E `fire` for strict champions — blocks cascade noise on other slots after a recent QWE LED.
pub fn themed_qwe_fire_ok(
    slot_index: usize,
    edge_ready_to_cd: bool,
    cd_delta: f64,
    last_qwe_led_at: Option<Instant>,
    last_qwe_led_slot: Option<usize>,
    is_teemo: bool,
) -> bool {
    if is_teemo
        && slot_index == 2
        && !edge_ready_to_cd
        && cd_delta < THEMED_QWE_E_CD_SPIKE_MIN
    {
        return false;
    }
    if let (Some(t), Some(last_slot)) = (last_qwe_led_at, last_qwe_led_slot) {
        if slot_index != last_slot
            && Instant::now().duration_since(t) < THEMED_QWE_POST_EMIT_SUPPRESS
            && !edge_ready_to_cd
            && cd_delta < THEMED_QWE_STRONG_DELTA_MIN
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_single_candidate() {
        let c = [(1, 0.5, true)];
        assert_eq!(
            themed_pick_best_qwe_candidate(&c, 40.0, true, true),
            Some((1, 0.5, true))
        );
    }

    #[test]
    fn post_emit_blocks_other_slot_only() {
        let t = Instant::now();
        assert!(!themed_qwe_fire_ok(
            1,
            false,
            0.15,
            Some(t),
            Some(0),
            true
        ));
        assert!(themed_qwe_fire_ok(
            0,
            false,
            0.15,
            Some(t),
            Some(0),
            true
        ));
    }
}
