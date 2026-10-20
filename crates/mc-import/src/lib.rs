//! MoneyKeep import: pure parsing and classification helpers.
//!
//! Parsers turn file bytes into a format-neutral [`Statement`]. They take bytes, not
//! paths: reading files and watching folders is the job of the application layer.
//! Every parser implements [`Parser`], so further formats (OFX) plug in unchanged.

mod amount;
mod csv;
mod decode;
mod error;
mod fingerprint;
mod ofx;
mod ofx_inv;
mod qif;
mod rules;
mod statement;

pub use amount::{AmountStyle, parse_amount};
pub use csv::{
    AmountMode, ColumnRef, CsvParser, CsvProfile, DateFormat, NeedsProfile, SkipIf, detect_profile,
    parse_records, suggest_profile,
};
pub use decode::{decode_cp1252, decode_latin1, decode_text};
pub use error::{ImportError, ImportResult};
pub use fingerprint::{content_fingerprint, external_fingerprint, normalise_payee, occurrences};
pub use ofx::OfxParser;
pub use qif::{DateOrder, QifOptions, QifParser};
pub use rules::{
    Action, Condition, ConditionField, ConditionOp, Rule, RuleKind, RuleOutcome, RuleRow,
    SplitShare, evaluate_rules, split_amount, validate_rule,
};
pub use statement::{
    ClearedFlag, ClosingBalance, InvAction, InvRow, Parser, Position, RawRow, RawSplit, Section,
    SectionKind, SourceSecurity, Statement,
};

/// Largest file accepted for import (50 MB).
pub const MAX_FILE_BYTES: usize = 50 * 1024 * 1024;
/// Most rows in one batch.
pub const MAX_ROWS: usize = 100_000;
