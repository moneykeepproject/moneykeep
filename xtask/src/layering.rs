//! Layering check: which workspace crates may depend on which.
//!
//! Every workspace crate must appear in `RULES`. Adding a crate without a rule fails
//! the check, so the layering is always a deliberate decision.

use std::collections::BTreeMap;
use std::process::Command;

use serde_json::Value;

/// (crate, workspace crates it may depend on)
const RULES: &[(&str, &[&str])] = &[
    ("mc-core", &[]),
    // Phone capture API types, limits and validation: pure, no IO, builds for wasm32.
    ("mc-capture-api", &[]),
    // Pure ledger rules (validation, balance arithmetic): no storage.
    ("mc-ledger", &["mc-core"]),
    // Pure import logic: parsers take bytes, no file system or storage.
    ("mc-import", &["mc-core"]),
    ("mc-store", &["mc-core"]),
    (
        "mc-commands",
        &[
            "mc-capture-api",
            "mc-core",
            "mc-import",
            "mc-ledger",
            "mc-store",
        ],
    ),
    // Connectivity: the only network-capable crate (connectivity.md); implements the
    // registry's fetcher and credential-store interfaces.
    ("mc-connect", &["mc-commands"]),
    // The MCP front end calls the registry; it opens a store but never runs SQL.
    ("mc-mcp", &["mc-commands", "mc-store"]),
    // Watched-folder loop: file IO plus registry commands; no UI.
    ("mc-watch", &["mc-commands", "mc-store"]),
    // Desktop UI: views and widgets over registry commands; no storage, no file IO.
    ("mc-ui", &["mc-capture-api", "mc-core"]),
    // Desktop app: window, dialogs, config, worker thread.
    (
        "moneykeep-app",
        &["mc-core", "mc-commands", "mc-connect", "mc-ui", "mc-watch"],
    ),
    (
        "moneykeep-cli",
        &[
            "mc-core",
            "mc-store",
            "mc-commands",
            "mc-connect",
            "mc-mcp",
            "mc-watch",
        ],
    ),
    // Phone capture server (mobile-capture.md): network IO allowed; never opens a
    // book (no mc-store, no mc-commands); reuses mc-import's receipt picture code.
    ("moneykeep-server", &["mc-capture-api", "mc-import"]),
    // Phone capture web client (wasm32): the shared API crate only.
    ("moneykeep-capture", &["mc-capture-api"]),
    ("xtask", &[]),
];

/// Crates whose normal dependencies are limited to this list (pure crates that must
/// build for wasm32 and do no IO).
const PURE: &[(&str, &[&str])] = &[("mc-capture-api", &["serde"])];

/// External crates restricted to specific workspace crates.
const RESTRICTED_EXTERNAL: &[(&str, &[&str])] = &[
    // Only the storage layer talks to SQLite (the capture server's inbox is its own
    // file, never a book).
    ("rusqlite", &["mc-store", "moneykeep-server"]),
    // Network and credential-store crates live in mc-connect and the capture server.
    ("ureq", &["mc-connect", "moneykeep-server"]),
    ("rustls", &["mc-connect", "moneykeep-server"]),
    ("rustls-native-certs", &["mc-connect", "moneykeep-server"]),
    ("keyring", &["mc-connect", "moneykeep-server"]),
    // The HTTP server crate: the capture server only.
    ("tiny_http", &["moneykeep-server"]),
    // Windows service control (mobile-capture.md revision 2): the capture server only.
    ("windows-service", &["moneykeep-server"]),
    // Browser bindings: the phone client only.
    ("web-sys", &["moneykeep-capture"]),
    ("wasm-bindgen", &["moneykeep-capture"]),
    ("eframe", &["moneykeep-app", "moneykeep-capture"]),
];

/// Crates the import and definition code may not reach, directly or transitively
/// (input-safety.md R1): scripting and template engines, dynamic loading, process
/// spawning and HTTP clients.
const DENIED: &[&str] = &[
    // Scripting, expression and template engines.
    "rhai",
    "mlua",
    "rlua",
    "hlua",
    "pyo3",
    "rustpython",
    "rustpython-vm",
    "boa_engine",
    "deno_core",
    "v8",
    "rusty_v8",
    "rquickjs",
    "quickjs-rs",
    "js-sandbox",
    "wasmtime",
    "wasmer",
    "wasmi",
    "gluon",
    "dyon",
    "ketos",
    "rune",
    "steel-core",
    "starlark",
    "koto",
    "evalexpr",
    "tera",
    "handlebars",
    "minijinja",
    "liquid",
    // Dynamic library loading.
    "libloading",
    "dlopen",
    "dlopen2",
    "dlib",
    "sharedlib",
    "abi_stable",
    // Process spawning.
    "duct",
    "subprocess",
    "cmd_lib",
    "xshell",
    "async-process",
    "tokio-process",
    "shell-escape",
    "run_script",
    // HTTP and network clients.
    "reqwest",
    "ureq",
    "hyper",
    "curl",
    "isahc",
    "attohttpc",
    "surf",
    "http-client",
    "minreq",
    "ehttp",
    "awc",
    "tungstenite",
    "native-tls",
    "rustls",
    // HTTP servers (mobile-capture.md: only the capture server listens).
    "tiny_http",
];

/// Workspace crates that must stay network-free (input-safety.md R1, connectivity.md):
/// only `mc-connect` and the apps may reach an HTTP client.
const GUARDED: &[&str] = &[
    "mc-capture-api",
    "mc-core",
    "mc-ledger",
    "mc-store",
    "mc-import",
    "mc-commands",
    "mc-ui",
    "mc-mcp",
    "mc-watch",
];

/// Source files that must not use the standard library's file, process or network
/// APIs (the parsers and the definitions module).
const GUARDED_SOURCES: &[&str] = &[
    "crates/mc-capture-api/src",
    "crates/mc-import/src",
    "crates/mc-commands/src/definitions.rs",
];
const DENIED_APIS: &[&str] = &[
    "std::fs",
    "std::process",
    "std::net",
    "File::open",
    "Command::new",
    "TcpStream",
];

/// Denied crates reachable from `root` through normal dependencies, each with the
/// path that reaches it. `graph` maps a crate to its normal dependencies.
pub fn denied_reachable(graph: &BTreeMap<String, Vec<String>>, root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = vec![root.to_owned()];
    let mut queue: Vec<Vec<String>> = vec![vec![root.to_owned()]];
    while let Some(path) = queue.pop() {
        let Some(last) = path.last() else { continue };
        for dep in graph.get(last).map(Vec::as_slice).unwrap_or(&[]) {
            if seen.contains(dep) {
                continue;
            }
            seen.push(dep.clone());
            let mut p = path.clone();
            p.push(dep.clone());
            if DENIED.contains(&dep.as_str()) {
                out.push(format!(
                    "{root} must not depend on {dep} ({})",
                    p.join(" -> ")
                ));
            }
            queue.push(p);
        }
    }
    out
}

/// Lines of `text` using a denied standard-library API.
pub fn denied_api_uses(file: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
        .flat_map(|(i, l)| {
            DENIED_APIS
                .iter()
                .filter(move |api| l.contains(**api))
                .map(move |api| format!("{file}:{}: uses {api}", i + 1))
        })
        .collect()
}

fn source_files(path: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
    } else if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            source_files(&e.path(), out);
        }
    }
}

/// The denied-crate and denied-API checks over the real dependency graph.
fn check_denied(root_dir: &std::path::Path) -> Result<Vec<String>, String> {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1"])
        .current_dir(root_dir)
        .output()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let meta: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("bad cargo metadata: {e}"))?;
    let names: BTreeMap<String, String> = field(&meta, "packages")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| {
            Some((
                field(p, "id").as_str()?.to_owned(),
                field(p, "name").as_str()?.to_owned(),
            ))
        })
        .collect();
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for node in field(field(&meta, "resolve"), "nodes")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let Some(name) = field(node, "id").as_str().and_then(|id| names.get(id)) else {
            continue;
        };
        let deps = field(node, "deps")
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter(|d| {
                field(d, "dep_kinds")
                    .as_array()
                    .is_some_and(|ks| ks.iter().any(|k| field(k, "kind").is_null()))
            })
            .filter_map(|d| {
                field(d, "pkg")
                    .as_str()
                    .and_then(|id| names.get(id))
                    .cloned()
            })
            .collect();
        graph.insert(name.clone(), deps);
    }
    let mut errors = Vec::new();
    for root in GUARDED {
        errors.extend(denied_reachable(&graph, root));
    }
    for src in GUARDED_SOURCES {
        let mut files = Vec::new();
        source_files(&root_dir.join(src), &mut files);
        for f in files
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "rs"))
        {
            let text = std::fs::read_to_string(f).unwrap_or_default();
            errors.extend(denied_api_uses(&f.display().to_string(), &text));
        }
    }
    Ok(errors)
}

pub fn check() -> Result<(), String> {
    let out = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let meta: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("bad cargo metadata: {e}"))?;

    let packages = field(&meta, "packages")
        .as_array()
        .ok_or("cargo metadata has no packages")?;
    let workspace: Vec<&str> = packages
        .iter()
        .filter_map(|p| field(p, "name").as_str())
        .collect();
    let rules: BTreeMap<&str, &[&str]> = RULES.iter().copied().collect();

    let mut errors = Vec::new();
    for pkg in packages {
        let name = field(pkg, "name").as_str().unwrap_or("?");
        let Some(allowed) = rules.get(name) else {
            errors.push(format!(
                "{name}: no layering rule; add it to xtask/src/layering.rs RULES"
            ));
            continue;
        };
        let deps = field(pkg, "dependencies")
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let pure = PURE.iter().find(|(n, _)| *n == name).map(|(_, a)| *a);
        for dep in deps {
            let dep_name = field(dep, "name").as_str().unwrap_or("?");
            let is_dev = field(dep, "kind").as_str() == Some("dev");
            if let Some(allowed) = pure {
                if !is_dev && !allowed.contains(&dep_name) {
                    errors.push(format!(
                        "{name} must stay pure: it may depend only on {} (not {dep_name})",
                        allowed.join(", ")
                    ));
                }
            }
            if workspace.contains(&dep_name) && !is_dev && !allowed.contains(&dep_name) {
                errors.push(format!("{name} must not depend on {dep_name}"));
            }
            for (ext, owners) in RESTRICTED_EXTERNAL {
                if dep_name == *ext && !owners.contains(&name) {
                    errors.push(format!(
                        "{name} must not depend on {ext} (allowed only in {})",
                        owners.join(", ")
                    ));
                }
            }
        }
    }

    let root_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(std::path::Path::new("."));
    errors.extend(check_denied(root_dir)?);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

static NULL: Value = Value::Null;

/// `v[key]` without indexing (missing keys read as null).
fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&NULL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        edges
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.iter().map(|s| (*s).to_owned()).collect()))
            .collect()
    }

    #[test]
    fn denied_crate_reached_through_a_dependency_fails() {
        let ok = graph(&[("mc-import", &["regex", "serde"]), ("regex", &["memchr"])]);
        assert!(denied_reachable(&ok, "mc-import").is_empty());
        let bad = graph(&[
            ("mc-import", &["regex", "helper"]),
            ("helper", &["reqwest"]),
            ("reqwest", &["hyper"]),
        ]);
        let errs = denied_reachable(&bad, "mc-import");
        assert!(
            errs.iter()
                .any(|e| e.contains("reqwest") && e.contains("mc-import -> helper -> reqwest")),
            "{errs:?}"
        );
        let direct = graph(&[("mc-import", &["libloading"])]);
        assert_eq!(denied_reachable(&direct, "mc-import").len(), 1);
    }

    /// connectivity.md AT12: an HTTP dependency of mc-commands fails the check.
    #[test]
    fn http_client_in_commands_fails() {
        let bad = graph(&[
            ("mc-commands", &["mc-store", "ureq"]),
            ("ureq", &["rustls"]),
        ]);
        let errs = denied_reachable(&bad, "mc-commands");
        assert!(errs.iter().any(|e| e.contains("ureq")), "{errs:?}");
        let via_connect = graph(&[("mc-commands", &["mc-connect"]), ("mc-connect", &["ureq"])]);
        assert!(!denied_reachable(&via_connect, "mc-commands").is_empty());
        let ok = graph(&[("mc-connect", &["ureq"])]);
        assert!(GUARDED.iter().all(|g| denied_reachable(&ok, g).is_empty()));
        assert!(!GUARDED.contains(&"mc-connect"));
    }

    /// mobile-capture.md: the capture server may listen and fetch; the pure API crate
    /// and the network-free crates may not reach an HTTP server or client.
    #[test]
    fn capture_crates_layering() {
        assert!(GUARDED.contains(&"mc-capture-api"));
        assert!(!GUARDED.contains(&"moneykeep-server"));
        let bad = graph(&[("mc-capture-api", &["tiny_http"])]);
        assert!(!denied_reachable(&bad, "mc-capture-api").is_empty());
        let via = graph(&[("mc-commands", &["helper"]), ("helper", &["tiny_http"])]);
        assert!(!denied_reachable(&via, "mc-commands").is_empty());
        assert!(
            RESTRICTED_EXTERNAL
                .iter()
                .any(|(c, owners)| *c == "tiny_http" && owners == &["moneykeep-server"])
        );
        assert_eq!(PURE, &[("mc-capture-api", &["serde"][..])]);
        assert!(GUARDED_SOURCES.contains(&"crates/mc-capture-api/src"));
    }

    #[test]
    fn denied_api_in_source_fails() {
        assert!(denied_api_uses("a.rs", "use std::fs::read;").len() == 1);
        assert!(denied_api_uses("a.rs", "// std::process is not used").is_empty());
        assert!(denied_api_uses("a.rs", "let x = 1;").is_empty());
    }
}
