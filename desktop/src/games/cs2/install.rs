//! Install `gamestate_integration_ultilight.cfg` into CS2's cfg folder(s).

use std::path::PathBuf;

use super::config::{default_gsi_port, gsi_cfg_template};

pub const GSI_CFG_FILENAME: &str = "gamestate_integration_ultilight.cfg";

#[derive(Debug, Clone)]
pub struct GsiInstallReport {
    pub paths: Vec<PathBuf>,
}

/// Write the GSI cfg into every discovered CS2 `cfg` directory.
pub fn install_gsi_cfg() -> Result<GsiInstallReport, String> {
    let content = gsi_cfg_template(default_gsi_port());
    let dirs = discover_cs2_cfg_dirs();
    if dirs.is_empty() {
        return Err(
            "Counter-Strike 2 cfg klasörü bulunamadı. Steam ve CS2 kurulu olduğundan emin olun."
                .into(),
        );
    }

    let mut paths = Vec::new();
    for dir in dirs {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(GSI_CFG_FILENAME);
        std::fs::write(&path, &content).map_err(|e| format!("{}: {e}", path.display()))?;
        paths.push(path);
    }
    Ok(GsiInstallReport { paths })
}

fn discover_cs2_cfg_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for steam in steam_roots() {
        let cs2 = steam.join("steamapps/common/Counter-Strike Global Offensive");
        if !cs2.is_dir() {
            continue;
        }
        for rel in ["game/csgo/cfg", "csgo/cfg"] {
            let cfg_parent = cs2.join(rel);
            if let Some(parent) = cfg_parent.parent() {
                if parent.is_dir() {
                    dirs.push(cfg_parent);
                }
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        roots.extend(steam_roots_windows());
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(p) = std::env::var(var) {
            roots.push(PathBuf::from(p).join("Steam"));
        }
    }
    roots.retain(|p| p.is_dir());
    roots.sort();
    roots.dedup();
    roots
}

#[cfg(windows)]
fn steam_roots_windows() -> Vec<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let mut roots = Vec::new();
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
        if let Ok(path) = key.get_value::<String, _>("SteamPath") {
            roots.push(PathBuf::from(path));
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_covers_cs2_features() {
        let t = gsi_cfg_template(31337);
        assert!(t.contains("player_weapons"));
        assert!(t.contains("player_state"));
        assert!(t.contains("player_match_stats"));
        assert!(t.contains("bomb"));
        assert!(t.contains("phase_countdowns"));
        assert!(t.contains("31337"));
    }
}
