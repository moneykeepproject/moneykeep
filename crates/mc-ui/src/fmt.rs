//! Number formatting and entry parsing for display. Amounts arrive from commands as
//! exact decimal strings; this module only adds thousands separators and reads what
//! the user types. It never computes a balance.

use mc_core::Decimal;

/// Insert thousands separators: `-1234.50` → `-1,234.50`.
pub fn group(amount: &str) -> String {
    let (sign, body) = match amount.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", amount),
    };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let digits: Vec<char> = int.chars().collect();
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

/// Read an amount the user typed: digits, optional `.` decimals, optional `,`
/// grouping, optional leading sign. `None` for empty text.
pub fn parse_entry(text: &str) -> Result<Option<Decimal>, String> {
    let t: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<Decimal>()
        .map(Some)
        .map_err(|_| format!("{text:?} is not an amount"))
}

/// Whether an amount string is exactly zero.
pub fn is_zero(amount: &str) -> bool {
    amount.parse::<Decimal>().is_ok_and(|d| d.is_zero())
}

/// Whether an amount string is negative.
pub fn is_negative(amount: &str) -> bool {
    amount
        .parse::<Decimal>()
        .is_ok_and(|d| d.is_sign_negative() && !d.is_zero())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping() {
        assert_eq!(group("1150.00"), "1,150.00");
        assert_eq!(group("-1234567.5"), "-1,234,567.5");
        assert_eq!(group("950.00"), "950.00");
        assert_eq!(group("0.00"), "0.00");
        assert_eq!(group("100"), "100");
    }

    #[test]
    fn parsing() {
        assert_eq!(
            parse_entry(" 1,000.00 ").unwrap().unwrap().to_string(),
            "1000.00"
        );
        assert!(parse_entry("").unwrap().is_none());
        assert!(parse_entry("12a").is_err());
        assert!(is_zero("0.00") && !is_zero("0.01"));
        assert!(is_negative("-0.01") && !is_negative("0"));
    }
}
