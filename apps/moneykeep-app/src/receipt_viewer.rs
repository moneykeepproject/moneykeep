//! Opening a PDF receipt in the system's PDF viewer (expenses.md: desktop only, after
//! a confirmation naming the file). The file is written to MoneyKeep's own folder
//! under the system temporary folder and handed to the platform's opener as a plain
//! argument (no shell). MoneyKeep never renders or runs the PDF itself.

use std::path::{Path, PathBuf};

/// A safe file name: the last path component, without characters file systems
/// reject, ending in `.pdf`.
fn safe_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("receipt.pdf");
    let mut clean: String = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    if clean.trim().is_empty() {
        clean = "receipt.pdf".into();
    }
    if !clean.to_lowercase().ends_with(".pdf") {
        clean.push_str(".pdf");
    }
    clean
}

fn target(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("moneykeep-receipts");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(safe_name(name)))
}

/// Write the PDF and open it with the system viewer.
pub(crate) fn open_pdf(name: &str, data: &[u8]) -> Result<(), String> {
    if !data.starts_with(b"%PDF-") {
        return Err("it is not a PDF file".into());
    }
    let path = target(name).map_err(|e| e.to_string())?;
    std::fs::write(&path, data).map_err(|e| e.to_string())?;
    let (program, args): (&str, Vec<&std::ffi::OsStr>) = if cfg!(target_os = "windows") {
        ("explorer", vec![path.as_os_str()])
    } else if cfg!(target_os = "macos") {
        ("open", vec![path.as_os_str()])
    } else {
        ("xdg-open", vec![path.as_os_str()])
    };
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_reduced_to_a_pdf_file_name() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd.pdf");
        assert_eq!(safe_name("Invoice: March?.pdf"), "Invoice March.pdf");
        assert_eq!(safe_name(""), "receipt.pdf");
        assert_eq!(safe_name("scan.PDF"), "scan.PDF");
        assert!(open_pdf("x.pdf", b"not a pdf").is_err());
    }
}
