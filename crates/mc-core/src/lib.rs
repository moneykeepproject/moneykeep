//! MoneyKeep core types.
//!
//! This crate is pure data: it performs no IO and depends on no other workspace crate.
//! The layering check in `xtask` enforces that.

mod commodity;
mod error;
mod id;
mod money;

pub use commodity::CommodityCode;
pub use error::{CoreError, CoreResult};
pub use id::{AccountId, BookId, Id, TransactionId};
pub use money::Money;

/// Re-export so dependants use the same decimal type.
pub use rust_decimal::Decimal;
