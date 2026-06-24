//! LCU milestones that matter for the LED stand only (noise-free).

use league_link::LcuEvent;
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum Milestone {
    /// LCU session seen — League client is ready.
    LeagueClientReady,
    /// Waiting in lobby or matchmaking queue.
    LobbyOrQueueWaiting { phase: String },
    /// Entered champion select screen (pick/ban).
    ChampSelectEntered,
    /// Local cell locked a champion during champion select.
    ChampionLocked { champion_id: u64 },
    /// Returned from in-match / in-game phase to client lobby or empty phase (bye / exit).
    ExitedMatchToClient { from_phase: String },
    /// LCU `eog-stats-block`: player team win / loss (`gameId` is not announced twice).
    MatchOutcome { won: bool },
}

pub struct LedTracker {
    league_ready_announced: bool,
    in_lobby_wait_group: bool,
    in_champ_select: bool,
    last_local_champion_id: u64,
    /// Last known `gameflow.phase` (for exit detection).
    last_gameflow_phase: String,
    /// EOG neon lock for the last match (do not emit `MatchOutcome` again for the same `gameId`).
    last_eog_announced_game_id: Option<u64>,
}

impl LedTracker {
    pub fn new() -> Self {
        Self {
            league_ready_announced: false,
            in_lobby_wait_group: false,
            in_champ_select: false,
            last_local_champion_id: 0,
            last_gameflow_phase: String::new(),
            last_eog_announced_game_id: None,
        }
    }

    pub fn on_lcu_event(&mut self, ev: &LcuEvent) -> Vec<Milestone> {
        match ev.uri.as_str() {
            "/lol-gameflow/v1/session" => self.on_gameflow(&ev.data),
            "/lol-champ-select/v1/session" => {
                if self.should_ignore_champ_select_during_match() {
                    return Vec::new();
                }
                match self.on_champ_select(&ev.data) {
                    Some(m) => vec![m],
                    None => Vec::new(),
                }
            }
            "/lol-end-of-game/v1/eog-stats-block" => self.on_eog_stats(&ev.data),
            _ => Vec::new(),
        }
    }

    /// During match / game flow, champ-select REST can arrive late or stale; avoid wrong `ChampionLocked` → `c`+`3` cut.
    fn should_ignore_champ_select_during_match(&self) -> bool {
        matches!(
            self.last_gameflow_phase.as_str(),
            "GameStart" | "InProgress" | "EndOfGame" | "PreEndOfGame" | "WaitingForStats"
        )
    }

    fn on_eog_stats(&mut self, data: &Value) -> Vec<Milestone> {
        let Some(payload) = eog_payload_root(data) else {
            return Vec::new();
        };
        if payload.get("invalid").and_then(|v| v.as_bool()) == Some(true) {
            return Vec::new();
        }
        let Some(game_id) = payload
            .get("gameId")
            .and_then(json_u64)
        else {
            return Vec::new();
        };
        if self.last_eog_announced_game_id == Some(game_id) {
            return Vec::new();
        }
        let Some(win) = parse_player_team_won(payload) else {
            return Vec::new();
        };
        self.last_eog_announced_game_id = Some(game_id);
        vec![Milestone::MatchOutcome { won: win }]
    }

    fn on_gameflow(&mut self, data: &Value) -> Vec<Milestone> {
        let mut out = Vec::new();

        if !self.league_ready_announced {
            self.league_ready_announced = true;
            out.push(Milestone::LeagueClientReady);
        }

        let phase = data
            .get("phase")
            .and_then(|p| p.as_str())
            .unwrap_or("");

        // Empty phase: keep last phase so interim LCU updates do not trigger a false "return to client" (c+4).
        if phase.is_empty() {
            return out;
        }

        let prev = self.last_gameflow_phase.clone();
        let prev_in_match = matches!(
            prev.as_str(),
            "GameStart" | "InProgress" | "EndOfGame" | "PreEndOfGame" | "WaitingForStats"
        );
        let now_client_nav = matches!(phase, "Lobby" | "None");
        if prev_in_match && now_client_nav && !prev.is_empty() {
            out.push(Milestone::ExitedMatchToClient {
                from_phase: prev,
            });
        }

        let now_wait = matches!(
            phase,
            "Lobby" | "Matchmaking" | "WaitingInQueue" | "CheckedIntoTournament"
        );

        if now_wait && !self.in_lobby_wait_group {
            self.in_lobby_wait_group = true;
            out.push(Milestone::LobbyOrQueueWaiting {
                phase: phase.to_string(),
            });
        } else if !now_wait {
            self.in_lobby_wait_group = false;
        }

        let now_cs = phase == "ChampSelect";
        if now_cs && !self.in_champ_select {
            self.in_champ_select = true;
            self.last_local_champion_id = 0;
            out.push(Milestone::ChampSelectEntered);
        } else if !now_cs && self.in_champ_select {
            self.in_champ_select = false;
            self.last_local_champion_id = 0;
        }

        self.last_gameflow_phase = phase.to_string();

        out
    }

    /// During `GameStart` / `InProgress`, do not send LCU milestone LED (`0`…`6`) to serial — it collided with
    /// E/R bursts and caused short flashes + fade. EOG outcome (`5`/`6`) is still sent.
    pub fn should_skip_milestone_led_serial(&self, ms: &Milestone) -> bool {
        let live = matches!(
            self.last_gameflow_phase.as_str(),
            "GameStart" | "InProgress"
        );
        if !live {
            return false;
        }
        !matches!(ms, Milestone::MatchOutcome { .. })
    }

    fn on_champ_select(&mut self, data: &Value) -> Option<Milestone> {
        let id = local_locked_champion_id(data).unwrap_or(0);
        if id > 0 && self.last_local_champion_id == 0 {
            self.last_local_champion_id = id;
            return Some(Milestone::ChampionLocked { champion_id: id });
        }
        self.last_local_champion_id = id;
        None
    }
}

fn cell_id(v: &Value) -> Option<i64> {
    v.get("cellId")
        .and_then(|c| c.as_i64().or_else(|| c.as_u64().map(|u| u as i64)))
}

fn champion_id(v: &Value) -> Option<u64> {
    v.get("championId")
        .and_then(|c| c.as_u64().or_else(|| c.as_i64().map(|i| i as u64)))
}

/// Some configs deliver the results block as an array; find `teams` at the root array.
fn eog_payload_root(v: &Value) -> Option<&Value> {
    if v.get("teams").is_some() {
        return Some(v);
    }
    let arr = v.as_array()?;
    arr.iter().find(|item| item.get("teams").is_some())
}

fn json_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().filter(|i| *i >= 0).map(|i| i as u64))
}

/// `isWinningTeam` on the player's team inside `teams`.
fn parse_player_team_won(eog: &Value) -> Option<bool> {
    let teams = eog.get("teams")?.as_array()?;
    for t in teams {
        if t.get("isPlayerTeam").and_then(|v| v.as_bool()) != Some(true) {
            continue;
        }
        return t.get("isWinningTeam").and_then(|v| v.as_bool());
    }
    None
}

/// Locked champion id in the local player's cell (0 = not yet locked).
fn local_locked_champion_id(session: &Value) -> Option<u64> {
    let local_cell = session
        .get("localPlayerCellId")
        .and_then(|c| c.as_i64().or_else(|| c.as_u64().map(|u| u as i64)))?;

    let my_team = session.get("myTeam")?.as_array()?;
    for m in my_team {
        if cell_id(m)? != local_cell {
            continue;
        }
        let cid = champion_id(m).unwrap_or(0);
        return Some(cid);
    }
    None
}
