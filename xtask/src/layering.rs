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
    // Pure ledger rules (validation, balance arithmetic): no storage.
    ("mc-ledger", &["mc-core"]),
    // Pure import logic: parsers take bytes, no file system or storage.
    ("mc-import", &["mc-core"]),
    ("mc-store", &["mc-core"]),
    (
        "mc-commands",
        &["mc-core", "mc-import", "mc-ledger", "mc-store"],
    ),
    // The MCP front end calls the registry; it opens a store but never runs SQL.
    ("mc-mcp", &["mc-commands", "mc-store"]),
    // Watched-folder loop: file IO plus registry commands; no UI.
    ("mc-watch", &["mc-commands", "mc-store"]),
    // Desktop UI: views and widgets over registry commands; no storage, no file IO.
    ("mc-ui", &["mc-core"]),
    // Desktop app: window, dialogs, config, worker thread.
    (
        "moneykeep-app",
        &["mc-core", "mc-commands", "mc-ui", "mc-watch"],
    ),
    (
        "moneykeep-cli",
        &["mc-core", "mc-store", "mc-commands", "mc-mcp", "mc-watch"],
    ),
    ("xtask", &[]),
];

/// External crates restricted to specific workspace crates.
const RESTRICTED_EXTERNAL: &[(&str, &[&str])] = &[
    // Only the storage layer talks to SQLite.
    ("rusqlite", &["mc-store"]),
];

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
        for dep in deps {
            let dep_name = field(dep, "name").as_str().unwrap_or("?");
            let is_dev = field(dep, "kind").as_str() == Some("dev");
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
