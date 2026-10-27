//! The page itself has no inline script and loads nothing from other hosts, so the
//! Content-Security-Policy the capture server sends (mobile-capture.md AT19, tested
//! in apps/moneykeep-server/tests/phone_app.rs) can forbid both.
#![allow(clippy::unwrap_used)]

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn page_has_no_inline_script_or_other_hosts() {
    let html = read("index.html");
    for tag in html.split("<script").skip(1) {
        let open = tag.split('>').next().unwrap();
        assert!(open.contains("src="), "inline script: <script{open}>");
    }
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "{html}"
    );
    assert!(html.contains(r#"<canvas id="capture_canvas">"#));
    assert!(read("web/start.js").contains("./moneykeep-capture.js"));
    assert!(read("Trunk.toml").contains("filehash = false"));
}

/// Revision 2: the Pages Function and `_headers` are gone (the server sends the
/// headers).
#[test]
fn no_pages_files() {
    let dir = env!("CARGO_MANIFEST_DIR");
    assert!(!std::path::Path::new(&format!("{dir}/web/functions")).exists());
    assert!(!std::path::Path::new(&format!("{dir}/web/_headers")).exists());
    assert!(!read("index.html").contains("_headers"));
}
