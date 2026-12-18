//! Clipboard operations for copying names and paths (features 037–040).
//!
//! The clipboard uses `wl-copy` (Wayland) or `xclip` (X11) under the hood.
//! Falls back to returning the text if no clipboard tool is available.

use std::process::{Command, Stdio};

/// Copy text to the system clipboard.
///
/// Returns `Ok(())` on success, or `Err(String)` on failure.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    // Try Wayland first (wl-copy), then X11 (xclip)
    // Try wl-copy first
    let output = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(text.as_bytes())
                .map(drop)
        });

    match output {
        Ok(_) => Ok(()),
        Err(_) => {
            // Fallback to xclip
            let output = Command::new("xclip")
                .arg("-selection")
                .arg("clipboard")
                .stdin(Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    use std::io::Write;
                    child
                        .stdin
                        .as_mut()
                        .unwrap()
                        .write_all(text.as_bytes())
                        .map(drop)
                });

            match output {
                Ok(_) => Ok(()),
                Err(_) => Err("No clipboard tool available (wl-copy or xclip)".to_owned()),
            }
        }
    }
}

/// Returns `true` if a clipboard tool is available.
#[must_use]
pub fn is_clipboard_available() -> bool {
    // Check if wl-copy is available
    let result = Command::new("wl-copy").stdin(Stdio::null()).output();
    result.is_ok_and(|o| o.status.success())
}
