use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{CoreError, CoreResult};

/// Identifier of a currency (ISO 4217, e.g. `USD`) or a security symbol (e.g. `VTI`).
///
/// Codes are 1-16 characters of uppercase ASCII letters, digits, `.`, `-` or `_`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommodityCode(String);

impl CommodityCode {
    pub fn new(code: &str) -> CoreResult<Self> {
        let valid_len = (1..=16).contains(&code.len());
        let valid_chars = code
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
        if valid_len && valid_chars {
            Ok(Self(code.to_owned()))
        } else {
            Err(CoreError::InvalidCommodity(code.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CommodityCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for CommodityCode {
    type Err = CoreError;
    fn from_str(s: &str) -> CoreResult<Self> {
        Self::new(s)
    }
}

impl TryFrom<String> for CommodityCode {
    type Error = CoreError;
    fn try_from(s: String) -> CoreResult<Self> {
        Self::new(&s)
    }
}

impl From<CommodityCode> for String {
    fn from(c: CommodityCode) -> Self {
        c.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_currencies_and_symbols() {
        for code in ["USD", "EUR", "VTI", "BRK.B", "X_1"] {
            assert!(CommodityCode::new(code).is_ok(), "{code}");
        }
    }

    #[test]
    fn rejects_bad_codes() {
        for code in ["", "usd", "US D", "TOOLONGCOMMODITYCODE", "€"] {
            assert!(CommodityCode::new(code).is_err(), "{code}");
        }
    }

    #[test]
    fn serde_round_trip_validates() {
        let c = CommodityCode::new("USD").unwrap();
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, "\"USD\"");
        assert_eq!(serde_json::from_str::<CommodityCode>(&json).unwrap(), c);
        assert!(serde_json::from_str::<CommodityCode>("\"usd\"").is_err());
    }
}
