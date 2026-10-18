//! Currency facts needed for amount precision (ISO 4217 minor units).

use rust_decimal::Decimal;

/// Number of decimal places (minor units) of a currency, per ISO 4217.
///
/// Codes not in the table (including security symbols) default to 2.
pub fn minor_units(code: &str) -> u32 {
    match code {
        // Zero-decimal currencies.
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        // Three-decimal currencies.
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        // Four-decimal units.
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

/// Maximum decimal places of a split quantity.
pub const MAX_QUANTITY_DP: u32 = 9;

/// Significant decimal places of `d` (trailing zeros do not count).
pub fn decimal_places(d: Decimal) -> u32 {
    d.normalize().scale()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_minor_units() {
        for (code, dp) in [
            ("USD", 2),
            ("EUR", 2),
            ("GBP", 2),
            ("CAD", 2),
            ("AUD", 2),
            ("JPY", 0),
            ("KWD", 3),
            ("ZZZ", 2),
            ("VTI", 2),
        ] {
            assert_eq!(minor_units(code), dp, "{code}");
        }
    }

    #[test]
    fn trailing_zeros_are_not_significant() {
        assert_eq!(decimal_places("10.050".parse().unwrap()), 2);
        assert_eq!(decimal_places("10.005".parse().unwrap()), 3);
        assert_eq!(decimal_places("100".parse().unwrap()), 0);
    }
}
