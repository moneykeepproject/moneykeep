//! Figures the IRS publishes each year (release-0.1.12.md): the 1099 reporting
//! thresholds and the standard mileage rates that are not stored in books.
//!
//! They live in the program, never in a book, so a new year needs no migration. The
//! yearly update is one more entry in each table below, naming its source.

use mk_core::{Date, Decimal};

/// The amounts from which one year's payments are reported.
struct Thresholds {
    /// The first year of payments these amounts apply to.
    year: i32,
    /// Section 6041(a): 1099-NEC, and 1099-MISC boxes 1, 3 and 6.
    general: i64,
    /// 1099-MISC box 2.
    royalties: i64,
    /// 1099-MISC box 10, reported under section 6045(f).
    attorney_gross_proceeds: i64,
}

/// Oldest first, one entry for each year published. The first also covers every year
/// before it.
const THRESHOLDS: &[Thresholds] = &[
    // IRS Instructions for Forms 1099-MISC and 1099-NEC, Rev. April 2025.
    Thresholds {
        year: 2025,
        general: 600,
        royalties: 10,
        attorney_gross_proceeds: 600,
    },
    // IRS Instructions for Forms 1099-MISC and 1099-NEC, Rev. December 2026.
    Thresholds {
        year: 2026,
        general: 2000,
        royalties: 10,
        attorney_gross_proceeds: 600,
    },
    // IRS Rev. Proc. 2026-35, section 3.52: the section 6041(a) amount. Boxes 2 and 10
    // are not indexed; check them against the 2027 instructions when published.
    Thresholds {
        year: 2027,
        general: 2100,
        royalties: 10,
        attorney_gross_proceeds: 600,
    },
];

impl Thresholds {
    fn of(&self, key: &str) -> i64 {
        match key {
            "royalties" => self.royalties,
            "attorney_gross_proceeds" => self.attorney_gross_proceeds,
            _ => self.general,
        }
    }
}

/// The entry for a year: the latest not after it, else the first.
fn entry(year: i32) -> Option<&'static Thresholds> {
    THRESHOLDS
        .iter()
        .rev()
        .find(|t| t.year <= year)
        .or(THRESHOLDS.first())
}

/// The published threshold of a year and form or box (a key of
/// `module_settings::THRESHOLD_KEYS`).
pub(crate) fn threshold(year: i32, key: &str) -> Decimal {
    entry(year).map_or(Decimal::ZERO, |t| Decimal::from(t.of(key)))
}

/// The year the amounts used for `year` were published for.
pub(crate) fn threshold_year(year: i32) -> i32 {
    entry(year).map_or(year, |t| t.year)
}

/// The latest year, not after `year`, in which this box's published amount changed.
pub(crate) fn threshold_changed(year: i32, key: &str) -> Option<i32> {
    THRESHOLDS
        .iter()
        .zip(THRESHOLDS.iter().skip(1))
        .filter(|(before, t)| t.year <= year && t.of(key) != before.of(key))
        .map(|(_, t)| t.year)
        .next_back()
}

/// Standard mileage rates that come with the program: (kind, start date as year, month
/// and day, tenths of a cent per mile). The rates of 2025 and 2026 are not here: each
/// book stores them as rows.
const MILEAGE_RATES: &[(&str, (i32, u8, u8), i64)] = &[
    // IRS Notice 2027-2 and news release IR-2026-155.
    ("business", (2027, 1, 1), 765),
    ("medical", (2027, 1, 1), 225),
    ("moving", (2027, 1, 1), 225),
    ("charity", (2027, 1, 1), 140),
];

/// A standard mileage rate held in the program.
pub(crate) struct MileageRate {
    pub kind: &'static str,
    pub from: Date,
    pub cents: Decimal,
}

/// The built-in standard mileage rates, oldest first.
pub(crate) fn mileage_rates() -> impl Iterator<Item = MileageRate> {
    MILEAGE_RATES
        .iter()
        .filter_map(|(kind, (y, m, d), tenths)| {
            Some(MileageRate {
                kind,
                from: Date::from_ymd(*y, *m, *d).ok()?,
                cents: Decimal::new(*tenths, 1),
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_in_order() {
        assert!(THRESHOLDS.iter().is_sorted_by(|a, b| a.year < b.year));
        assert_eq!(
            mileage_rates().count(),
            MILEAGE_RATES.len(),
            "every date is a real one"
        );
        assert!(mileage_rates().map(|r| r.from).is_sorted());
    }

    #[test]
    fn the_year_an_amount_changed() {
        for (year, changed) in [(2025, None), (2026, Some(2026)), (2028, Some(2027))] {
            assert_eq!(threshold_changed(year, "nec"), changed);
            assert_eq!(threshold_changed(year, "royalties"), None);
            assert_eq!(threshold_changed(year, "attorney_gross_proceeds"), None);
        }
    }
}
