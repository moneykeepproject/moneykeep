//! Per-user app config: JSON in the platform config directory. Never inside a book,
//! never financial data.

use std::path::PathBuf;

use mc_ui::UserConfig;

fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "MoneyKeep", "MoneyKeep")
        .map(|d| d.config_dir().join("config.json"))
}

/// Load the config (defaults when missing or unreadable).
pub fn load() -> UserConfig {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Save the config; failures are ignored (the app keeps working).
pub fn save(config: &UserConfig) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(config) {
        let _ = std::fs::write(p, text);
    }
}
