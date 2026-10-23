//! The recent-books list with its tile cache (app-desktop.md revision 26): what each
//! start-screen tile shows without opening the book. Configs written before
//! revision 26 hold plain path strings; they still load.

use serde::{Deserialize, Serialize};

/// A book's icon as the tile shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TileIcon {
    /// One or two characters, shown upper-cased.
    Letter { text: String },
    /// One of the profile symbols (`house`, `church`, …).
    Symbol { symbol: String },
    /// The stored picture; its 128 × 128 PNG is kept by the app as a file.
    Image,
}

/// The cached profile of a recent book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileCache {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: TileIcon,
    pub color: String,
}

/// One recent book: its path and, once it has been opened, its tile cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RecentEntry")]
pub struct RecentBook {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<TileCache>,
}

impl From<String> for RecentBook {
    fn from(path: String) -> Self {
        Self { path, tile: None }
    }
}

impl From<&str> for RecentBook {
    fn from(path: &str) -> Self {
        path.to_owned().into()
    }
}

/// A recent-list entry as stored: a bare path (before revision 26) or a path with
/// its tile cache.
#[derive(Deserialize)]
#[serde(untagged)]
enum RecentEntry {
    Path(String),
    Book {
        path: String,
        #[serde(default)]
        tile: Option<TileCache>,
    },
}

impl From<RecentEntry> for RecentBook {
    fn from(e: RecentEntry) -> Self {
        match e {
            RecentEntry::Path(path) => Self { path, tile: None },
            RecentEntry::Book { path, tile } => Self { path, tile },
        }
    }
}

/// The tile cache from a `book.info` result.
pub(crate) fn tile_from_info(info: &serde_json::Value) -> Option<TileCache> {
    let name = info.get("name")?.as_str()?.to_owned();
    let description = info
        .get("description")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let icon = info.get("icon")?;
    let text = |k: &str| icon.get(k).and_then(serde_json::Value::as_str);
    let icon = match text("kind")? {
        "symbol" => TileIcon::Symbol {
            symbol: text("symbol")?.to_owned(),
        },
        "image" => TileIcon::Image,
        _ => TileIcon::Letter {
            text: text("text")?.to_owned(),
        },
    };
    let color = info.get("color")?.as_str()?.to_owned();
    Some(TileCache {
        name,
        description,
        icon,
        color,
    })
}

/// What a tile shows for a book with no cache yet: the file name, the default
/// letter and the default colour (the profile defaults, from the file name).
pub(crate) fn fallback_tile(path: &str) -> TileCache {
    let (name, _) = super::home::book_label(path);
    TileCache {
        icon: TileIcon::Letter {
            text: name
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_else(|| "?".to_owned()),
        },
        color: default_color(&name).to_owned(),
        description: String::new(),
        name,
    }
}

/// The tile colours, in the order the default colour indexes them (the same list
/// as the `book.update_profile` command).
pub(crate) const COLORS: [&str; 10] = [
    "teal", "blue", "indigo", "purple", "rose", "red", "orange", "amber", "green", "slate",
];

/// The profile symbols, in the order Settings shows them.
pub(crate) const SYMBOLS: [&str; 16] = [
    "house",
    "church",
    "briefcase",
    "shop",
    "building",
    "piggy-bank",
    "wallet",
    "chart",
    "heart",
    "star",
    "leaf",
    "car",
    "tools",
    "graduation-cap",
    "people",
    "paw",
];

/// The default colour of a name: index (sum of character codes) mod 10.
pub(crate) fn default_color(name: &str) -> &'static str {
    let sum = name
        .chars()
        .fold(0u64, |acc, c| acc.wrapping_add(u64::from(u32::from(c))));
    COLORS
        .get(usize::try_from(sum % 10).unwrap_or(0))
        .copied()
        .unwrap_or("teal")
}

/// Largest cached picture side accepted (the stored pictures are 128 × 128).
const MAX_SIDE: u32 = 512;

/// Decode a cached PNG icon picture into a texture; `None` for anything that is not
/// a small 8-bit PNG.
pub(crate) fn png_texture(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<egui::TextureHandle> {
    png_texture_max(ctx, name, bytes, MAX_SIDE)
}

/// [`png_texture`] for pictures up to `max_side` pixels a side (receipt views,
/// revision 28).
pub(crate) fn png_texture_max(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
    max_side: u32,
) -> Option<egui::TextureHandle> {
    let side = usize::try_from(max_side).ok()?;
    let limit = side.saturating_mul(side).saturating_mul(8).max(4 << 20);
    let mut d =
        png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: limit });
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = d.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > max_side || h > max_side {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let (wu, hu) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    let channels = match frame.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgba = Vec::with_capacity(wu.checked_mul(hu)?.checked_mul(4)?);
    for row in 0..hu {
        let start = row.checked_mul(frame.line_size)?;
        let line = buf.get(start..start.checked_add(frame.line_size)?)?;
        for px in line.chunks_exact(channels).take(wu) {
            let c = match px {
                [v] => [*v, *v, *v, 255],
                [v, a] => [*v, *v, *v, *a],
                [r, g, b] => [*r, *g, *b, 255],
                [r, g, b, a] => [*r, *g, *b, *a],
                _ => return None,
            };
            rgba.extend(c);
        }
    }
    if rgba.len() != wu * hu * 4 {
        return None;
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([wu, hu], &rgba);
    Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn old_configs_with_plain_paths_still_load() {
        let v: Vec<RecentBook> = serde_json::from_str(
            r#"["/a/old.moneykeep", {"path": "/b/new.moneykeep",
               "tile": {"name": "New", "icon": {"kind": "symbol", "symbol": "paw"}, "color": "red"}}]"#,
        )
        .unwrap();
        assert_eq!(v[0], RecentBook::from("/a/old.moneykeep"));
        assert_eq!(v[1].tile.as_ref().unwrap().name, "New");
        let back: Vec<RecentBook> =
            serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(back, v);
    }
}
