//! The book profile (app-desktop.md revision 26): name, description, icon (letter,
//! symbol or a stored picture) and tile colour. The name lives in the book record;
//! the rest are book settings, so every change is audited and undone by the history
//! commands like any other setting.

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::builtin::NoArgs;
use crate::{CommandError, CommandResult, Ctx, Registry};

/// The settings module holding the profile (the book's own settings, never a
/// feature module, so `setting.set` cannot reach them).
pub(crate) const MODULE: &str = "book";
const DESCRIPTION_KEY: &str = "book.description";
const ICON_KEY: &str = "book.icon";
const IMAGE_KEY: &str = "book.icon_image";
const COLOR_KEY: &str = "book.color";

/// Longest book name and description, in characters.
pub(crate) const MAX_NAME: usize = 80;
pub(crate) const MAX_DESCRIPTION: usize = 200;
/// Largest picture file accepted for an icon.
pub(crate) const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
/// Stored icon pictures are this many pixels square.
pub(crate) const IMAGE_SIDE: u32 = 128;

const IMAGE_REFUSED: &str = "Choose a PNG or JPEG picture up to 2 MB.";

/// The symbols an icon can show (MoneyKeep's own drawings).
pub const SYMBOLS: [&str; 16] = [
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

/// The tile colours, in the order the default colour indexes them.
pub const COLORS: [&str; 10] = [
    "teal", "blue", "indigo", "purple", "rose", "red", "orange", "amber", "green", "slate",
];

pub(crate) fn register(r: &mut Registry) {
    r.add(
        "book.update_profile",
        "Change the book's name, description, icon (letter or symbol) or tile colour; only the given fields change, and renaming never renames the file",
        true,
        update_profile,
    );
    r.add(
        "book.set_icon_image",
        "Use a picture (PNG or JPEG, at most 2 MB) as the book's icon; it is cropped to a square and stored at 128 × 128",
        true,
        set_icon_image,
    );
    r.add(
        "book.clear_icon_image",
        "Remove the book's icon picture; the icon returns to the default letter",
        true,
        clear_icon_image,
    );
}

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::Coded {
        code: "invalid_args",
        message: message.into(),
    }
}

/// The default icon letter: the name's first character, upper-cased.
fn default_letter(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_owned())
}

/// The default colour: index (sum of the name's character codes) mod 10.
pub(crate) fn default_color(name: &str) -> &'static str {
    let sum = name
        .chars()
        .fold(0u64, |acc, c| acc.wrapping_add(u64::from(u32::from(c))));
    let i = usize::try_from(sum % 10).unwrap_or(0);
    COLORS.get(i).copied().unwrap_or("teal")
}

/// The profile fields `book.info` adds to the book record.
pub(crate) fn profile_json(ctx: &Ctx<'_>, name: &str) -> CommandResult<Value> {
    let description = ctx
        .tx
        .get_setting(MODULE, DESCRIPTION_KEY)?
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let color = ctx
        .tx
        .get_setting(MODULE, COLOR_KEY)?
        .and_then(|v| v.as_str().map(str::to_owned))
        .filter(|c| COLORS.contains(&c.as_str()))
        .unwrap_or_else(|| default_color(name).to_owned());
    let stored = ctx.tx.get_setting(MODULE, ICON_KEY)?;
    let image = ctx
        .tx
        .get_setting(MODULE, IMAGE_KEY)?
        .and_then(|v| v.as_str().map(str::to_owned));
    let icon = match stored.as_ref().map(|v| (v["kind"].as_str(), v)) {
        Some((Some("symbol"), v)) if v["symbol"].as_str().is_some() => {
            json!({"kind": "symbol", "symbol": v["symbol"]})
        }
        Some((Some("letter"), v)) if v["text"].as_str().is_some() => {
            json!({"kind": "letter", "text": v["text"]})
        }
        Some((Some("image"), _)) if image.is_some() => {
            json!({"kind": "image", "image_png_base64": image})
        }
        _ => json!({"kind": "letter", "text": default_letter(name)}),
    };
    Ok(json!({"description": description, "icon": icon, "color": color}))
}

/// Clean user text (input-safety.md R3: control, bidirectional and invisible
/// characters removed, line breaks become spaces, NFC, trimmed) without cutting it.
fn clean(text: &str) -> String {
    mk_core::text::clean(text, usize::MAX).text
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IconArg {
    /// `letter` or `symbol` (pictures are set with `book.set_icon_image`).
    kind: String,
    /// For `letter`: 1–2 characters, shown upper-cased.
    #[serde(default)]
    text: Option<String>,
    /// For `symbol`: one of house, church, briefcase, shop, building, piggy-bank,
    /// wallet, chart, heart, star, leaf, car, tools, graduation-cap, people, paw.
    #[serde(default)]
    symbol: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ProfileArgs {
    /// The book's name: 1–80 characters.
    #[serde(default)]
    name: Option<String>,
    /// Plain text, at most 200 characters; line breaks become spaces.
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon: Option<IconArg>,
    /// One of teal, blue, indigo, purple, rose, red, orange, amber, green, slate.
    #[serde(default)]
    color: Option<String>,
}

fn validated_icon(icon: &IconArg) -> CommandResult<Value> {
    match icon.kind.as_str() {
        "letter" => {
            let text = clean(icon.text.as_deref().unwrap_or_default());
            let n = text.chars().count();
            if n == 0 {
                return Err(refused("Type a letter for the icon."));
            }
            if n > 2 {
                return Err(refused("The icon letter can be at most 2 characters."));
            }
            Ok(json!({"kind": "letter", "text": text.to_uppercase()}))
        }
        "symbol" => {
            let symbol = icon.symbol.as_deref().unwrap_or_default().trim();
            if !SYMBOLS.contains(&symbol) {
                return Err(refused(format!(
                    "Unknown symbol {symbol:?}; choose one of {}.",
                    SYMBOLS.join(", ")
                )));
            }
            Ok(json!({"kind": "symbol", "symbol": symbol}))
        }
        "image" => Err(refused(
            "Set a picture with book.set_icon_image; the icon kind here is letter or symbol.",
        )),
        other => Err(refused(format!(
            "Unknown icon kind {other:?}; use letter or symbol."
        ))),
    }
}

fn update_profile(ctx: &Ctx<'_>, a: ProfileArgs) -> CommandResult<Value> {
    // Validate every given field before changing anything.
    let name = match &a.name {
        Some(n) => {
            let n = clean(n);
            let count = n.chars().count();
            if count == 0 {
                return Err(refused("Give the book a name."));
            }
            if count > MAX_NAME {
                return Err(refused(format!(
                    "The book name can be at most {MAX_NAME} characters."
                )));
            }
            Some(n)
        }
        None => None,
    };
    let description = match &a.description {
        Some(d) => {
            let d = clean(d);
            if d.chars().count() > MAX_DESCRIPTION {
                return Err(refused(format!(
                    "The description can be at most {MAX_DESCRIPTION} characters."
                )));
            }
            Some(d)
        }
        None => None,
    };
    let icon = a.icon.as_ref().map(validated_icon).transpose()?;
    let color = match &a.color {
        Some(c) => {
            let c = c.trim();
            if !COLORS.contains(&c) {
                return Err(refused(format!(
                    "Unknown colour {c:?}; choose one of {}.",
                    COLORS.join(", ")
                )));
            }
            Some(c.to_owned())
        }
        None => None,
    };
    if let Some(n) = &name {
        ctx.save_book_name(n)?;
    }
    if let Some(d) = &description {
        let v = (!d.is_empty()).then(|| json!(d));
        ctx.save_setting(MODULE, DESCRIPTION_KEY, v.as_ref())?;
    }
    if let Some(i) = &icon {
        ctx.save_setting(MODULE, ICON_KEY, Some(i))?;
        ctx.save_setting(MODULE, IMAGE_KEY, None)?;
    }
    if let Some(c) = &color {
        ctx.save_setting(MODULE, COLOR_KEY, Some(&json!(c)))?;
    }
    ctx.quiet_noop.set(true);
    info_json(ctx)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImageArgs {
    /// The PNG or JPEG file, base64 (at most 2 MB).
    content_base64: String,
}

/// Decode, centre-crop, scale and re-encode an icon picture.
pub(crate) fn icon_png(bytes: &[u8]) -> CommandResult<Vec<u8>> {
    let rgb =
        mk_import::image::decode_image(bytes, MAX_IMAGE_BYTES, mk_import::image::MAX_ICON_SIDE)
            .map_err(|_| refused(IMAGE_REFUSED))?;
    let square =
        mk_import::image::square_thumbnail(&rgb, IMAGE_SIDE).map_err(|_| refused(IMAGE_REFUSED))?;
    mk_import::image::encode_png(&square).map_err(|_| refused(IMAGE_REFUSED))
}

fn set_icon_image(ctx: &Ctx<'_>, a: ImageArgs) -> CommandResult<Value> {
    let b64 = base64::engine::general_purpose::STANDARD;
    // Base64 of 2 MB is under 2.8 MB; anything far larger is refused before decoding.
    if a.content_base64.len() > MAX_IMAGE_BYTES / 3 * 4 + 16 {
        return Err(refused(IMAGE_REFUSED));
    }
    let bytes = b64
        .decode(a.content_base64.trim())
        .map_err(|_| refused(IMAGE_REFUSED))?;
    let png = icon_png(&bytes)?;
    // The audit entry records the file's size, not its content.
    *ctx.audit_args.borrow_mut() = Some(json!({"bytes": bytes.len()}));
    ctx.save_setting(MODULE, IMAGE_KEY, Some(&json!(b64.encode(&png))))?;
    ctx.save_setting(MODULE, ICON_KEY, Some(&json!({"kind": "image"})))?;
    info_json(ctx)
}

fn clear_icon_image(ctx: &Ctx<'_>, _: NoArgs) -> CommandResult<Value> {
    let current = ctx.tx.get_setting(MODULE, ICON_KEY)?;
    if current.as_ref().and_then(|v| v["kind"].as_str()) == Some("image") {
        ctx.save_setting(MODULE, ICON_KEY, None)?;
    }
    ctx.save_setting(MODULE, IMAGE_KEY, None)?;
    ctx.quiet_noop.set(true);
    info_json(ctx)
}

/// `book.info`: the book record, its opening-balances account and its profile.
pub(crate) fn info_json(ctx: &Ctx<'_>) -> CommandResult<Value> {
    let info = ctx.tx.info()?;
    let profile = profile_json(ctx, &info.name)?;
    let mut v = serde_json::to_value(&info)?;
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "opening_balances_account".into(),
            json!(ctx.tx.opening_account_id()?),
        );
        o.insert("chart".into(), crate::chart::info(ctx)?);
        if let Some(p) = profile.as_object() {
            for (k, val) in p {
                o.insert(k.clone(), val.clone());
            }
        }
    }
    Ok(v)
}
