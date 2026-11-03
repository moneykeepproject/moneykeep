#![allow(clippy::print_stdout)]
//! Compiles the window (`ui/gui.slint`) with Slint's Fluent style. The element tree
//! keeps debug information so the testing backend can find widgets by name.

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_debug_info(true);
    if let Err(e) = slint_build::compile_with_config("ui/gui.slint", config) {
        println!("cargo:warning=gui.slint: {e}");
        std::process::exit(1);
    }
}
