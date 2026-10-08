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
const FLASH_ENTER: u32 = 4;
const FLASH_EXIT: u32 = 2;
const FLASH_UPDATE_DELTA: u32 = 4;
const BOMB_COUNTDOWN_DELTA_TENTHS: u16 = 5;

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
    bomb_tenths: Option<u16>,
    smoked: Option<u32>,
    flashed: Option<u32>,
    in_smoke_overlay: bool,
    in_flash_overlay: bool,
    in_bomb_ticker: bool,
    bomb_plant_at: Option<Instant>,
    last_bomb_wire_tenths: Option<u16>,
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
            // No player block (menu / spectator gap) — release sticky overlays
            // so ESP is not left white/fogged until the next match.
            let mut out = Vec::new();
            if self.in_smoke_overlay {
                out.push(Cs2Event::SmokedOverlay { level: 0 });
                self.in_smoke_overlay = false;
            }
            if self.in_flash_overlay {
                out.push(Cs2Event::FlashedOverlay { level: 0 });
                self.in_flash_overlay = false;
            }
            if self.in_bomb_ticker {
                out.push(Cs2Event::BombTicker {
                    active: false,
                    tenths: None,
                });
                self.in_bomb_ticker = false;
                self.bomb_plant_at = None;
                self.last_bomb_wire_tenths = None;
            }
            return out;
        };

        let health = player.get("state").and_then(|s| s.get("health")).and_then(json_u32);
        let smoked = player
            .get("state")
            .and_then(|s| read_state_amount(s, &["smoked", "smoke_amount"]));
        let flashed = player
            .get("state")
            .and_then(|s| read_state_amount(s, &["flashed", "flash_amount", "flash_duration"]));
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
        let bomb_tenths = read_bomb_countdown_tenths(root);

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
            self.bomb_tenths = bomb_tenths;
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

        if self.in_bomb_ticker && (!is_planted || bomb_tenths == Some(0)) {
            out.push(Cs2Event::BombTicker {
                active: false,
                tenths: None,
            });
            self.bomb_plant_at = None;
            self.last_bomb_wire_tenths = None;
        } else if is_planted != was_planted {
            if is_planted {
                self.bomb_plant_at = Some(Instant::now());
            } else {
                self.bomb_plant_at = None;
                self.last_bomb_wire_tenths = None;
            }
            let wire_tenths = bomb_wire_tenths(bomb_tenths, self.bomb_plant_at);
            out.push(Cs2Event::BombTicker {
                active: is_planted,
                tenths: if is_planted { wire_tenths } else { None },
            });
            if is_planted {
                self.last_bomb_wire_tenths = wire_tenths;
            }
            if was_planted
                && !is_planted
                && bomb_state
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("defused"))
            {
                out.push(Cs2Event::BombDefused);
            }
        } else if is_planted && !self.in_bomb_ticker {
            self.bomb_plant_at = Some(Instant::now());
            let wire_tenths = bomb_wire_tenths(bomb_tenths, self.bomb_plant_at);
            out.push(Cs2Event::BombTicker {
                active: true,
                tenths: wire_tenths,
            });
            self.last_bomb_wire_tenths = wire_tenths;
        } else if is_planted {
            let wire_tenths = bomb_wire_tenths(bomb_tenths, self.bomb_plant_at);
            let should_send = match (self.last_bomb_wire_tenths, wire_tenths) {
                (Some(prev), Some(now)) => prev.abs_diff(now) >= BOMB_COUNTDOWN_DELTA_TENTHS,
                (None, Some(_)) => true,
                _ => false,
            };
            if should_send {
                out.push(Cs2Event::BombTicker {
                    active: true,
                    tenths: wire_tenths,
                });
                self.last_bomb_wire_tenths = wire_tenths;
            }
        }

        // Smoke overlay — always clear when GSI drops the field or falls below exit.
        // While inside, push on any meaningful change (including decay) so ESP does not
        // keep a stale high level after a missed CU000 / sparse updates.
        match (self.smoked, smoked) {
            (_, None) => {
                if self.in_smoke_overlay {
                    out.push(Cs2Event::SmokedOverlay { level: 0 });
                }
            }
            (prev_opt, Some(now)) => {
                if now <= SMOKE_EXIT {
                    if self.in_smoke_overlay {
                        out.push(Cs2Event::SmokedOverlay { level: 0 });
                    }
                } else if now >= SMOKE_ENTER || self.in_smoke_overlay {
                    let prev = prev_opt.unwrap_or(0);
                    let delta = now.abs_diff(prev);
                    let rising = now > prev;
                    let falling = now < prev;
                    // Enter, any rise, or decay steps — not only large deltas.
                    if !self.in_smoke_overlay
                        || rising
                        || (falling && delta >= 1)
                        || delta >= SMOKE_UPDATE_DELTA
                    {
                        out.push(Cs2Event::SmokedOverlay {
                            level: smoke_wire_level(now),
                        });
                    }
                }
            }
        }

        // Flash overlay — same reliability rules (white wash must not stick).
        let now_flashed = flashed.unwrap_or(0);
        let prev_flashed = self.flashed.unwrap_or(0);
        if flashed.is_none() {
            if self.in_flash_overlay {
                out.push(Cs2Event::FlashedOverlay { level: 0 });
            }
        } else if now_flashed <= FLASH_EXIT {
            if self.in_flash_overlay {
                out.push(Cs2Event::FlashedOverlay { level: 0 });
            }
        } else if now_flashed >= FLASH_ENTER || self.in_flash_overlay {
            let delta = now_flashed.abs_diff(prev_flashed);
            let rising = now_flashed > prev_flashed;
            let falling = now_flashed < prev_flashed;
            if !self.in_flash_overlay
                || rising
                || (falling && delta >= 1)
                || delta >= FLASH_UPDATE_DELTA
            {
                out.push(Cs2Event::FlashedOverlay {
                    level: flash_wire_level(now_flashed),
                });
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
        self.bomb_tenths = bomb_tenths;
        self.smoked = smoked;
        self.flashed = flashed;
        for ev in &out {
            if let Cs2Event::SmokedOverlay { level } = ev {
                // Wire level 0 = off; any positive keeps overlay active until exit.
                self.in_smoke_overlay = *level > 0;
            }
            if let Cs2Event::FlashedOverlay { level } = ev {
                self.in_flash_overlay = *level > 0;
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

fn read_state_amount(state: &Value, keys: &[&str]) -> Option<u32> {
    for key in keys {
        if let Some(v) = state.get(key).and_then(normalize_effect_amount) {
            return Some(v);
        }
    }
    None
}

fn normalize_effect_amount(v: &Value) -> Option<u32> {
    if let Some(s) = v.as_str() {
        return normalize_effect_f64(s.parse().ok()?);
    }
    if let Some(n) = v.as_f64() {
        return normalize_effect_f64(n);
    }
    json_u32(v)
}

fn normalize_effect_f64(n: f64) -> Option<u32> {
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    let scaled = if n <= 1.0 { n * 255.0 } else { n };
    Some(scaled.round().clamp(0.0, 255.0) as u32)
}

fn bomb_is_planted(state: Option<&str>) -> bool {
    state.is_some_and(|s| s.eq_ignore_ascii_case("planted"))
}

fn bomb_wire_tenths(gsi: Option<u16>, plant_at: Option<Instant>) -> Option<u16> {
    if let Some(t) = gsi.filter(|t| *t > 0) {
        return Some(t);
    }
    let start = plant_at?;
    let elapsed = start.elapsed().as_secs_f32();
    let est = (400.0 - elapsed * 10.0).round();
    if est <= 0.0 {
        return Some(0);
    }
    Some(est.clamp(1.0, 400.0) as u16)
}

fn read_bomb_countdown_tenths(root: &Value) -> Option<u16> {
    if let Some(t) = root
        .get("phase_countdowns")
        .and_then(read_phase_countdown_tenths)
    {
        return Some(t);
    }
    root.get("round")
        .and_then(|r| r.get("phase_countdowns"))
        .and_then(read_phase_countdown_tenths)
}

fn read_phase_countdown_tenths(pc: &Value) -> Option<u16> {
    let phase = pc.get("phase").and_then(json_str)?;
    if !phase.eq_ignore_ascii_case("bomb") {
        return None;
    }
    let raw = pc.get("phase_ends_in").and_then(json_f32)?;
    let secs = normalize_phase_ends_in_secs(raw);
    if secs <= 0.0 {
        return Some(0);
    }
    Some((secs * 10.0).round().clamp(1.0, 400.0) as u16)
}

/// GSI sends seconds (`40.0`) or tenths (`400` = 40.0 s).
fn normalize_phase_ends_in_secs(raw: f32) -> f32 {
    if raw > 45.0 {
        raw / 10.0
    } else {
        raw
    }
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

    #[test]
    fn detects_flashed_overlay_from_flash_amount() {
        let mut t = GsiTracker::default();
        t.ingest(&json!({
            "player": {
                "state": { "health": 100, "flashed": 0 },
                "match_stats": { "kills": 0, "deaths": 0, "assists": 0, "headshot_kills": 0 }
            },
            "round": { "phase": "live" }
        }));

        let ev = t.ingest(&json!({
            "player": {
                "state": { "health": 100, "flash_amount": 220 },
                "match_stats": { "kills": 0, "deaths": 0, "assists": 0, "headshot_kills": 0 }
            },
            "round": { "phase": "live" }
        }));
        assert!(
            ev.iter()
                .any(|e| matches!(e, Cs2Event::FlashedOverlay { level } if *level > 100))
        );
    }

    #[test]
    fn bomb_countdown_parses_tenths_and_seconds() {
        let tenths = read_bomb_countdown_tenths(&json!({
            "phase_countdowns": { "phase": "bomb", "phase_ends_in": "385" }
        }));
        assert_eq!(tenths, Some(385));

        let seconds = read_bomb_countdown_tenths(&json!({
            "phase_countdowns": { "phase": "bomb", "phase_ends_in": "38.5" }
        }));
        assert_eq!(seconds, Some(385));

        let zero = read_bomb_countdown_tenths(&json!({
            "phase_countdowns": { "phase": "bomb", "phase_ends_in": "0" }
        }));
        assert_eq!(zero, Some(0));
    }
}
