//! The names used before the product was renamed (branding.md "Compatibility and
//! migration"). They are kept only so existing books, settings, secrets, definition
//! files, environment variables and capture server installations keep working; new
//! files and installations use the names in [`crate::brand`].
//!
//! This file is on the allow-list of `cargo xtask names`: every old-name string the
//! programs need comes from here.

/// The product name before the rename: the old config/data folder name and the old
/// credential store service.
pub const PRODUCT: &str = "MoneyKeep";
/// The old book file extension (still opened; never renamed automatically).
pub const BOOK_EXTENSION: &str = "moneykeep";
/// The old definition file extension (still accepted).
pub const DEFINITION_EXTENSION: &str = "mcdef";
/// The old format key of definition files (still read).
pub const DEFINITION_HEADER: &str = "moneykeep_definition";
/// The old key of bank CSV profile exports (still read).
pub const CSV_PROFILE_HEADER: &str = "moneykeep_csv_profile";
/// The old environment variable prefix (read when the new variable is unset).
pub const ENV_PREFIX: &str = "MONEYKEEP_";
/// The old config/data folder name (`ProjectDirs`).
pub const FOLDER: &str = "MoneyKeep";
/// The old credential store service.
pub const CREDENTIAL_SERVICE: &str = "MoneyKeep";
/// The old lower-case folder name (Linux install folder).
pub const FOLDER_LOWER: &str = "moneykeep";
/// The capture server's old Windows service name.
pub const CAPTURE_SERVICE: &str = "MoneyKeepCapture";
/// The capture server's old systemd user unit.
pub const CAPTURE_UNIT: &str = "moneykeep-capture.service";
/// The capture server's old launchd agent label.
pub const CAPTURE_LABEL: &str = "com.moneykeep.capture-server";
/// The comment on DNS records made by phone capture setup before the rename
/// (records with it are still recognised as made by the app).
pub const DNS_COMMENT: &str = "Made by MoneyKeep phone capture";
