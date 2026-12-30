//! Typed values of the History page: exact amounts and ISO dates that the app formats
//! (history-page.md, "Commands"), and small readers of record copies.

use mk_core::Decimal;
use mk_core::currency::{format_amount, grouped, minor_units};
use mk_core::text::clean;
use serde_json::{Value, json};

/// The longest text shown in the Details line.
const SHORT: usize = 40;
/// The longest text shown anywhere on the page.
const LONG: usize = 4000;

/// One value of a record.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    None,
    Text(String),
    /// An amount with its currency when that isn't the book's.
    Amount(Decimal, u32, Option<String>),
    /// A quantity, price, rate or count, as it reads.
    Number(String),
    Date(String),
    Flag(bool),
}

impl Val {
    /// Text on one line, without control characters; nothing for empty text.
    pub fn text(t: &str) -> Val {
        let t = clean(t, LONG).text;
        if t.is_empty() {
            Val::None
        } else {
            Val::Text(t)
        }
    }

    pub fn date(t: &str) -> Val {
        match t.get(..10).unwrap_or(t).parse::<mk_core::Date>() {
            Ok(d) => Val::Date(d.to_string()),
            Err(_) => Val::text(t),
        }
    }

    pub fn count(n: usize) -> Val {
        Val::Number(grouped(&n.to_string()))
    }

    pub fn is_none(&self) -> bool {
        *self == Val::None
    }

    pub fn is_zero(&self) -> bool {
        matches!(self, Val::Amount(d, ..) if d.is_zero())
    }

    /// The same value for the Details line: long text is cut with "…".
    pub fn short(self) -> Val {
        match self {
            Val::Text(t) if t.chars().count() > SHORT => {
                let cut: String = t.chars().take(SHORT).collect();
                Val::Text(format!("{}…", cut.trim_end()))
            }
            v => v,
        }
    }

    pub fn json(&self) -> Value {
        match self {
            Val::None => json!({"type": "none"}),
            Val::Text(t) => json!({"type": "text", "text": t}),
            Val::Amount(d, places, currency) => {
                let amount = format_amount(*d, Some(*places));
                let text = grouped(&amount);
                json!({"type": "amount", "amount": amount, "text": text, "currency": currency})
            }
            Val::Number(t) => json!({"type": "number", "text": t}),
            Val::Date(d) => json!({"type": "date", "date": d}),
            Val::Flag(b) => json!({"type": "flag", "value": b}),
        }
    }
}

/// One part of a Details line; the parts are joined with " · ".
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Part {
    Value(Val),
    /// A value with a word before it: "cash 500.00".
    Labelled(&'static str, Val),
    /// "25 at 41.20".
    At(Val, Val),
    /// A field that changed: "amount 45.20 → 52.40".
    Change(String, Val, Val),
    /// From the first to the last date.
    Dates(String, String),
}

impl Part {
    pub fn text(t: &str) -> Part {
        Part::Value(Val::text(t).short())
    }

    /// Words of the program itself ("5 transactions").
    pub fn say(t: impl Into<String>) -> Part {
        Part::Value(Val::Text(t.into()))
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Part::Value(Val::None) | Part::Labelled(_, Val::None))
    }

    pub fn json(&self) -> Value {
        match self {
            Part::Value(v) => v.json(),
            Part::Labelled(label, v) => {
                json!({"type": "labelled", "label": label, "value": v.json()})
            }
            Part::At(quantity, price) => {
                json!({"type": "at", "quantity": quantity.json(), "price": price.json()})
            }
            Part::Change(field, before, after) => {
                json!({"type": "change", "field": field, "before": before.json(), "after": after.json()})
            }
            Part::Dates(from, to) => json!({"type": "dates", "from": from, "to": to}),
        }
    }
}

/// A text field of a JSON object ("" when missing or not text).
pub(crate) fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or_default()
}

pub(crate) fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// A decimal field, stored as text or as a number.
pub(crate) fn decimal(v: Option<&Value>) -> Option<Decimal> {
    match v? {
        Value::String(t) => t.trim().parse().ok(),
        Value::Number(n) => n.to_string().parse().ok(),
        _ => None,
    }
}

/// An amount in `currency`; `book` is the book's currency.
pub(crate) fn amount(d: Decimal, currency: &str, book: &str) -> Val {
    let other = (!currency.is_empty() && currency != book).then(|| clean(currency, 16).text);
    let code = if currency.is_empty() { book } else { currency };
    Val::Amount(d, minor_units(code), other)
}

/// A quantity without trailing zeros, or a price as it is stored.
pub(crate) fn quantity(v: Option<&Value>) -> Val {
    decimal(v).map_or(Val::None, |d| {
        Val::Number(grouped(&d.normalize().to_string()))
    })
}

pub(crate) fn price(v: Option<&Value>) -> Val {
    decimal(v).map_or(Val::None, |d| {
        Val::Number(grouped(&format_amount(d, Some(2))))
    })
}

pub(crate) fn percent(v: Option<&Value>) -> Val {
    decimal(v).map_or(Val::None, |d| Val::Number(format!("{}%", d.normalize())))
}

/// A stored code as words: "bank_transfer" → "bank transfer".
pub(crate) fn words(code: &str) -> String {
    clean(&code.replace(['_', '-'], " "), 60).text
}

/// A stored code as a value: "bank_transfer" → "Bank transfer".
pub(crate) fn code(t: &str) -> Val {
    let w = words(t);
    let mut c = w.chars();
    match c.next() {
        Some(f) => Val::Text(f.to_uppercase().collect::<String>() + c.as_str()),
        None => Val::None,
    }
}

/// Whole numbers of five digits or more keep only their last four: bank account
/// numbers that a bank puts into an account's name.
pub(crate) fn mask_numbers(t: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let n = run.chars().count();
        if n > 4 {
            out.push_str("****");
            out.extend(run.chars().skip(n - 4));
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in t.chars() {
        if c.is_ascii_digit() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// "3 lines", "1 line".
pub(crate) fn counted(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        grouped(&n.to_string()),
        if n == 1 { one } else { many }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_numbers_keep_their_last_four_digits() {
        assert_eq!(
            mask_numbers("Savings 0012345678 (joint)"),
            "Savings ****5678 (joint)"
        );
        assert_eq!(mask_numbers("Everyday 1234"), "Everyday 1234");
        assert_eq!(mask_numbers("1234-567890"), "1234-****7890");
    }

    #[test]
    fn text_is_one_clean_line_and_cut_when_short() {
        assert_eq!(
            Val::text("<b>A</b>\r\n\u{202e}B"),
            Val::Text("<b>A</b> B".into())
        );
        let long = "x".repeat(50);
        assert_eq!(
            Val::text(&long).short(),
            Val::Text(format!("{}…", "x".repeat(40)))
        );
        assert_eq!(Val::text(" \n"), Val::None);
    }

    #[test]
    fn values_read_as_they_should() {
        let usd = amount("1030".parse().unwrap(), "USD", "USD").json();
        assert_eq!(usd["amount"], "1030.00");
        assert_eq!(usd["text"], "1,030.00");
        assert!(usd["currency"].is_null());
        assert_eq!(
            amount("5".parse().unwrap(), "EUR", "USD").json()["currency"],
            "EUR"
        );
        assert_eq!(code("bank_transfer"), Val::Text("Bank transfer".into()));
    }
}
