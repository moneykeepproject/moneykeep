//! Bonds and CDs from a feed that does not say how it counts them
//! (investments-cds.md part C): turning staged rows and positions into face amounts
//! and prices per 100, remembering the way of counting per connection and security,
//! reading rate and maturity from descriptions, and the Attention lines for bonds and
//! CDs recorded as Stock.

use std::collections::HashMap;

use mk_core::currency::format_amount;
use mk_core::{Date, Decimal};
use mk_import::bonds::{self, Way};
use mk_import::{InvAction, Position};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::accounts::Chart;
use crate::import::{BatchDoc, SectionDoc};
use crate::inv_import::{InvRowDoc, NewSec, SecRes};
use crate::investments::{Security, SecurityKind, sec_account_of, securities};
use crate::{CommandResult, Ctx};

const MODULE: &str = "core";

fn way_key(conn: &str, security: &str) -> String {
    format!("feed.bond_way.{conn}.{security}")
}

fn hint_key(security: &str) -> String {
    format!("feed.bond_hint.{security}")
}

/// A number in a sentence: "25,000".
fn number(d: Decimal) -> String {
    let text = format_amount(d.normalize(), None);
    let (whole, rest) = match text.split_once('.') {
        Some((w, r)) => (w, format!(".{r}")),
        None => (text.as_str(), String::new()),
    };
    let digits = whole.chars().filter(char::is_ascii_digit).count();
    let mut out = String::new();
    let mut left = digits;
    for c in whole.chars() {
        if c.is_ascii_digit() {
            if left != digits && left % 3 == 0 {
                out.push(',');
            }
            left -= 1;
        }
        out.push(c);
    }
    out + &rest
}

/// A price in a sentence, with at least two decimals.
fn price_text(d: Decimal) -> String {
    let d = d.normalize();
    if mk_core::currency::decimal_places(d) < 2 {
        format_amount(d, Some(2))
    } else {
        format_amount(d, None)
    }
}

pub(crate) fn is_debt(kind: SecurityKind) -> bool {
    matches!(kind, SecurityKind::Bond | SecurityKind::Cd)
}

/// The way of counting remembered for a security of the book on a connection.
pub(crate) fn remembered(
    ctx: &Ctx<'_>,
    conn: Option<&str>,
    security: Option<&str>,
) -> CommandResult<Option<Way>> {
    let (Some(c), Some(s)) = (conn, security) else {
        return Ok(None);
    };
    Ok(ctx
        .tx
        .get_setting(MODULE, &way_key(c, s))?
        .and_then(|v| serde_json::from_value(v).ok()))
}

pub(crate) fn remember(ctx: &Ctx<'_>, conn: &str, security: &str, way: Way) -> CommandResult<()> {
    if remembered(ctx, Some(conn), Some(security))? == Some(way) {
        return Ok(());
    }
    ctx.save_setting(MODULE, &way_key(conn, security), Some(&json!(way)))
}

/// How a security's quantity and price are kept.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Kept {
    pub kind: SecurityKind,
    /// Dollars of face in one unit of the book.
    pub face_per_unit: Decimal,
}

/// The kind and face per unit a source security has, resolved or proposed.
pub(crate) fn kept(res: &SecRes, all: &[Security]) -> Kept {
    let book = res
        .security
        .as_ref()
        .and_then(|id| all.iter().find(|s| s.id == *id));
    Kept {
        kind: crate::inv_import::kind_of_res(res, all),
        face_per_unit: book
            .and_then(|s| s.bond.as_ref())
            .map_or(Decimal::ONE, |b| b.face_per_unit),
    }
}

/// Put a row's figures back as the source gives them for shares.
pub(crate) fn reset(r: &mut InvRowDoc) {
    let row = &mut r.row;
    if let Some(c) = &mut row.counted {
        row.quantity = c.quantity;
        row.price = c.row_price;
        row.amount = c.row_amount;
        row.basis = c.basis;
        c.way = None;
        c.unknown = false;
    }
}

/// Read a row of a bond or CD as a face amount and a price per 100. `known`: the way
/// of counting so far. Notes and `needs_review` are set for what must be checked.
pub(crate) fn convert(r: &mut InvRowDoc, kept: Kept, known: Option<Way>) {
    let action = r.row.action;
    let trade = matches!(
        action,
        InvAction::Buy | InvAction::Sell | InvAction::Reinvest
    );
    let moved = matches!(action, InvAction::SharesIn | InvAction::SharesOut);
    let told = action == InvAction::Unsupported;
    if !is_debt(kept.kind) || !(trade || moved || told) {
        return;
    }
    let Some(sent) = r.row.counted.clone() else {
        return;
    };
    let some = |d: Option<Decimal>| d.filter(|x| !x.is_zero());
    let (units, price, amount) = (some(sent.units), some(sent.price), some(sent.amount));
    // The amount without the fee: a purchase paid it on top, a sale had it taken off.
    let fee = r.row.commission;
    let net = amount.and_then(|a| match action {
        InvAction::Sell => a.checked_add(fee),
        InvAction::Buy | InvAction::Reinvest => a.checked_sub(fee),
        _ => Some(a),
    });
    let given = r.overrides.face.zip(r.overrides.price);
    let mut changed = false;
    // (way, face, price per 100)
    let read: Option<(Option<Way>, Decimal, Option<Decimal>)> = if let Some((face, p)) = given {
        let way = units.and_then(|u| bonds::way_for_face(u, face, price));
        Some((way, face, Some(p)))
    } else if let Some(units) = units {
        let fits = match (price, net) {
            (Some(p), Some(n)) if !told => bonds::fitting(units, p, n),
            _ => Vec::new(),
        };
        let same = |w: &&Way| known.is_some_and(|k| k.face_of_unit() == w.face_of_unit());
        let way = match fits.iter().find(same).or_else(|| fits.first()) {
            Some(w) => {
                changed = known.is_some_and(|k| k.face_of_unit() != w.face_of_unit());
                Some(*w)
            }
            // Units, price and amount that agree in no way can't be read.
            None if trade && price.is_some() && net.is_some() => None,
            None if trade || told => known.map(|k| k.at(price)),
            None => {
                let m = sent.moved.as_ref();
                let p = price.or_else(|| m.and_then(|m| some(m.price)));
                known.map(|k| k.at(p)).or_else(|| {
                    let p = p?;
                    // The whole holding may tell what a part of it doesn't.
                    bonds::by_price(units, p)
                        .or_else(|| bonds::by_price(m.and_then(|m| m.units)?, p))
                })
            }
        };
        way.and_then(|w| {
            let face = w.face(units)?;
            let p = match (price, net) {
                (Some(p), _) => w.price(p),
                (None, Some(n)) if trade => n
                    .checked_mul(Decimal::ONE_HUNDRED)
                    .and_then(|x| x.checked_div(face))
                    .map(|x| x.round_dp(6).normalize()),
                _ => None,
            };
            Some((Some(w), face, p))
        })
    } else {
        None
    };
    let Some((way, face, per100)) = read else {
        if told {
            return;
        }
        let shown =
            |d: Option<Decimal>, f: fn(Decimal) -> String| d.map_or_else(|| "none".to_owned(), f);
        r.needs_review = true;
        r.notes.push(format!(
            "MoneyKeep can't tell how this bond or CD is counted. The source sent units {}, price {}, amount {}",
            shown(units, number),
            shown(price, price_text),
            shown(amount, |a| format_amount(a, Some(2))),
        ));
        r.row.quantity = None;
        r.row.price = None;
        if let Some(c) = &mut r.row.counted {
            c.unknown = true;
        }
        return;
    };
    let quantity = face
        .checked_div(kept.face_per_unit)
        .map_or(face, |q| q.normalize());
    r.row.quantity = Some(quantity);
    r.row.price = per100;
    if let Some(c) = &mut r.row.counted {
        c.way = way;
    }
    if told {
        return;
    }
    if !quantity.fract().is_zero() && kept.face_per_unit != Decimal::ONE {
        r.needs_review = true;
        r.notes.push(format!(
            "A face amount of {} is not a whole number of bonds of {}",
            number(face),
            number(kept.face_per_unit)
        ));
    }
    if changed {
        r.needs_review = true;
        r.notes.push(
            "The source counts this bond or CD in another way than before: check the face amount"
                .into(),
        );
    }
    if trade && let Some(expected) = per100.and_then(|p| bonds::worth(face, p)) {
        match net {
            Some(n) => {
                let gap = expected.checked_sub(n).map(|d| d.abs()).unwrap_or_default();
                if gap > Decimal::new(5, 2) && given.is_none() {
                    r.needs_review = true;
                    r.notes.push(format!(
                        "The amount differs from quantity × price by {}. It may include accrued interest.",
                        format_amount(gap, Some(2))
                    ));
                }
            }
            // No amount was sent: what the trade comes to.
            None => {
                r.row.amount = match action {
                    InvAction::Sell => expected.checked_sub(fee),
                    _ => expected.checked_add(fee),
                }
                .map(|a| a.round_dp(2));
            }
        }
    }
    if action == InvAction::SharesIn
        && let Some(m) = &sent.moved
    {
        r.row.basis = way
            .and_then(|w| bonds::moved_basis(w, face, m))
            .map(|b| b.round_dp(2));
        if r.row.basis.is_none() && r.overrides.basis.is_none() {
            r.needs_review = true;
            r.notes.push("Enter what this bond or CD cost".into());
        }
    }
}

/// The ways the rows an import will record give, by (section, source key).
pub(crate) fn ways_of(rows: &[InvRowDoc]) -> HashMap<(usize, String), Way> {
    let mut list: Vec<&InvRowDoc> = rows
        .iter()
        .filter(|r| matches!(r.action.as_str(), "create" | "match"))
        .collect();
    list.sort_by_key(|r| (r.row.date, r.index));
    list.into_iter()
        .filter_map(|r| {
            let way = r.row.counted.as_ref()?.way?;
            Some(((r.section, r.row.security.clone()?), way))
        })
        .collect()
}

/// A position in the book's quantities; `None` when its way of counting is unknown.
/// `book`: the book's quantity in the account.
pub(crate) fn position(
    p: &Position,
    kept: Kept,
    known: Option<Way>,
    book: Decimal,
) -> Option<(Decimal, Option<Decimal>)> {
    if !p.uncounted || !is_debt(kept.kind) || p.quantity.is_zero() {
        return Some((p.quantity, p.price));
    }
    let way = known
        .map(|w| w.at(p.price))
        .or_else(|| {
            let face = book.checked_mul(kept.face_per_unit)?;
            bonds::way_for_face(p.quantity, face, p.price).filter(|_| !book.is_zero())
        })
        .or_else(|| bonds::by_price(p.quantity, p.price?))?;
    let q = way
        .face(p.quantity)?
        .checked_div(kept.face_per_unit)?
        .normalize();
    Some((q, p.price.and_then(|x| way.price(x))))
}

/// "Can't compare: SnapTrade reports 25 at 98.50".
pub(crate) fn cannot_compare(p: &Position) -> String {
    let at = p
        .price
        .map(|x| format!(" at {}", price_text(x)))
        .unwrap_or_default();
    format!(
        "Can't compare: SnapTrade reports {}{at}",
        number(p.quantity)
    )
}

/// Whether a feed calls a security a bond or CD that the book has as stock or other.
pub(crate) fn misfiled(res: &SecRes, kind: SecurityKind) -> bool {
    !res.source.guess
        && matches!(res.source.kind.as_deref(), Some("bond" | "cd"))
        && matches!(kind, SecurityKind::Stock | SecurityKind::Other)
}

/// The rate and maturity of a proposed bond or CD, from its description (C3).
pub(crate) fn describe(n: &mut NewSec, description: &str) {
    let d = bonds::details(description);
    match n.kind.as_str() {
        "cd" => {
            n.coupon_rate = d.rate;
            n.maturity = d.maturity;
        }
        // A bond's terms need both.
        "bond" if d.rate.is_some() && d.maturity.is_some() => {
            n.coupon_rate = d.rate;
            n.maturity = d.maturity;
            n.payments_per_year = Some(2);
        }
        _ => {}
    }
}

// ----- recorded as Stock (C4) ------------------------------------------------------------

/// A bond or CD of a feed that the book has as stock or other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Hint {
    /// `bond` or `cd`.
    kind: String,
    #[serde(default)]
    coupon_rate: Option<Decimal>,
    #[serde(default)]
    maturity: Option<Date>,
    /// The face amount the feed's figures give, and the account it is held in.
    #[serde(default)]
    face: Option<Decimal>,
    #[serde(default)]
    account: Option<mk_core::AccountId>,
    #[serde(default)]
    dismissed: bool,
}

fn hint_of(ctx: &Ctx<'_>, security: &str) -> CommandResult<Option<Hint>> {
    Ok(ctx
        .tx
        .get_setting(MODULE, &hint_key(security))?
        .and_then(|v| serde_json::from_value(v).ok()))
}

/// Note a feed's bonds and CDs that the book has as stock or other.
pub(crate) fn note_misfiled(
    ctx: &Ctx<'_>,
    batch: &BatchDoc,
    rows: &[InvRowDoc],
) -> CommandResult<()> {
    let all = securities(ctx)?;
    for sec in &batch.sections {
        for res in &sec.securities {
            let Some(s) = res
                .security
                .as_ref()
                .and_then(|id| all.iter().find(|s| s.id == *id))
            else {
                continue;
            };
            if !misfiled(res, s.kind) {
                continue;
            }
            let old = hint_of(ctx, &s.id)?;
            let d = bonds::details(res.source.name.as_deref().unwrap_or_default());
            let face = face_told(sec, rows, &res.source.key);
            let new = Hint {
                kind: res.source.kind.clone().unwrap_or_default(),
                coupon_rate: d.rate,
                maturity: d.maturity,
                // An activity told it once; later syncs may only list the position.
                face: face.or(old.as_ref().and_then(|h| h.face)),
                account: sec.account,
                dismissed: old.as_ref().is_some_and(|h| h.dismissed),
            };
            if old.as_ref() != Some(&new) {
                ctx.save_setting(MODULE, &hint_key(&s.id), Some(&json!(new)))?;
            }
        }
    }
    Ok(())
}

/// The face amount held, as a feed's own figures give it.
fn face_told(sec: &SectionDoc, rows: &[InvRowDoc], key: &str) -> Option<Decimal> {
    let p = sec.positions.iter().find(|p| p.security == key)?;
    let from_row = rows
        .iter()
        .rev()
        .filter(|r| r.section == sec.index && r.row.security.as_deref() == Some(key))
        .find_map(|r| {
            let c = r.row.counted.as_ref()?;
            let net = match r.row.action {
                InvAction::Buy => c.amount?.checked_sub(r.row.commission)?,
                InvAction::Sell => c.amount?.checked_add(r.row.commission)?,
                _ => return None,
            };
            bonds::fitting(c.units?, c.price?, net).first().copied()
        });
    from_row
        .or_else(|| bonds::by_price(p.quantity, p.price?))?
        .face(p.quantity)
}

/// The Attention lines: label, target (Edit security with the details filled in) and
/// the arguments that dismiss the line.
pub(crate) fn attention(ctx: &Ctx<'_>) -> CommandResult<Vec<(String, Value, Value)>> {
    let mut out = Vec::new();
    let mut chart = None;
    for s in securities(ctx)? {
        if !matches!(s.kind, SecurityKind::Stock | SecurityKind::Other) {
            continue;
        }
        let Some(h) = hint_of(ctx, &s.id)?.filter(|h| !h.dismissed) else {
            continue;
        };
        let word = if h.kind == "cd" { "CD" } else { "bond" };
        let was = if s.kind == SecurityKind::Other {
            "Other"
        } else {
            "Stock"
        };
        if chart.is_none() {
            chart = Some(Chart::load(ctx)?);
        }
        let held = match (&chart, h.account) {
            (Some(c), Some(a)) => match sec_account_of(c, a, &s.symbol) {
                Some(acc) => Some(
                    ctx.tx
                        .posted_splits(None)?
                        .iter()
                        .filter(|r| r.account == acc)
                        .fold(Decimal::ZERO, |t, r| t.checked_add(r.quantity).unwrap_or(t)),
                ),
                None => None,
            },
            _ => None,
        };
        let warning = match (held, h.face) {
            (Some(q), Some(f)) if !q.is_zero() && q != f => Some(format!(
                "MoneyKeep has {}; SnapTrade's figures suggest a face amount of {}. Correct the purchase first.",
                number(q),
                number(f)
            )),
            _ => None,
        };
        out.push((
            format!("{} looks like a {word} but is recorded as {was}", s.name),
            json!({
                "screen": "edit_security", "security": s.id, "kind": h.kind,
                "coupon_rate": h.coupon_rate.map(|r| r.normalize().to_string()),
                "maturity": h.maturity, "warning": warning,
            }),
            json!({"command": "inv.dismiss_kind_hint", "security": s.id}),
        ));
    }
    Ok(out)
}

/// Don't show a security's line again.
pub(crate) fn dismiss(ctx: &Ctx<'_>, security: &str) -> CommandResult<bool> {
    let Some(mut h) = hint_of(ctx, security)?.filter(|h| !h.dismissed) else {
        return Ok(false);
    };
    h.dismissed = true;
    ctx.save_setting(MODULE, &hint_key(security), Some(&json!(h)))?;
    Ok(true)
}
