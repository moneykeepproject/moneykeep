//! Per-user app config: JSON in the platform config directory. Never inside a book,
//! never financial data.

use std::path::{Path, PathBuf};

use mk_core::{brand, legacy};
use mk_ui::UserConfig;

const CONFIG_FILE: &str = "config.json";

fn config_dir_named(name: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("org", name, name).map(|d| d.config_dir().to_path_buf())
}

fn dir() -> Option<PathBuf> {
    config_dir_named(brand::FOLDER)
}

fn path() -> Option<PathBuf> {
    dir().map(|d| d.join(CONFIG_FILE))
}

/// branding.md step 2: on first start, when the config folder has no config and
/// the folder from before the rename has one, copy (never move) the old folder:
/// window state, display settings, recent books, tile cache and book icons. Returns
/// the note for the log when something was copied.
pub fn copy_old_config() -> Option<String> {
    let (old, new) = (config_dir_named(legacy::FOLDER)?, dir()?);
    match copy_config(&old, &new) {
        Ok(true) => Some(format!(
            "Copied the settings from {} to {}",
            old.display(),
            new.display()
        )),
        Ok(false) => None,
        Err(e) => Some(format!("Couldn't copy the old settings: {e}")),
    }
}

/// Copy the config folder `old` into `new` when `new` has no config and `old` has
/// one; files already in `new` are kept. `Ok(true)` when copied.
pub fn copy_config(old: &Path, new: &Path) -> Result<bool, String> {
    if new.join(CONFIG_FILE).is_file() || !old.join(CONFIG_FILE).is_file() {
        return Ok(false);
    }
    copy_tree(old, new, 0)?;
    Ok(true)
}

fn copy_tree(from: &Path, to: &Path, depth: usize) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            copy_tree(&entry.path(), &target, depth + 1)?;
        } else if kind.is_file() && !target.exists() {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| format!("{}: {e}", target.display()))?;
        }
    }
    Ok(())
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
    dir().map(|d| load_from(&d)).unwrap_or_default()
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

    /// branding.md AT4: with only the old config folder present, first start copies
    /// it: the same recent books and window size, and the book icons; the old folder
    /// stays; a later start copies nothing.
    #[test]
    fn at4_old_config_folder_is_copied() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join(legacy::FOLDER);
        let new = root.path().join(brand::FOLDER);
        let book = format!("/books/Home.{}", legacy::BOOK_EXTENSION);
        let config = serde_json::json!({
            "recent": [book, "/books/Shop.moneykeep"],
            "window": {"width": 1234, "height": 777, "x": 10, "y": 20, "maximized": false},
        });
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(CONFIG_FILE), config.to_string()).unwrap();
        save_tile_image(&old.join("book-icons"), &book, Some(b"icon"));
        let before = load_from(&old);
        assert_eq!(before.recent.len(), 2);
        assert!(before.window.is_some());

        assert!(copy_config(&old, &new).unwrap());
        let after = load_from(&new);
        assert_eq!(after.recent, before.recent);
        assert_eq!(after.window, before.window);
        assert_eq!(
            load_tile_image(&new.join("book-icons"), &book).as_deref(),
            Some(&b"icon"[..])
        );
        assert!(old.join(CONFIG_FILE).is_file(), "copied, not moved");
        // The new folder has a config now: nothing is copied again.
        std::fs::write(old.join(CONFIG_FILE), "{}").unwrap();
        assert!(!copy_config(&old, &new).unwrap());
        assert_eq!(load_from(&new).recent, before.recent);
        // No old folder: nothing to do.
        let other = root.path().join("none");
        assert!(!copy_config(&other, &root.path().join("x")).unwrap());
    }
}
