//! CS2 GSI integration file template and defaults.

/// Default localhost port for GSI POSTs (override with `ULTI_LIGHT_CS2_GSI_PORT`).
pub fn default_gsi_port() -> u16 {
    std::env::var("ULTI_LIGHT_CS2_GSI_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(31337)
}

/// Contents for `gamestate_integration_ultilight.cfg` in CS2's `csgo/cfg` folder.
///
/// Covers: fire (`player_weapons`), hurt/kill/smoked/flashed (`player_state`, `player_match_stats`),
/// grenades (`player_weapons`), bomb plant/defuse (`bomb`, `round`).
pub fn gsi_cfg_template(port: u16) -> String {
    format!(
        r#""ulti-light CS2 GSI"
{{
    "uri" "http://127.0.0.1:{port}"
    "timeout" "5.0"
    "buffer" "0.0"
    "throttle" "0.0"
    "heartbeat" "2.0"
    "data"
    {{
        "provider" "1"
        "map" "1"
        "round" "1"
        "player_id" "1"
        "player_state" "1"
        "player_match_stats" "1"
        "player_weapons" "1"
        "player_team" "1"
        "bomb" "1"
        "phase_countdowns" "1"
    }}
}}
"#
    )
}
