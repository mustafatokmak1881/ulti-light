//! Yalnızca LED stand için anlamlı LCU kilometre taşları (gürültüsüz).

use league_link::LcuEvent;
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum Milestone {
    /// LCU oturumu görüldü — League istemcisi hazır.
    LeagueClientReady,
    /// Lobide veya eşleşme kuyruğunda bekleniyor.
    LobbyOrQueueWaiting { phase: String },
    /// Şampiyon seçim ekranına girildi (pick/ban).
    ChampSelectEntered,
    /// Şampiyon seçiminde yerel hücrede şampiyon kilitlendi.
    ChampionLocked { champion_id: u64 },
    /// Maç / oyun içi fazdan istemci lobisine veya boş faza dönüş (bye / çıkış).
    ExitedMatchToClient { from_phase: String },
}

pub struct LedTracker {
    league_ready_announced: bool,
    in_lobby_wait_group: bool,
    in_champ_select: bool,
    last_local_champion_id: u64,
    /// Son bilinen `gameflow.phase` (çıkış tespiti için).
    last_gameflow_phase: String,
}

impl LedTracker {
    pub fn new() -> Self {
        Self {
            league_ready_announced: false,
            in_lobby_wait_group: false,
            in_champ_select: false,
            last_local_champion_id: 0,
            last_gameflow_phase: String::new(),
        }
    }

    pub fn on_lcu_event(&mut self, ev: &LcuEvent) -> Vec<Milestone> {
        match ev.uri.as_str() {
            "/lol-gameflow/v1/session" => self.on_gameflow(&ev.data),
            "/lol-champ-select/v1/session" => match self.on_champ_select(&ev.data) {
                Some(m) => vec![m],
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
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

        let prev = self.last_gameflow_phase.clone();
        let prev_in_match = matches!(
            prev.as_str(),
            "GameStart" | "InProgress" | "EndOfGame" | "PreEndOfGame" | "WaitingForStats"
        );
        let now_client_nav = matches!(phase, "Lobby" | "None") || phase.is_empty();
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
            out.push(Milestone::ChampSelectEntered);
        } else if !now_cs {
            self.in_champ_select = false;
        }

        if phase != "ChampSelect" {
            self.last_local_champion_id = 0;
        }

        self.last_gameflow_phase = phase.to_string();

        out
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

/// Yerel oyuncunun hücresinde kilitli şampiyon id (0 = henüz yok).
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
