//! Per-user app config: JSON in the platform config directory. Never inside a book,
//! never financial data.

use std::path::{Path, PathBuf};

use mk_core::brand;
use mk_ui::UserConfig;

const CONFIG_FILE: &str = "config.json";

fn dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", brand::FOLDER, brand::FOLDER)
        .map(|d| d.config_dir().to_path_buf())
}

fn path() -> Option<PathBuf> {
    dir().map(|d| d.join(CONFIG_FILE))
}

/// The folder of cached book icon pictures (app-desktop.md revision 26).
pub fn icons_dir() -> Option<PathBuf> {
    dir().map(|d| d.join("book-icons"))
}

/// The cache file of a recent book's icon picture inside `icons`: named by a hash
/// of the book's path (64-bit FNV-1a, stable across versions and platforms).
pub fn tile_image_file(icons: &std::path::Path, book_path: &str) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in book_path.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    icons.join(format!("{h:016x}.png"))
}

/// Write (`Some`) or delete (`None`) a cached icon picture; failures are ignored.
pub fn save_tile_image(icons: &std::path::Path, book_path: &str, png: Option<&[u8]>) {
    let file = tile_image_file(icons, book_path);
    match png {
        Some(bytes) => {
            let _ = std::fs::create_dir_all(icons);
            let _ = std::fs::write(file, bytes);
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// A cached icon picture (at most 1 MB is read; the pictures are 128 × 128).
pub fn load_tile_image(icons: &std::path::Path, book_path: &str) -> Option<Vec<u8>> {
    let file = tile_image_file(icons, book_path);
    let len = std::fs::metadata(&file).ok()?.len();
    if len > 1 << 20 {
        return None;
    }
    std::fs::read(file).ok()
}

/// Load the config (defaults when missing or unreadable).
pub fn load() -> UserConfig {
    let mut c: UserConfig = dir().map(|d| load_from(&d)).unwrap_or_default();
    // backups.md revision 3: a setting still holding the old default
    // (Documents\MoneyKeep Backups) keeps it only when backups were made there.
    let folder = mk_commands::backups::resolve_folder_setting(
        c.backup.folder.as_deref(),
        mk_commands::backups::old_default_folder().as_deref(),
    );
    if folder != c.backup.folder {
        c.backup.folder = folder;
        save(&c);
    }
    c
}

/// The config in the folder `dir` (defaults when missing or unreadable).
pub fn load_from(dir: &Path) -> UserConfig {
    std::fs::read_to_string(dir.join(CONFIG_FILE))
        .ok()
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn tile_images_are_kept_per_book_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let icons = dir.path().join("book-icons");
        assert_eq!(load_tile_image(&icons, "/a/b.moneykeep"), None);
        save_tile_image(&icons, "/a/b.moneykeep", Some(b"png bytes"));
        save_tile_image(&icons, "/a/c.moneykeep", Some(b"other"));
        assert_eq!(
            load_tile_image(&icons, "/a/b.moneykeep").as_deref(),
            Some(&b"png bytes"[..])
        );
        assert_ne!(
            tile_image_file(&icons, "/a/b.moneykeep"),
            tile_image_file(&icons, "/a/c.moneykeep")
        );
        save_tile_image(&icons, "/a/b.moneykeep", None);
        assert_eq!(load_tile_image(&icons, "/a/b.moneykeep"), None);
        assert!(load_tile_image(&icons, "/a/c.moneykeep").is_some());
        // Stable name: FNV-1a of the path.
        let name = tile_image_file(&icons, "");
        assert!(name.ends_with("cbf29ce484222325.png"), "{name:?}");
    }
}
