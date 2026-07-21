//! Shared neighbor-slot spike checks for Q/W/E mana hints (all champions).
use super::common::OTHER_SLOT_CD_STABLE_EPS;

#[inline]
pub fn slot_cd_not_spiking(i: usize, last_cd: &[f64; 4], cds: &[f64; 4], eps: f64) -> bool {
    cds[i] <= last_cd[i] + eps
}

/// Swiftplay etc.: all leveled abilities read CD zero — fall back to mana path (Yi).
pub fn abilities_cds_unreliable(levels: &[u64; 4], cds: &[f64; 4]) -> bool {
    let mut any_leveled = false;
    for i in 0..4 {
        if levels[i] == 0 {
            continue;
        }
        any_leveled = true;
        if cds[i] > 0.02 {
            return false;
        }
    }
    any_leveled
}

pub fn other_slots_stable_for_qwe(slot: usize, last_cd: &[f64; 4], cds: &[f64; 4]) -> bool {
    let eps = OTHER_SLOT_CD_STABLE_EPS;
    match slot {
        0 => {
            slot_cd_not_spiking(1, last_cd, cds, eps)
                && slot_cd_not_spiking(2, last_cd, cds, eps)
                && slot_cd_not_spiking(3, last_cd, cds, eps)
        }
        1 => {
            slot_cd_not_spiking(0, last_cd, cds, eps)
                && slot_cd_not_spiking(2, last_cd, cds, eps)
                && slot_cd_not_spiking(3, last_cd, cds, eps)
        }
        2 => {
            slot_cd_not_spiking(0, last_cd, cds, eps)
                && slot_cd_not_spiking(1, last_cd, cds, eps)
                && slot_cd_not_spiking(3, last_cd, cds, eps)
        }
        _ => false,
    }
}
