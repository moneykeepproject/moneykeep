#![allow(clippy::print_stdout)]
//! Compiles the views (`ui/app.slint` and what it imports) with Slint's Fluent
//! style (https://docs.slint.dev/latest/docs/slint/guide/development/rust/ —
//! slint-build). The element tree keeps debug information so the testing backend
//! can find elements by accessible name.
//!
//! `ui/item.template` holds the item components. Two files are written from it
//! into the build folder: `item.slint` (ItemView, whose cell groups use the leaf
//! copy) and `leaf.slint` (the same components renamed with a Leaf suffix over
//! `CellVm`), because a Slint component cannot contain itself.

use std::path::PathBuf;

/// Components copied into the leaf file under a `Leaf` suffix.
const RENAMED: &[&str] = &[
    "TipArea",
    "Field",
    "SuggestField",
    "MultiField",
    "DropDown",
    "MenuButton",
    "Radio",
    "Light",
    "ChartView",
    "Tile",
    "ActionTile",
];

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Replace whole identifier `from` with `to`.
fn replace_ident(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(from) {
        let (before, after) = rest.split_at(pos);
        let prev = before.chars().next_back();
        let next = after.get(from.len()..).and_then(|a| a.chars().next());
        out.push_str(before);
        if prev.is_some_and(is_ident) || next.is_some_and(is_ident) {
            out.push_str(from);
        } else {
            out.push_str(to);
        }
        rest = after.get(from.len()..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

fn main() {
    let template = match std::fs::read_to_string("ui/item.template") {
        Ok(t) => t,
        Err(e) => {
            println!("cargo:warning=ui/item.template: {e}");
            std::process::exit(1);
        }
    };
    println!("cargo:rerun-if-changed=ui");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    let ui = std::fs::canonicalize("ui").unwrap_or_else(|_| PathBuf::from("ui"));
    let fix_imports = |t: &str| {
        t.replace("from \"", &format!("from \"{}/", ui.display()))
            .replace(
                &format!("from \"{}/std-widgets.slint\"", ui.display()),
                "from \"std-widgets.slint\"",
            )
            .replace(
                &format!("from \"{}/leaf.slint\"", ui.display()),
                "from \"leaf.slint\"",
            )
    };
    let item = template
        .replace("// @leaf-import", "import { LeafView } from \"leaf.slint\";")
        .replace(
            "    // @group",
            "    if item.kind == K.group: HorizontalLayout {\n        spacing: Theme.s1;\n        for c in item.children: LeafView { item: c; }\n    }",
        );
    let mut leaf = template
        .replace("// @leaf-import", "")
        .replace("    // @group\n", "");
    for name in RENAMED {
        leaf = replace_ident(&leaf, name, &format!("{name}Leaf"));
    }
    leaf = replace_ident(&leaf, "ItemView", "LeafView");
    leaf = replace_ident(&leaf, "ItemVm", "CellVm");
    // CellVm is already imported once.
    leaf = leaf.replace("import { CellVm, CellVm,", "import { CellVm,");
    let write = |name: &str, text: &str| {
        if let Err(e) = std::fs::write(out.join(name), fix_imports(text)) {
            println!("cargo:warning={name}: {e}");
            std::process::exit(1);
        }
    };
    write("item.slint", &item);
    write("leaf.slint", &leaf);
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_debug_info(true)
        .with_include_paths(vec![out.clone()]);
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        println!("cargo:warning=app.slint: {e}");
        std::process::exit(1);
    }
}
