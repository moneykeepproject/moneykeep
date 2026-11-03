#![allow(clippy::print_stdout)]
//! Compiles the views (`ui/app.slint` and what it imports) with Slint's Fluent
//! style (https://docs.slint.dev/latest/docs/slint/guide/development/rust/ —
//! slint-build). The element tree keeps debug information so the testing backend
//! can find elements by accessible name.

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_debug_info(true);
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        println!("cargo:warning=app.slint: {e}");
        std::process::exit(1);
    }
}
