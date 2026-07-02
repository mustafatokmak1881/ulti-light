//! Local settings — SQLite (`app_data/ultilight.db`).

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};
use tauri::AppHandle;
use tauri::Manager;

pub struct AppDb(Mutex<Connection>);

const DB_FILE: &str = "ultilight.db";

impl AppDb {
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(DB_FILE);
        let conn = Connection::open(&path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS app_settings (
               key TEXT PRIMARY KEY NOT NULL,
               value TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        let db = Self(Mutex::new(conn));
        db.migrate_legacy_files(&dir)?;
        Ok(db)
    }

    fn migrate_legacy_files(&self, app_dir: &Path) -> Result<(), String> {
        let legacy_theme = app_dir.join("idle_theme");
        if legacy_theme.is_file() {
            if let Ok(raw) = fs::read_to_string(&legacy_theme) {
                if let Ok(n) = raw.trim().parse::<u8>() {
                    if self.get("idle_theme")?.is_none() {
                        self.set("idle_theme", &n.to_string())?;
                    }
                }
            }
            let _ = fs::remove_file(legacy_theme);
        }

        let legacy_setup = app_dir.join("setup_done");
        if legacy_setup.is_file() {
            if self.get("setup_done")?.is_none() {
                self.set("setup_done", "1")?;
            }
            let _ = fs::remove_file(legacy_setup);
        }
        Ok(())
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.0
            .lock()
            .map_err(|_| "veritabanı kilidi bozuldu".to_string())
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT value FROM app_settings WHERE key = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![key], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(Ok(v)) => Ok(Some(v)),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
