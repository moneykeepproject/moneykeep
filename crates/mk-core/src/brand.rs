//! The product's names (branding.md "Name and tag line" and "Code and file names").

/// The product name, shown wherever a name is shown or written.
pub const PRODUCT: &str = "MoneyKeep";
/// The tag line under the name on the start screen and in the README.
pub const TAGLINE: &str = "Apps for Financial Management";
/// The book file extension (without the dot).
pub const BOOK_EXTENSION: &str = "moneykeep";
/// The definition file extension (without the dot).
pub const DEFINITION_EXTENSION: &str = "mkdef";
/// The format key that starts a definition file.
pub const DEFINITION_HEADER: &str = "moneykeep_definition";
/// The key that marks a bank CSV profile export.
pub const CSV_PROFILE_HEADER: &str = "moneykeep_csv_profile";
/// The prefix of the environment variables the programs read.
pub const ENV_PREFIX: &str = "MONEYKEEP_";
/// The per-user config and data folder name (`ProjectDirs`).
pub const FOLDER: &str = "MoneyKeep";
/// The OS credential store's service name.
pub const CREDENTIAL_SERVICE: &str = "MoneyKeep";

/// Whether `name` (a file name or path) has one of `extensions`, ignoring case.
pub fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty() && extensions.iter().any(|e| ext.eq_ignore_ascii_case(e))
    })
}

/// The book extensions a file dialog offers: the current one first, then the one
/// from before the rename (branding.md step 1).
pub const BOOK_EXTENSIONS: [&str; 2] = [BOOK_EXTENSION, crate::legacy::BOOK_EXTENSION];

/// The definition extensions accepted (branding.md step 4).
pub const DEFINITION_EXTENSIONS: [&str; 2] =
    [DEFINITION_EXTENSION, crate::legacy::DEFINITION_EXTENSION];

/// A book file is one with either book extension.
pub fn is_book_file(name: &str) -> bool {
    has_extension(name, &BOOK_EXTENSIONS)
}

/// A definition file is one with either definition extension.
pub fn is_definition_file(name: &str) -> bool {
    has_extension(name, &DEFINITION_EXTENSIONS)
}

/// The path a book would have after **Rename file to .moneykeep** (branding.md
/// step 1): the same folder and stem with the current extension. `None` when the
/// path does not end in the old extension.
pub fn renamed_book_path(path: &str) -> Option<String> {
    let (stem, ext) = path.rsplit_once('.')?;
    let sep = stem.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let file_stem = stem.get(sep..).unwrap_or("");
    (!file_stem.is_empty() && ext.eq_ignore_ascii_case(crate::legacy::BOOK_EXTENSION))
        .then(|| format!("{stem}.{BOOK_EXTENSION}"))
}

/// Where an environment value came from (branding.md step 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvValue {
    /// The current `MONEYKEEP_*` variable.
    Current(String),
    /// The old variable, read because the current one is not set; the text is the
    /// deprecation note for the log.
    Deprecated { value: String, note: String },
}

impl EnvValue {
    pub fn value(&self) -> &str {
        match self {
            EnvValue::Current(v) | EnvValue::Deprecated { value: v, .. } => v,
        }
    }
}

/// Read the variable `MONEYKEEP_<suffix>`, or the old one when it is not set.
/// `get` reads one variable (the process environment in the programs, a map in
/// tests).
pub fn env_var(suffix: &str, get: impl Fn(&str) -> Option<String>) -> Option<EnvValue> {
    let current = format!("{ENV_PREFIX}{suffix}");
    if let Some(v) = get(&current) {
        return Some(EnvValue::Current(v));
    }
    let old = format!("{}{suffix}", crate::legacy::ENV_PREFIX);
    get(&old).map(|value| EnvValue::Deprecated {
        value,
        note: format!("{old} is deprecated: set {current} instead"),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::legacy;

    #[test]
    fn extensions() {
        assert!(is_book_file("/a/Home.moneykeep"));
        assert!(is_book_file(&format!("/a/Home.{}", legacy::BOOK_EXTENSION)));
        assert!(is_book_file("C:\\b\\HOME.MONEYKEEP"));
        assert!(!is_book_file("/a/.moneykeep"));
        assert!(!is_book_file("/a/home.ofx"));
        assert!(is_definition_file("x.mkdef"));
        assert!(is_definition_file(&format!(
            "x.{}",
            legacy::DEFINITION_EXTENSION
        )));
        assert!(!is_definition_file("x.toml"));
    }

    #[test]
    fn renamed_path() {
        let old = format!("/a/b/Home.{}", legacy::BOOK_EXTENSION);
        assert_eq!(renamed_book_path(&old).unwrap(), "/a/b/Home.moneykeep");
        let win = format!("C:\\b\\My.Books.{}", legacy::BOOK_EXTENSION);
        assert_eq!(
            renamed_book_path(&win).unwrap(),
            "C:\\b\\My.Books.moneykeep"
        );
        assert_eq!(renamed_book_path("/a/Home.moneykeep"), None);
        assert_eq!(
            renamed_book_path(&format!("/a/.{}", legacy::BOOK_EXTENSION)),
            None
        );
    }

    /// branding.md AT7: the old variable works when the new one is unset.
    #[test]
    fn at7_env_fallback() {
        let old = format!("{}VIEW", legacy::ENV_PREFIX);
        fn env(set: Vec<(String, &'static str)>) -> impl Fn(&str) -> Option<String> {
            move |k: &str| {
                set.iter()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| (*v).to_owned())
            }
        }
        let only_old = env(vec![(old.clone(), "register:Cash")]);
        let v = env_var("VIEW", only_old).unwrap();
        assert_eq!(v.value(), "register:Cash");
        assert!(matches!(&v, EnvValue::Deprecated { note, .. } if note.contains("MONEYKEEP_VIEW")));
        let both = env(vec![(old, "old"), ("MONEYKEEP_VIEW".into(), "new")]);
        assert_eq!(env_var("VIEW", both), Some(EnvValue::Current("new".into())));
        assert_eq!(env_var("VIEW", env(vec![])), None);
    }
}
