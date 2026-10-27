//! The phone app's files, served at `/` on the same hostname as the API
//! (mobile-capture.md revision 2, section A). They are embedded at build time when
//! `MC_CAPTURE_DIST` names the built app (`cargo xtask dist-capture`); otherwise the
//! server answers every page with a short explanation.

use std::borrow::Cow;
use std::collections::BTreeMap;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/phone_app.rs"));
}

/// The page served when the phone app was not built into this program.
pub const NOT_BUILT: &str = "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>MoneyKeep capture</title></head>\n<body>\n<h1>MoneyKeep capture</h1>\n\
<p>The phone app wasn't built into this server — run cargo xtask dist-capture</p>\n</body>\n</html>\n";

/// The phone app's files by path (`/index.html`, `/moneykeep-capture_bg.wasm`, …).
#[derive(Clone, Default)]
pub struct PhoneApp {
    files: BTreeMap<String, Cow<'static, [u8]>>,
}

impl std::fmt::Debug for PhoneApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneApp")
            .field("files", &self.files.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl PhoneApp {
    /// The files embedded at build time, or `None` when none were.
    pub fn embedded() -> Option<Self> {
        let files: BTreeMap<String, Cow<'static, [u8]>> = embedded::FILES
            .iter()
            .map(|(p, b)| ((*p).to_owned(), Cow::Borrowed(*b)))
            .collect();
        files.contains_key("/index.html").then_some(Self { files })
    }

    /// An app made of these files (tests).
    pub fn from_files(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self {
            files: files.into_iter().map(|(p, b)| (p, Cow::Owned(b))).collect(),
        }
    }

    /// The file for a request path (`/` is `/index.html`) and its content type.
    pub fn get(&self, path: &str) -> Option<(&'static str, &[u8])> {
        let p = if path == "/" || path.is_empty() {
            "/index.html"
        } else {
            path
        };
        if p.contains("..") {
            return None;
        }
        self.files.get(p).map(|b| (content_type(p), b.as_ref()))
    }
}

/// The content type of a file by its extension.
pub fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
    match ext.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_types() {
        let app = PhoneApp::from_files([
            ("/index.html".to_owned(), b"<html>".to_vec()),
            ("/app_bg.wasm".to_owned(), vec![0, 97, 115, 109]),
        ]);
        assert_eq!(
            app.get("/").map(|(t, b)| (t, b.len())),
            Some(("text/html; charset=utf-8", 6))
        );
        assert_eq!(
            app.get("/app_bg.wasm").map(|f| f.0),
            Some("application/wasm")
        );
        assert!(app.get("/../secret").is_none());
        assert!(app.get("/missing.js").is_none());
        assert!(NOT_BUILT.contains("run cargo xtask dist-capture"));
    }
}
