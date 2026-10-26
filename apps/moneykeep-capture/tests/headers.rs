//! mobile-capture.md AT19: `web/_headers` sets the Content-Security-Policy and the
//! other security headers exactly as listed, for every path; the page itself has no
//! inline script and loads nothing from other hosts.
#![allow(clippy::unwrap_used)]

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn at19_security_headers_exactly_as_listed() {
    let text = read("web/_headers");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            "/*",
            "  Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' blob: data:; connect-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
            "  X-Content-Type-Options: nosniff",
            "  Referrer-Policy: no-referrer",
            "  Permissions-Policy: camera=(self), geolocation=()",
        ]
    );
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
