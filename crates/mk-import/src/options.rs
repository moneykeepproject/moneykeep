//! Option contracts named by a brokerage feed or an OFX file (connectivity-brokerage.md
//! revision 5, import-investments.md revision 5): the contract's terms, the OCC symbol
//! they are checked against, and the checks of a trade's amount.

use mk_core::{Date, Decimal};
use serde::{Deserialize, Serialize};

use crate::statement::InvRow;

/// The source names no contract MoneyKeep can read.
pub const NOT_SAID: &str = "The brokerage did not say which option this is";
/// The underlying is not a stock or ETF.
pub const KIND_UNSUPPORTED: &str = "Options on this kind of security are not supported yet";
/// Quantities are whole contracts.
pub const PART_CONTRACT: &str = "Part of a contract is not supported";
/// An activity without a quantity.
pub const NO_QUANTITY: &str = "The brokerage did not say how many contracts";
/// The contract's terms do not agree with its symbol, or with an option in the book.
pub const CHECK_CONTRACT: &str = "Check this contract";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionRight {
    Call,
    Put,
}

/// The terms of an option contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionContract {
    /// Source key of the underlying security.
    pub underlying: String,
    pub right: OptionRight,
    pub strike: Decimal,
    pub expiration: Date,
    /// Shares per contract.
    pub multiplier: Decimal,
}

/// An OCC option symbol: root, expiration `YYMMDD`, `C` or `P`, and the strike in
/// thousandths (8 digits). The root may be padded with spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occ {
    pub root: String,
    pub expiration: Date,
    pub right: OptionRight,
    pub strike: Decimal,
}

/// The symbol without its padding, upper case.
pub fn occ_compact(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

pub fn parse_occ(text: &str) -> Option<Occ> {
    let t = occ_compact(text);
    if !t.is_ascii() {
        return None;
    }
    let at = t.len().checked_sub(15).filter(|n| (1..=6).contains(n))?;
    let (root, rest) = t.split_at_checked(at)?;
    let digits = |a: usize, b: usize| {
        rest.get(a..b)
            .filter(|d| d.bytes().all(|c| c.is_ascii_digit()))
    };
    let expiration = Date::from_ymd(
        2000 + digits(0, 2)?.parse::<i32>().ok()?,
        digits(2, 4)?.parse().ok()?,
        digits(4, 6)?.parse().ok()?,
    )
    .ok()?;
    let right = match rest.get(6..7)? {
        "C" => OptionRight::Call,
        "P" => OptionRight::Put,
        _ => return None,
    };
    let strike = Decimal::new(digits(7, 15)?.parse().ok()?, 3).normalize();
    Some(Occ {
        root: root.to_owned(),
        expiration,
        right,
        strike,
    })
}

/// Whether an OCC root is this ticker (roots leave out punctuation: `BRKB` for
/// `BRK.B`).
pub fn root_is(root: &str, ticker: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_uppercase()
    };
    plain(root) == plain(ticker)
}

/// What a trade's quantity and amount must satisfy, before the books are looked at.
/// `signed` is the amount as sent, `buy` the side.
pub fn check_trade(r: &mut InvRow, multiplier: Decimal, signed: Option<Decimal>, buy: bool) {
    let gross = r
        .quantity
        .zip(r.price)
        .and_then(|(q, p)| q.checked_mul(p)?.checked_mul(multiplier))
        .map(|g| g.abs().round_dp(2));
    let review = |r: &mut InvRow, note: String| {
        r.needs_review = true;
        r.notes.push(note);
    };
    if let Some(a) = signed.filter(|a| !a.is_zero())
        && a.is_sign_positive() == buy
    {
        review(
            r,
            if buy {
                "The brokerage shows money coming in for this purchase: check the amount".into()
            } else {
                "The brokerage shows money going out for this sale: check the amount".into()
            },
        );
    }
    match (r.amount, gross) {
        (None, Some(g)) => {
            let net = if buy {
                g.checked_add(r.commission)
            } else {
                g.checked_sub(r.commission)
            };
            r.amount = net.map(|mut n| {
                n.rescale(2);
                n
            });
        }
        (Some(a), Some(g)) => {
            let one_percent = g.checked_mul(Decimal::new(1, 2)).unwrap_or_default();
            let room = r
                .commission
                .checked_add(one_percent.max(Decimal::ONE))
                .unwrap_or(Decimal::ONE);
            if g.checked_sub(a).is_none_or(|d| d.abs() > room) {
                let q = r.quantity.unwrap_or_default().normalize();
                let s = if q == Decimal::ONE { "" } else { "s" };
                review(
                    r,
                    format!("The amount does not fit {q} contract{s} at this price"),
                );
            }
        }
        (None, None) => review(r, "The brokerage gave no amount for this trade".into()),
        (Some(_), None) => {}
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn occ_symbols_with_and_without_padding() {
        let a = parse_occ("AAPL  261218C00200000").unwrap();
        assert_eq!(a, parse_occ("AAPL261218C00200000").unwrap());
        assert_eq!(a.root, "AAPL");
        assert_eq!(a.expiration.to_string(), "2026-12-18");
        assert_eq!(a.strike.to_string(), "200");
        assert_eq!(
            parse_occ("SPY 270115P00452500").unwrap().strike.to_string(),
            "452.5"
        );
        for bad in [
            "",
            "AAPL",
            "EXCPX",
            "AAPL261318C00200000",
            "261218C00200000",
        ] {
            assert_eq!(parse_occ(bad), None, "{bad}");
        }
        assert!(root_is("BRKB", "BRK.B"));
        assert!(!root_is("AAPL1", "AAPL"));
    }
}
