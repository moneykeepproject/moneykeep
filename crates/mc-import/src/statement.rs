//! The format-neutral statement every parser produces.

use mc_core::{CommodityCode, Date, Decimal};
use serde::{Deserialize, Serialize};

use crate::ImportResult;

/// A source's cleared state for a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClearedFlag {
    Cleared,
    Reconciled,
}

/// One split given by the source (QIF `S`/`$`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawSplit {
    pub category_hint: String,
    pub amount: Decimal,
    pub memo: String,
}

/// One transaction row, from the account holder's view (+ in, − out).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawRow {
    pub external_id: Option<String>,
    pub date: Date,
    pub amount: Decimal,
    pub payee: String,
    pub memo: String,
    pub number: String,
    pub category_hint: String,
    pub cleared: Option<ClearedFlag>,
    pub splits: Vec<RawSplit>,
    /// 1-based line of the record in the file.
    pub line: usize,
    /// Original record text.
    pub raw: String,
}

/// A closing balance carried by the source (OFX ledger balance, CSV balance column).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosingBalance {
    pub date: Date,
    pub amount: Decimal,
}

/// One account's part of a file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Section {
    /// Source key for account mapping (e.g. `qif:Checking`); `None` if the file has no
    /// account identity.
    pub account_key: Option<String>,
    /// Human name of the source account, if any.
    pub account_name: Option<String>,
    /// Masked source account number for display (e.g. last four characters). Parsers
    /// never put a full account number here.
    pub account_hint: Option<String>,
    pub currency: Option<CommodityCode>,
    pub period: Option<(Date, Date)>,
    pub closing: Option<ClosingBalance>,
    pub rows: Vec<RawRow>,
}

/// A parsed file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Statement {
    pub sections: Vec<Section>,
    /// Non-fatal notes (e.g. "missing final ^", "skipped: investment records (2)").
    pub warnings: Vec<String>,
}

impl Statement {
    pub fn row_count(&self) -> usize {
        self.sections.iter().map(|s| s.rows.len()).sum()
    }
}

/// A file-format parser. Implementations are pure: bytes in, statement out.
pub trait Parser {
    /// Short format name (`qif`, `csv`, later `ofx`).
    fn format(&self) -> &'static str;
    fn parse(&self, bytes: &[u8]) -> ImportResult<Statement>;
}
