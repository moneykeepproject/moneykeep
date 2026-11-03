//! About MoneyKeep: the third-party list and the build.

/// Third-party components with licences other than MoneyKeep's own, as listed in
/// NOTICE and ATTRIBUTION.md.
pub(crate) const THIRD_PARTY: &[(&str, &str)] = &[
    ("Slint", "Slint Royalty-free License 2.0"),
    (
        "Inter (the font Slint embeds in the phone app)",
        "SIL Open Font License 1.1",
    ),
    (
        "Other Rust libraries",
        "MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, BSL-1.0 or Unicode-3.0 (see ATTRIBUTION.md)",
    ),
];

/// The build: version and target.
pub(crate) fn build_text() -> String {
    format!(
        "Version {} ({} build)",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    )
}

/// Longest book description, in characters (the command refuses longer ones).
pub(crate) const MAX_DESCRIPTION: usize = 200;
