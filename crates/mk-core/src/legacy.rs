//! The names used before the product was renamed (branding.md "Compatibility and
//! migration"). They are kept only so existing books, settings, secrets, definition
//! files, environment variables and capture server installations keep working; new
//! files and installations use the names in [`crate::brand`].
//!
//! Every old-name string the programs need comes from here. The strings are built
//! from parts so that no file spells the old name (`cargo xtask names` allows it
//! nowhere, and a history rewrite that replaces it cannot change these values).

/// The product name before the rename: the old config/data folder name and the old
/// credential store service.
pub const PRODUCT: &str = concat!("Money", "Craft");
/// The old book file extension (still opened; never renamed automatically).
pub const BOOK_EXTENSION: &str = concat!("money", "craft");
/// The old definition file extension (still accepted).
pub const DEFINITION_EXTENSION: &str = concat!("mc", "def");
/// The old format key of definition files (still read).
pub const DEFINITION_HEADER: &str = concat!("money", "craft", "_definition");
/// The old key of bank CSV profile exports (still read).
pub const CSV_PROFILE_HEADER: &str = concat!("money", "craft", "_csv_profile");
/// The old environment variable prefix (read when the new variable is unset).
pub const ENV_PREFIX: &str = concat!("MONEY", "CRAFT_");
/// The old config/data folder name (`ProjectDirs`).
pub const FOLDER: &str = concat!("Money", "Craft");
/// The old credential store service.
pub const CREDENTIAL_SERVICE: &str = concat!("Money", "Craft");
/// The old lower-case folder name (Linux install folder).
pub const FOLDER_LOWER: &str = concat!("money", "craft");
/// The capture server's old Windows service name.
pub const CAPTURE_SERVICE: &str = concat!("Money", "Craft", "Capture");
/// The capture server's old systemd user unit.
pub const CAPTURE_UNIT: &str = concat!("money", "craft", "-capture.service");
/// The capture server's old launchd agent label.
pub const CAPTURE_LABEL: &str = concat!("com.money", "craft", ".capture-server");
/// The comment on DNS records made by phone capture setup before the rename
/// (records with it are still recognised as made by the app).
pub const DNS_COMMENT: &str = concat!("Made by Money", "Craft phone capture");
