//! Bonds and CDs from a source that does not say how it counts them
//! (investments-cds.md part C): which descriptions look like a CD, the rate and
//! maturity written in a description, and how units and prices become a face amount
//! and a price per 100 of face. Pure.

use mk_core::{Date, Decimal};
use serde::{Deserialize, Serialize};

/// The largest rate read from a description, in percent.
const MAX_RATE: i64 = 25;
/// Units from which a price between 2 and 500 is taken as per 100 of face.
const FACE_UNITS: i64 = 1_000;

/// A CUSIP: nine letters or digits, at least one digit, the last the check digit.
pub fn is_cusip(s: &str) -> bool {
    let s = s.trim().to_ascii_uppercase();
    if s.len() != 9 || !s.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut sum = 0;
    for (i, c) in s.chars().take(8).enumerate() {
        // Letters count from 10 (A) to 35 (Z); every second value is doubled.
        let Some(mut v) = c.to_digit(36) else {
            return false;
        };
        if i % 2 == 1 {
            v *= 2;
        }
        sum += v / 10 + v % 10;
    }
    s.chars().last().and_then(|c| c.to_digit(10)) == Some((10 - sum % 10) % 10)
}

/// Whether a description names a certificate of deposit: `CD` or `CDS` with no letter
/// next to it, or the words in full.
pub fn looks_like_cd(description: &str) -> bool {
    if description
        .to_ascii_lowercase()
        .contains("certificate of deposit")
    {
        return true;
    }
    // Digits, spaces and signs separate words here: "4.35%27CD FDIC" names a CD.
    description
        .split(|c: char| !c.is_alphabetic())
        .any(|w| matches!(w, "CD" | "CDS"))
}

/// The rate and maturity written in a description.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Details {
    pub rate: Option<Decimal>,
    pub maturity: Option<Date>,
}

/// The value found when every one found is the same.
fn only<T: PartialEq>(found: Vec<T>) -> Option<T> {
    let mut it = found.into_iter();
    let first = it.next()?;
    it.all(|x| x == first).then_some(first)
}

/// Read a rate ("4.35%") and a maturity ("DUE 04/15/27") from a description. Each is
/// given only when exactly one value is found.
pub fn details(description: &str) -> Details {
    let text = description.to_ascii_uppercase();
    let mut rates = Vec::new();
    for (i, _) in text.match_indices('%') {
        let before = text.get(..i).unwrap_or_default();
        let from = before
            .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map_or(0, |k| k + 1);
        // `rfind` gives a character's first byte; step over a longer character.
        let number = before
            .get(from..)
            .unwrap_or_default()
            .trim_start_matches(|c: char| !c.is_ascii_digit() && c != '.');
        if number.starts_with('.') || number.ends_with('.') {
            continue;
        }
        if let Ok(r) = number.parse::<Decimal>()
            && r.scale() <= 4
            && r <= Decimal::from(MAX_RATE)
        {
            rates.push(r.normalize());
        }
    }
    let mut dates = Vec::new();
    for word in ["DUE", "MATURES", "MAT"] {
        for (i, _) in text.match_indices(word) {
            let joined = text
                .get(..i)
                .and_then(|b| b.chars().next_back())
                .is_some_and(|c| c.is_ascii_alphanumeric());
            let rest = text.get(i + word.len()..).unwrap_or_default();
            if !joined && let Some(d) = leading_date(rest) {
                dates.push(d);
            }
        }
    }
    Details {
        rate: only(rates),
        maturity: only(dates),
    }
}

/// `MM/DD/YY` or `MM/DD/YYYY` at the start, after spaces or punctuation.
fn leading_date(text: &str) -> Option<Date> {
    let text = text.trim_start_matches([' ', ':', '.']);
    let run = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    let mut parts = [0_u32; 3];
    let mut rest = text;
    for (i, slot) in parts.iter_mut().enumerate() {
        let n = run(rest);
        let ok = if i == 2 {
            n == 2 || n == 4
        } else {
            n == 1 || n == 2
        };
        if !ok {
            return None;
        }
        *slot = rest.get(..n)?.parse().ok()?;
        if i == 2 && n == 2 {
            *slot += 2000;
        }
        rest = rest.get(n..)?;
        if i < 2 {
            rest = rest.strip_prefix('/')?;
        }
    }
    let [m, d, y] = parts;
    Date::from_ymd(
        i32::try_from(y).ok()?,
        u8::try_from(m).ok()?,
        u8::try_from(d).ok()?,
    )
    .ok()
}

/// How a source counts a bond or CD and prices it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Units are dollars of face, the price per 100.
    Face,
    /// Units are 1,000-dollar bonds, the price per 100.
    Thousands,
    /// Units are dollars of face, the price per 1.
    FacePerOne,
    /// Units are 1,000-dollar bonds, the price that of one bond.
    ThousandsInDollars,
    /// Units are 100 dollars of face, the price that of one unit.
    Hundreds,
}

/// In the order they are tried.
const WAYS: [Way; 5] = [
    Way::Face,
    Way::Thousands,
    Way::FacePerOne,
    Way::ThousandsInDollars,
    Way::Hundreds,
];

impl Way {
    /// Dollars of face in one unit.
    pub fn face_of_unit(self) -> Decimal {
        match self {
            Way::Face | Way::FacePerOne => Decimal::ONE,
            Way::Thousands | Way::ThousandsInDollars => Decimal::ONE_THOUSAND,
            Way::Hundreds => Decimal::ONE_HUNDRED,
        }
    }

    pub fn face(self, units: Decimal) -> Option<Decimal> {
        units
            .checked_mul(self.face_of_unit())
            .map(|f| f.normalize())
    }

    /// The price per 100 of face.
    pub fn price(self, price: Decimal) -> Option<Decimal> {
        match self {
            Way::Face | Way::Thousands | Way::Hundreds => Some(price),
            Way::FacePerOne => price.checked_mul(Decimal::ONE_HUNDRED),
            Way::ThousandsInDollars => price.checked_div(Decimal::TEN),
        }
        .map(|p| p.normalize())
    }

    /// Whether a price can be meant this way.
    fn takes(self, price: Decimal) -> bool {
        let two = Decimal::TWO;
        let high = Decimal::from(500);
        price > Decimal::ZERO
            && match self {
                Way::Face | Way::Thousands => true,
                Way::FacePerOne => price <= two,
                Way::ThousandsInDollars => price >= high,
                Way::Hundreds => price > two && price < high,
            }
    }

    /// What units at a price come to.
    pub fn expected(self, units: Decimal, price: Decimal) -> Option<Decimal> {
        worth(self.face(units)?, self.price(price)?)
    }

    /// The way with the same face per unit that this price fits.
    pub fn at(self, price: Option<Decimal>) -> Way {
        let Some(p) = price else { return self };
        match self.face_of_unit() {
            f if f == Decimal::ONE && Way::FacePerOne.takes(p) => Way::FacePerOne,
            f if f == Decimal::ONE => Way::Face,
            f if f == Decimal::ONE_THOUSAND && Way::ThousandsInDollars.takes(p) => {
                Way::ThousandsInDollars
            }
            f if f == Decimal::ONE_THOUSAND => Way::Thousands,
            _ => self,
        }
    }
}

/// face × price ÷ 100.
pub fn worth(face: Decimal, price: Decimal) -> Option<Decimal> {
    face.checked_mul(price)?.checked_div(Decimal::ONE_HUNDRED)
}

/// The ways whose expected amount is within 10 % of `net` (the amount without the
/// fee), in order.
pub fn fitting(units: Decimal, price: Decimal, net: Decimal) -> Vec<Way> {
    let within = |e: Decimal| {
        let gap = e.checked_sub(net).map(|d| d.abs());
        let most = net.abs().checked_div(Decimal::TEN);
        matches!((gap, most), (Some(g), Some(m)) if g <= m)
    };
    WAYS.into_iter()
        .filter(|w| w.takes(price) && w.expected(units, price).is_some_and(within))
        .collect()
}

/// The way that makes `units` the face amount `face`.
pub fn way_for_face(units: Decimal, face: Decimal, price: Option<Decimal>) -> Option<Way> {
    [Way::Face, Way::Thousands, Way::Hundreds]
        .into_iter()
        .find(|w| !units.is_zero() && w.face(units).is_some_and(|f| f == face.normalize()))
        .map(|w| w.at(price))
}

/// What a price alone says, without any amount.
pub fn by_price(units: Decimal, price: Decimal) -> Option<Way> {
    if Way::FacePerOne.takes(price) {
        Some(Way::FacePerOne)
    } else if Way::ThousandsInDollars.takes(price) {
        Some(Way::ThousandsInDollars)
    } else if price > Decimal::ZERO && units.abs() >= Decimal::from(FACE_UNITS) {
        Some(Way::Face)
    } else {
        None
    }
}

/// The figures of a row on a security that may be a bond or CD, as the source sent
/// them. What the row records depends on the security's kind, so they are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    pub units: Option<Decimal>,
    pub price: Option<Decimal>,
    pub amount: Option<Decimal>,
    /// What the row records for a security counted in shares.
    pub quantity: Option<Decimal>,
    pub row_price: Option<Decimal>,
    pub row_amount: Option<Decimal>,
    pub basis: Option<Decimal>,
    /// Shares moved in: the source's cost figure and its holding (units, price).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<Moved>,
    /// How the units were read; `None`: not a bond or CD, or it can't be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<Way>,
    /// A bond or CD whose units can't be read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unknown: bool,
}

/// The source's holding of a security that was moved in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub units: Option<Decimal>,
    pub price: Option<Decimal>,
    pub cost: Option<Decimal>,
}

/// The total cost of `face` moved in: `cost` is an average price in the same way as
/// the price when it is near it, or the holding's total cost when it is near its
/// value; `None` when it is neither.
pub fn moved_basis(way: Way, face: Decimal, m: &Moved) -> Option<Decimal> {
    let near = |x: Decimal, y: Decimal| {
        let five = Decimal::from(5);
        y > Decimal::ZERO
            && y.checked_div(five).is_some_and(|low| x >= low)
            && y.checked_mul(five).is_some_and(|high| x <= high)
    };
    let cost = m.cost.filter(|c| *c > Decimal::ZERO)?;
    let price = m.price?;
    if near(cost, price) {
        return worth(face, way.price(cost)?);
    }
    let held = way.face(m.units?)?;
    let value = worth(held, way.price(price)?)?;
    if near(cost, value) {
        // The holding's total; this movement may be a part of it.
        return cost.checked_mul(face)?.checked_div(held);
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn descriptions() {
        assert!(looks_like_cd(
            "HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US"
        ));
        assert!(looks_like_cd("Example Bank Certificate of Deposit"));
        assert!(!looks_like_cd("CDW CORP"));
        assert!(!looks_like_cd("ABCD INC"));
        let x = details("HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US");
        assert_eq!(x.rate, Some(d("4.35")));
        assert_eq!(x.maturity.unwrap().to_string(), "2027-04-15");
        let x = details("NOTE 5% TO 6% MATURES 1/2/2030 MAT 01/03/30");
        assert_eq!(x, Details::default());
        assert_eq!(details("4.12345% DUE 13/01/27"), Details::default());
        assert_eq!(
            details("DUE 04/15/27 MAT 04/15/2027 é4%").maturity,
            Some("2027-04-15".parse().unwrap())
        );
    }

    #[test]
    fn cusips() {
        assert!(is_cusip("037833100"));
        assert!(is_cusip("17275R102"));
        assert!(!is_cusip("037833101"));
        assert!(!is_cusip("VTI"));
        assert!(!is_cusip("ABCDEFGHI"));
    }

    #[test]
    fn ways() {
        for (units, price, way) in [
            ("25000", "99.20", Way::Face),
            ("25", "99.20", Way::Thousands),
            ("25000", "0.992", Way::FacePerOne),
            ("25", "992", Way::ThousandsInDollars),
            ("250", "99.20", Way::Hundreds),
        ] {
            let got = fitting(d(units), d(price), d("24800"));
            assert_eq!(got, vec![way], "{units} at {price}");
            assert_eq!(way.face(d(units)), Some(d("25000")));
            assert_eq!(way.price(d(price)), Some(d("99.2")));
        }
        assert!(fitting(d("25000"), d("99.20"), d("1")).is_empty());
        assert_eq!(by_price(d("25"), d("98.50")), None);
        assert_eq!(by_price(d("25000"), d("98.50")), Some(Way::Face));
    }
}
