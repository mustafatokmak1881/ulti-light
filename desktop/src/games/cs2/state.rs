//! Derive CS2 gameplay events from consecutive GSI payloads.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::ammo::AmmoTracker;
use super::grenades::GrenadeTracker;
use super::Cs2Event;

const HURT_DEBOUNCE: Duration = Duration::from_millis(280);
const SMOKE_ENTER: u32 = 12;
const SMOKE_EXIT: u32 = 6;
const SMOKE_UPDATE_DELTA: u32 = 6;
const FLASH_ENTER: u32 = 12;
const FLASH_EXIT: u32 = 6;
const FLASH_UPDATE_DELTA: u32 = 6;
const BOMB_COUNTDOWN_DELTA: u8 = 1;

/// GSI `smoked` is often mid-range in smoke — curve up so LEDs match washed in-game screen.
fn smoke_wire_level(gsi: u32) -> u8 {
    let v = gsi.min(255) as u16;
    let gap = 255 - v;
    (255 - gap * gap / 255) as u8
}

/// Same curve as smoke — flash overlay tracks `flashed` 0–255 when you are blinded.
fn flash_wire_level(gsi: u32) -> u8 {
    smoke_wire_level(gsi)
}

#[derive(Debug, Default)]
pub struct GsiTracker {
    ammo: AmmoTracker,
    grenades: GrenadeTracker,
    player: PlayerTracker,
}

#[derive(Debug, Default)]
struct PlayerTracker {
    ready: bool,
    health: Option<u32>,
    kills: Option<u32>,
    deaths: Option<u32>,
    assists: Option<u32>,
    headshots: Option<u32>,
    damage: Option<u32>,
    team: Option<String>,
    round_phase: Option<String>,
    bomb_state: Option<String>,
    bomb_secs: Option<u8>,
    smoked: Option<u32>,
    flashed: Option<u32>,
    in_smoke_overlay: bool,
    in_flash_overlay: bool,
    in_bomb_ticker: bool,
    last_hurt: Option<Instant>,
}

impl GsiTracker {
    pub fn ingest(&mut self, root: &Value) -> Vec<Cs2Event> {
        let mut out = Vec::new();

        if let Some(det) = self.ammo.ingest(root) {
            out.push(Cs2Event::WeaponFired {
                shots: det.shots,
                weapon: det.weapon,
                prev_clip: det.prev_clip,
                new_clip: det.new_clip,
            });
        }

        out.extend(self.player.ingest(root));
        out.extend(self.grenades.ingest(root));
        out
    }
}

impl PlayerTracker {
    fn ingest(&mut self, root: &Value) -> Vec<Cs2Event> {
        let Some(player) = root.get("player") else {
            return Vec::new();
        };

        let health = player.get("state").and_then(|s| s.get("health")).and_then(json_u32);
        let smoked = player
            .get("state")
            .and_then(|s| s.get("smoked"))
            .and_then(json_u32);
        let flashed = player
            .get("state")
            .and_then(|s| s.get("flashed"))
            .and_then(json_u32);
        let stats = player.get("match_stats");
        let kills = read_match_stat(player, stats, &["kills", "round_kills"]);
        let deaths = read_match_stat(player, stats, &["deaths", "round_deaths"]);
        let assists = read_match_stat(player, stats, &["assists", "round_assists"]);
        let headshots = read_match_stat(player, stats, &["headshot_kills", "round_killhs"]);
        let damage = read_match_stat(player, stats, &["damage", "round_totaldmg", "total_damage"]);
        let team = player
            .get("team")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let round_phase = root
            .get("round")
            .and_then(|r| r.get("phase"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let win_team = root
            .get("round")
            .and_then(|r| r.get("win_team"))
            .and_then(|v| v.as_str());
        let bomb_state = root
            .get("round")
            .and_then(|r| r.get("bomb"))
            .and_then(json_str)
            .or_else(|| {
                root.get("bomb")
                    .and_then(|b| b.get("state"))
                    .and_then(json_str)
            })
            .map(str::to_string);
        let bomb_secs = read_bomb_countdown(root);

        if !self.ready {
            self.ready = true;
            self.health = health;
            self.kills = kills;
            self.deaths = deaths;
            self.assists = assists;
            self.headshots = headshots;
            self.damage = damage;
            self.team = team;
            self.round_phase = round_phase;
            self.bomb_state = bomb_state;
            self.bomb_secs = bomb_secs;
            self.smoked = smoked;
            self.flashed = flashed;
            return Vec::new();
        }

        let mut out = Vec::new();
        let deaths_up = match (self.deaths, deaths) {
            (Some(prev), Some(now)) => now > prev,
            _ => false,
        };

        if deaths_up {
            out.push(Cs2Event::Died {
                health_before: self.health.unwrap_or(0),
            });
        } else if let (Some(prev), Some(now)) = (self.health, health) {
            if now == 0 && prev > 0 {
                out.push(Cs2Event::Died { health_before: prev });
            } else if now < prev && now > 0 {
                let drop = prev - now;
                if drop > 0 && self.hurt_ok() {
                    out.push(Cs2Event::Hurt {
                        damage: drop.min(100) as u8,
                        health: now.min(100) as u8,
                    });
                }
            }
        }

        let kill_this_tick = match (self.kills, kills) {
            (Some(prev), Some(now)) => now > prev,
            _ => false,
        };
        if let (Some(prev), Some(now)) = (self.damage, damage) {
            if now > prev && !kill_this_tick {
                let delta = (now - prev).min(150) as u8;
                if delta > 0 {
                    out.push(Cs2Event::Hit { damage: delta });
                }
            }
        }

        let headshot_kill = match (self.headshots, headshots) {
            (Some(prev), Some(now)) if now > prev => true,
            _ => false,
        };
        if let (Some(prev), Some(now)) = (self.kills, kills) {
            if now > prev {
                out.push(if headshot_kill {
                    Cs2Event::HeadshotKill { total: now }
                } else {
                    Cs2Event::Kill { total: now }
                });
            }
        }

        if let (Some(prev), Some(now)) = (self.assists, assists) {
            if now > prev {
                out.push(Cs2Event::Assist);
            }
        }

        if let (Some(prev), Some(now)) = (&self.round_phase, &round_phase) {
            if prev != now {
                if now == "live" && matches!(prev.as_str(), "freezetime" | "warmup" | "over") {
                    out.push(Cs2Event::RoundLive);
                }
                if now == "over" {
                    if let (Some(my_team), Some(winner)) = (&self.team, win_team) {
                        if my_team.eq_ignore_ascii_case(winner) {
                            out.push(Cs2Event::RoundWon);
                        } else {
                            out.push(Cs2Event::RoundLost);
                        }
                    }
                }
            }
        }

        let was_planted = bomb_is_planted(self.bomb_state.as_deref());
        let is_planted = bomb_is_planted(bomb_state.as_deref());

        if is_planted != was_planted {
            out.push(Cs2Event::BombTicker {
                active: is_planted,
                secs: if is_planted { bomb_secs } else { None },
            });
            if was_planted
                && !is_planted
                && bomb_state
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("defused"))
            {
                out.push(Cs2Event::BombDefused);
            }
        } else if is_planted && !self.in_bomb_ticker {
            out.push(Cs2Event::BombTicker {
                active: true,
                secs: bomb_secs,
            });
        } else if is_planted {
            if let (Some(prev), Some(now)) = (self.bomb_secs, bomb_secs) {
                let delta = prev.abs_diff(now);
                if delta >= BOMB_COUNTDOWN_DELTA {
                    out.push(Cs2Event::BombTicker {
                        active: true,
                        secs: Some(now),
                    });
                }
            } else if bomb_secs.is_some() && self.bomb_secs != bomb_secs {
                out.push(Cs2Event::BombTicker {
                    active: true,
                    secs: bomb_secs,
                });
            }
        }

        if let (Some(prev), Some(now)) = (self.smoked, smoked) {
            if now <= SMOKE_EXIT {
                if self.in_smoke_overlay {
                    out.push(Cs2Event::SmokedOverlay { level: 0 });
                }
            } else if now >= SMOKE_ENTER {
                let delta = now.abs_diff(prev);
                if !self.in_smoke_overlay || delta >= SMOKE_UPDATE_DELTA {
                    out.push(Cs2Event::SmokedOverlay {
                        level: smoke_wire_level(now),
                    });
                }
            }
        }

        if let (Some(prev), Some(now)) = (self.flashed, flashed) {
            if now <= FLASH_EXIT {
                if self.in_flash_overlay {
                    out.push(Cs2Event::FlashedOverlay { level: 0 });
                }
            } else if now >= FLASH_ENTER || self.in_flash_overlay {
                let delta = now.abs_diff(prev);
                if !self.in_flash_overlay || delta >= FLASH_UPDATE_DELTA {
                    out.push(Cs2Event::FlashedOverlay {
                        level: flash_wire_level(now),
                    });
                }
            }
        }

        self.health = health;
        self.kills = kills;
        self.deaths = deaths;
        self.assists = assists;
        self.headshots = headshots;
        self.damage = damage;
        if team.is_some() {
            self.team = team;
        }
        self.round_phase = round_phase;
        self.bomb_state = bomb_state;
        self.bomb_secs = bomb_secs;
        self.smoked = smoked;
        self.flashed = flashed;
        for ev in &out {
            if let Cs2Event::SmokedOverlay { level } = ev {
                self.in_smoke_overlay = *level > SMOKE_EXIT as u8;
            }
            if let Cs2Event::FlashedOverlay { level } = ev {
                self.in_flash_overlay = *level > FLASH_EXIT as u8;
            }
            if let Cs2Event::BombTicker { active, .. } = ev {
                self.in_bomb_ticker = *active;
            }
        }

        out
    }

    fn hurt_ok(&mut self) -> bool {
        let now = Instant::now();
        if self
            .last_hurt
            .is_some_and(|t| now.duration_since(t) < HURT_DEBOUNCE)
        {
            return false;
        }
        self.last_hurt = Some(now);
        true
    }
}

fn read_match_stat(player: &Value, stats: Option<&Value>, keys: &[&str]) -> Option<u32> {
    for key in keys {
        if let Some(v) = stats.and_then(|s| s.get(key)).and_then(json_u32) {
            return Some(v);
        }
        if let Some(v) = player
            .get("state")
            .and_then(|s| s.get(key))
            .and_then(json_u32)
        {
            return Some(v);
        }
    }
    None
}

fn bomb_is_planted(state: Option<&str>) -> bool {
    state.is_some_and(|s| s.eq_ignore_ascii_case("planted"))
}

fn read_bomb_countdown(root: &Value) -> Option<u8> {
    let pc = root.get("phase_countdowns")?;
    let phase = pc.get("phase").and_then(json_str)?;
    if !phase.eq_ignore_ascii_case("bomb") {
        return None;
    }
    let secs = pc.get("phase_ends_in").and_then(json_f32)?;
    Some(secs.ceil().clamp(0.0, 40.0) as u8)
}

fn json_u32(v: &Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return u32::try_from(n).ok();
    }
    if let Some(n) = v.as_i64() {
        return u32::try_from(n).ok();
    }
    if let Some(n) = v.as_f64() {
        return u32::try_from(n.round() as i64).ok();
    }
    v.as_str().and_then(|s| s.parse().ok())
}

fn json_f32(v: &Value) -> Option<f32> {
    if let Some(n) = v.as_f64() {
        return Some(n as f32);
    }
    v.as_str().and_then(|s| s.parse().ok())
}

fn json_str(v: &Value) -> Option<&str> {
    v.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_kill_and_hurt() {
        let mut t = GsiTracker::default();
        let warm = json!({
            "player": {
                "team": "CT",
                "state": { "health": 100 },
                "match_stats": { "kills": 0, "deaths": 0, "assists": 0, "headshot_kills": 0 }
            },
            "round": { "phase": "live" }
        });
        assert!(t.ingest(&warm).is_empty());

        let hurt = json!({
            "player": {
                "team": "CT",
                "state": { "health": 72 },
                "match_stats": { "kills": 0, "deaths": 0, "assists": 0, "headshot_kills": 0 }
            },
            "round": { "phase": "live" }
        });
        let ev = t.ingest(&hurt);
        assert!(ev.iter().any(|e| matches!(e, Cs2Event::Hurt { .. })));

        let kill = json!({
            "player": {
                "team": "CT",
                "state": { "health": 72 },
                "match_stats": { "kills": 1, "deaths": 0, "assists": 0, "headshot_kills": 1 }
            },
            "round": { "phase": "live" }
        });
        let ev = t.ingest(&kill);
        assert!(ev.iter().any(|e| matches!(e, Cs2Event::HeadshotKill { total: 1 })));
    }
}
