//! Detect weapon fire from GSI `player.weapons` ammo_clip deltas.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FireDetection {
    pub weapon: String,
    pub shots: u8,
    pub prev_clip: u32,
    pub new_clip: u32,
}

#[derive(Debug, Default)]
pub struct AmmoTracker {
    last_weapon: Option<String>,
    last_clip: Option<u32>,
}

impl AmmoTracker {
    pub fn ingest(&mut self, root: &Value) -> Option<FireDetection> {
        let (weapon, clip) = active_weapon_clip(root)?;

        if self.last_weapon.as_ref() != Some(&weapon) {
            self.last_weapon = Some(weapon);
            self.last_clip = Some(clip);
            return None;
        }

        let prev = self.last_clip?;
        self.last_clip = Some(clip);

        if clip < prev {
            let shots = (prev - clip).min(8) as u8;
            if shots > 0 {
                return Some(FireDetection {
                    weapon,
                    shots,
                    prev_clip: prev,
                    new_clip: clip,
                });
            }
        }
        None
    }
}

fn active_weapon_clip(root: &Value) -> Option<(String, u32)> {
    let weapons = root
        .get("player")?
        .get("weapons")?
        .as_object()?;

    for weapon in weapons.values() {
        if weapon.get("state").and_then(json_str) != Some("active") {
            continue;
        }
        let name = weapon.get("name").and_then(json_str)?.to_string();
        let clip = weapon.get("ammo_clip").and_then(json_u32)?;
        return Some((name, clip));
    }
    None
}

fn json_str(v: &Value) -> Option<&str> {
    v.as_str()
}

fn json_u32(v: &Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(n) = v.as_i64() {
        return u32::try_from(n).ok();
    }
    v.as_str().and_then(|s| s.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_single_shot() {
        let mut t = AmmoTracker::default();
        let first = json!({
            "player": { "weapons": { "weapon_0": {
                "name": "weapon_ak47", "state": "active", "ammo_clip": 30
            }}}
        });
        assert_eq!(t.ingest(&first), None);

        let fired = json!({
            "player": { "weapons": { "weapon_0": {
                "name": "weapon_ak47", "state": "active", "ammo_clip": 29
            }}}
        });
        let det = t.ingest(&fired).expect("fire");
        assert_eq!(det.shots, 1);
        assert_eq!(det.prev_clip, 30);
        assert_eq!(det.new_clip, 29);
    }

    #[test]
    fn ignores_reload() {
        let mut t = AmmoTracker::default();
        let loaded = json!({
            "player": { "weapons": { "weapon_0": {
                "name": "weapon_ak47", "state": "active", "ammo_clip": 5
            }}}
        });
        t.ingest(&loaded);
        let reloaded = json!({
            "player": { "weapons": { "weapon_0": {
                "name": "weapon_ak47", "state": "active", "ammo_clip": 30
            }}}
        });
        assert_eq!(t.ingest(&reloaded), None);
    }
}
