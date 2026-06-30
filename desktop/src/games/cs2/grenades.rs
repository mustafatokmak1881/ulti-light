//! Detect grenade throws from `player.weapons` inventory deltas.

use std::collections::HashMap;

use serde_json::Value;

use super::Cs2Event;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GrenadeKind {
    Smoke,
    Flash,
    He,
}

impl GrenadeKind {
    fn from_weapon(name: &str) -> Option<Self> {
        match name {
            "weapon_smokegrenade" => Some(Self::Smoke),
            "weapon_flashbang" => Some(Self::Flash),
            "weapon_hegrenade" => Some(Self::He),
            _ => None,
        }
    }

    fn to_event(self) -> Cs2Event {
        match self {
            Self::Smoke => Cs2Event::SmokeThrown,
            Self::Flash => Cs2Event::FlashThrown,
            Self::He => Cs2Event::HeGrenadeThrown,
        }
    }
}

#[derive(Debug, Default)]
pub struct GrenadeTracker {
    ready: bool,
    counts: HashMap<GrenadeKind, u32>,
}

impl GrenadeTracker {
    pub fn ingest(&mut self, root: &Value) -> Vec<Cs2Event> {
        let current = count_grenades(root);
        if !self.ready {
            self.ready = true;
            self.counts = current;
            return Vec::new();
        }

        let mut out = Vec::new();
        for kind in [GrenadeKind::Smoke, GrenadeKind::Flash, GrenadeKind::He] {
            let prev = self.counts.get(&kind).copied().unwrap_or(0);
            let now = current.get(&kind).copied().unwrap_or(0);
            if now < prev {
                for _ in 0..(prev - now).min(2) {
                    out.push(kind.to_event());
                }
            }
        }
        self.counts = current;
        out
    }
}

fn count_grenades(root: &Value) -> HashMap<GrenadeKind, u32> {
    let mut map = HashMap::new();
    let Some(weapons) = root
        .get("player")
        .and_then(|p| p.get("weapons"))
        .and_then(|w| w.as_object())
    else {
        return map;
    };
    for weapon in weapons.values() {
        let Some(name) = weapon.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        if let Some(kind) = GrenadeKind::from_weapon(name) {
            *map.entry(kind).or_insert(0) += 1;
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_smoke_throw() {
        let mut t = GrenadeTracker::default();
        let armed = json!({
            "player": { "weapons": {
                "weapon_1": { "name": "weapon_smokegrenade", "state": "holstered" },
                "weapon_2": { "name": "weapon_ak47", "state": "active" }
            }}
        });
        assert!(t.ingest(&armed).is_empty());

        let thrown = json!({
            "player": { "weapons": {
                "weapon_2": { "name": "weapon_ak47", "state": "active" }
            }}
        });
        let ev = t.ingest(&thrown);
        assert!(ev.iter().any(|e| matches!(e, Cs2Event::SmokeThrown)));
    }

    #[test]
    fn detects_he_throw() {
        let mut t = GrenadeTracker::default();
        t.ingest(&json!({
            "player": { "weapons": {
                "weapon_0": { "name": "weapon_hegrenade", "state": "active" }
            }}
        }));
        let ev = t.ingest(&json!({ "player": { "weapons": {} } }));
        assert!(ev.iter().any(|e| matches!(e, Cs2Event::HeGrenadeThrown)));
    }
}
