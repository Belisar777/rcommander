//! Text and metadata previews for the quick-preview panel (features 015, 141,
//! 142 and 145).
//!
//! Previews are deliberately plain text: Markdown and JSON are shown as their
//! source text rather than rendered, binary files and directories produce a
//! metadata summary, and no internal viewer for images or PDFs exists. The
//! amount of data read and the number of displayed lines are bounded.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::{Result, SearchError};

/// Default maximum number of bytes read for one preview.
pub const DEFAULT_PREVIEW_BYTES: usize = 64 * 1024;
/// Default maximum number of lines displayed for one preview.
pub const DEFAULT_PREVIEW_LINES: usize = 200;

/// Detected text encoding of a previewed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    /// All bytes are plain ASCII.
    Ascii,
    /// Valid UTF-8 without a byte-order mark.
    Utf8,
    /// UTF-8 with an `EF BB BF` byte-order mark.
    Utf8Bom,
    /// UTF-16 little-endian with a `FF FE` byte-order mark.
    Utf16Le,
    /// UTF-16 big-endian with a `FE FF` byte-order mark.
    Utf16Be,
    /// Binary or otherwise not safely decodable content.
    Binary,
}

impl TextEncoding {
    /// Short human-readable label for status lines.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Binary => "binary",
        }
    }
}

/// What kind of preview content was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewKind {
    /// Plain text displayed as source.
    Text,
    /// Markdown source text (not rendered).
    Markdown,
    /// JSON source text (not pretty-printed or rendered).
    Json,
    /// Directory metadata summary.
    Directory,
    /// Binary or special-file metadata summary.
    Binary,
}

/// Decoded text together with its detected encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedText {
    /// Detected encoding.
    pub encoding: TextEncoding,
    /// Losslessly decoded UTF-8 text.
    pub text: String,
}

/// Limits applied while building a preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewOptions {
    /// Maximum bytes read from a file.
    pub max_bytes: usize,
    /// Maximum lines kept in the preview.
    pub max_lines: usize,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_PREVIEW_BYTES,
            max_lines: DEFAULT_PREVIEW_LINES,
        }
    }
}

/// Finished preview content for one path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Exact path that was previewed.
    pub path: PathBuf,
    /// Display kind.
    pub kind: PreviewKind,
    /// Detected encoding for text previews.
    pub encoding: Option<TextEncoding>,
    /// Plain-text preview content or metadata summary.
    pub content: String,
    /// True when bytes or lines were omitted.
    pub truncated: bool,
}

impl Preview {
    /// True when no bytes or lines were omitted.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        !self.truncated
    }
}

/// Detects supported text encodings from raw bytes.
///
/// UTF-8 BOM, UTF-16 LE/BE BOM and plain ASCII are recognized explicitly;
/// files containing NUL bytes or invalid UTF-8 without a UTF-16 BOM are
/// classified as binary/unknown.
#[must_use]
pub fn detect_encoding(bytes: &[u8]) -> TextEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return TextEncoding::Utf8Bom;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return TextEncoding::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return TextEncoding::Utf16Be;
    }
    if bytes.contains(&0) {
        return TextEncoding::Binary;
    }
    if bytes.iter().all(u8::is_ascii) {
        return TextEncoding::Ascii;
    }
    if std::str::from_utf8(bytes).is_ok() {
        TextEncoding::Utf8
    } else {
        TextEncoding::Binary
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    char::decode_utf16(units)
        .collect::<std::result::Result<String, _>>()
        .ok()
}

/// Losslessly decodes text in a supported encoding.
///
/// Returns `None` for binary/unknown content, malformed UTF-8 or malformed
/// UTF-16 (including unpaired surrogates) instead of silently replacing data.
#[must_use]
pub fn decode_text(bytes: &[u8]) -> Option<DecodedText> {
    let encoding = detect_encoding(bytes);
    let text = match encoding {
        TextEncoding::Ascii | TextEncoding::Utf8 => std::str::from_utf8(bytes).ok()?.to_owned(),
        TextEncoding::Utf8Bom => std::str::from_utf8(bytes.get(3..)?).ok()?.to_owned(),
        TextEncoding::Utf16Le => decode_utf16(bytes.get(2..)?, true)?,
        TextEncoding::Utf16Be => decode_utf16(bytes.get(2..)?, false)?,
        TextEncoding::Binary => return None,
    };
    Some(DecodedText { encoding, text })
}

fn metadata_summary(heading: &str, path: &Path, metadata: &fs::Metadata, extra: &str) -> String {
    let permissions = metadata.permissions().mode() & 0o7777;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or_else(
            || "unknown".to_owned(),
            |age| format!("{}s since epoch", age.as_secs()),
        );
    format!(
        "{heading}: {}\nSize: {} bytes\nPermissions: {:04o}\nModified: {modified}\n{extra}",
        path.display(),
        metadata.len(),
        permissions,
    )
}

fn classify_text_kind(path: &Path) -> PreviewKind {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("md" | "markdown" | "mdown" | "mkd") => PreviewKind::Markdown,
        Some("json") => PreviewKind::Json,
        _ => PreviewKind::Text,
    }
}

fn truncate_lines(text: &str, max_lines: usize) -> (String, bool) {
    let mut kept = String::new();
    let mut truncated = false;
    for (index, segment) in text.split_inclusive('\n').enumerate() {
        if index < max_lines {
            kept.push_str(segment);
        } else {
            truncated = true;
            break;
        }
    }
    (kept, truncated)
}

/// Builds a bounded plain-text or metadata preview for `path`.
///
/// Invalid option values, unreadable files and missing paths produce errors
/// carrying the exact path. Symbolic links are followed for previewing their
/// target; symbol-link loops or broken links therefore surface as normal I/O
/// errors instead of being hidden.
pub fn preview_path(path: &Path, options: &PreviewOptions) -> Result<Preview> {
    if options.max_bytes == 0 {
        return Err(SearchError::InvalidQuery {
            message: "preview byte limit must be greater than zero".to_owned(),
        });
    }
    if options.max_lines == 0 {
        return Err(SearchError::InvalidQuery {
            message: "preview line limit must be greater than zero".to_owned(),
        });
    }

    let metadata = fs::metadata(path).map_err(|error| SearchError::io(path, error))?;
    if metadata.is_dir() {
        let entries = fs::read_dir(path).map_err(|error| SearchError::io(path, error))?;
        let mut count = 0_usize;
        for entry in entries {
            entry.map_err(|error| SearchError::io(path, error))?;
            count += 1;
        }
        let extra = format!("Entries: {count}\n");
        return Ok(Preview {
            path: path.to_path_buf(),
            kind: PreviewKind::Directory,
            encoding: None,
            content: metadata_summary("Directory", path, &metadata, &extra),
            truncated: false,
        });
    }

    if !metadata.is_file() {
        let content = metadata_summary("Special file", path, &metadata, "");
        return Ok(Preview {
            path: path.to_path_buf(),
            kind: PreviewKind::Binary,
            encoding: None,
            content,
            truncated: false,
        });
    }

    let file = File::open(path).map_err(|error| SearchError::io(path, error))?;
    let mut bytes = Vec::new();
    file.take(options.max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| SearchError::io(path, error))?;
    let truncated_bytes = bytes.len() > options.max_bytes;
    if truncated_bytes {
        bytes.truncate(options.max_bytes);
    }

    let detected = detect_encoding(&bytes);
    let decoded = if detected == TextEncoding::Binary {
        if truncated_bytes && !bytes.contains(&0) {
            // A byte cap can split a UTF-8 character; recover the valid
            // prefix without ever accepting embedded NUL bytes.
            (1..=4).find_map(|drop| {
                let end = bytes.len().checked_sub(drop)?;
                decode_text(&bytes[..end]).filter(|decoded| {
                    matches!(decoded.encoding, TextEncoding::Ascii | TextEncoding::Utf8)
                })
            })
        } else {
            None
        }
    } else if truncated_bytes {
        // A hard byte cutoff may split a multi-byte character. Drop only the
        // incomplete trailing character and keep the rest lossless.
        (0..=5).find_map(|drop| {
            let end = bytes.len().saturating_sub(drop);
            decode_text(&bytes[..end]).filter(|decoded| decoded.encoding == detected)
        })
    } else {
        decode_text(&bytes)
    };

    let Some(decoded) = decoded else {
        let content = metadata_summary(
            "Binary file",
            path,
            &metadata,
            "Preview: metadata only (no internal image/PDF/binary viewer)\n",
        );
        return Ok(Preview {
            path: path.to_path_buf(),
            kind: PreviewKind::Binary,
            encoding: None,
            content,
            truncated: false,
        });
    };

    let (mut content, truncated_lines) = truncate_lines(&decoded.text, options.max_lines);
    let truncated = truncated_bytes || truncated_lines;
    if truncated {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str("… preview truncated …\n");
    }

    Ok(Preview {
        path: path.to_path_buf(),
        kind: classify_text_kind(path),
        encoding: Some(decoded.encoding),
        content,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    fn write(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(&path, bytes).expect("write");
        path
    }

    #[test]
    fn detects_and_decodes_supported_encodings_losslessly() {
        assert_eq!(detect_encoding(b"plain ascii\n"), TextEncoding::Ascii);
        assert_eq!(
            detect_encoding("Příliš žluťoučký kůň".as_bytes()),
            TextEncoding::Utf8
        );
        assert_eq!(
            decode_text("Příliš žluťoučký kůň".as_bytes()).expect("utf8 decode"),
            DecodedText {
                encoding: TextEncoding::Utf8,
                text: "Příliš žluťoučký kůň".to_owned(),
            }
        );

        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend_from_slice("český".as_bytes());
        assert_eq!(detect_encoding(&utf8_bom), TextEncoding::Utf8Bom);
        let decoded = decode_text(&utf8_bom).expect("utf8 bom");
        assert_eq!(decoded.encoding, TextEncoding::Utf8Bom);
        assert_eq!(decoded.text, "český");

        let text = "Ahoj 🌍";
        let mut utf16_le = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            utf16_le.extend_from_slice(&unit.to_le_bytes());
        }
        let mut utf16_be = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            utf16_be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(detect_encoding(&utf16_le), TextEncoding::Utf16Le);
        assert_eq!(detect_encoding(&utf16_be), TextEncoding::Utf16Be);
        assert_eq!(
            decode_text(&utf16_le).expect("le decode"),
            DecodedText {
                encoding: TextEncoding::Utf16Le,
                text: text.to_owned(),
            }
        );
        assert_eq!(
            decode_text(&utf16_be).expect("be decode"),
            DecodedText {
                encoding: TextEncoding::Utf16Be,
                text: text.to_owned(),
            }
        );
    }

    #[test]
    fn binary_and_malformed_text_is_not_silently_replaced() {
        assert_eq!(detect_encoding(b"abc\0def"), TextEncoding::Binary);
        assert!(decode_text(b"abc\0def").is_none());
        assert_eq!(detect_encoding(&[0xC3, 0x28]), TextEncoding::Binary);
        assert!(decode_text(&[0xC3, 0x28]).is_none());
        // Odd byte count or unpaired surrogate in UTF-16.
        assert_eq!(detect_encoding(&[0xFF, 0xFE, 0x41]), TextEncoding::Utf16Le);
        assert!(decode_text(&[0xFF, 0xFE, 0x41]).is_none());
        assert!(decode_text(&[0xFF, 0xFE, 0x00, 0xD8]).is_none());
    }

    #[test]
    fn previews_text_and_marks_byte_and_line_truncation() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let small = write(root, "small.txt", b"first\nsecond\nthird\n");
        let preview = preview_path(&small, &PreviewOptions::default()).expect("preview");
        assert_eq!(preview.kind, PreviewKind::Text);
        assert_eq!(preview.encoding, Some(TextEncoding::Ascii));
        assert_eq!(preview.content, "first\nsecond\nthird\n");
        assert!(preview.is_complete());

        let lines = write(root, "lines.txt", b"one\ntwo\nthree\nfour\n");
        let line_preview = preview_path(
            &lines,
            &PreviewOptions {
                max_bytes: 1024,
                max_lines: 2,
            },
        )
        .expect("preview");
        assert!(line_preview.truncated);
        assert_eq!(line_preview.content, "one\ntwo\n… preview truncated …\n");

        let large = write(root, "large.txt", b"0123456789abcdef");
        let byte_preview = preview_path(
            &large,
            &PreviewOptions {
                max_bytes: 5,
                max_lines: 100,
            },
        )
        .expect("preview");
        assert!(byte_preview.truncated);
        assert!(byte_preview.content.starts_with("01234"));
        assert!(byte_preview.content.contains("preview truncated"));

        // Splitting a UTF-8 multibyte character at the byte limit must not turn
        // the preview into a binary file.
        let utf8 = write(root, "diacritics.txt", "ěščřž".as_bytes());
        let split = preview_path(
            &utf8,
            &PreviewOptions {
                max_bytes: 3, // "ě" is two bytes, "š" would be split.
                max_lines: 100,
            },
        )
        .expect("preview");
        assert_eq!(split.kind, PreviewKind::Text);
        assert_eq!(split.encoding, Some(TextEncoding::Utf8));
        assert!(split.content.starts_with("ě"));
        assert!(split.truncated);
    }

    #[test]
    fn previews_utf16_files_with_detected_encoding() {
        let temp = TempDir::new().expect("tempdir");
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "Český text".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let path = write(temp.path(), "utf16le.txt", &bytes);
        let preview = preview_path(&path, &PreviewOptions::default()).expect("preview");
        assert_eq!(preview.kind, PreviewKind::Text);
        assert_eq!(preview.encoding, Some(TextEncoding::Utf16Le));
        assert_eq!(preview.content, "Český text");
        assert!(!preview.truncated);
    }

    #[test]
    fn binary_content_returns_metadata_summary_instead_of_text() {
        let temp = TempDir::new().expect("tempdir");
        let path = write(temp.path(), "picture.png", b"\x89PNG\r\n\x1a\n\0\0\0data");
        let preview = preview_path(&path, &PreviewOptions::default()).expect("preview");
        assert_eq!(preview.kind, PreviewKind::Binary);
        assert_eq!(preview.encoding, None);
        assert!(preview.content.starts_with("Binary file:"));
        assert!(preview.content.contains("Size: 15 bytes"));
        assert!(preview.content.contains("Permissions:"));
        assert!(!preview.content.contains('\0'));
        assert!(!preview.truncated);
    }

    #[test]
    fn markdown_and_json_are_plain_source_text() {
        let temp = TempDir::new().expect("tempdir");
        let markdown = write(temp.path(), "notes.md", b"# Title\n\n**bold** text\n");
        let md_preview = preview_path(&markdown, &PreviewOptions::default()).expect("markdown");
        assert_eq!(md_preview.kind, PreviewKind::Markdown);
        assert_eq!(md_preview.content, "# Title\n\n**bold** text\n");

        let json = write(temp.path(), "data.JSON", b"{\n  \"name\": \"value\"\n}\n");
        let json_preview = preview_path(&json, &PreviewOptions::default()).expect("json");
        assert_eq!(json_preview.kind, PreviewKind::Json);
        assert_eq!(json_preview.content, "{\n  \"name\": \"value\"\n}\n");
    }

    #[test]
    fn directory_preview_lists_metadata_and_entries() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        fs::create_dir(root.join("sub")).expect("dir");
        write(root, "a.txt", b"a");
        write(root, ".hidden", b"h");
        let preview = preview_path(root, &PreviewOptions::default()).expect("preview");
        assert_eq!(preview.kind, PreviewKind::Directory);
        assert_eq!(preview.encoding, None);
        assert!(!preview.truncated);
        assert!(preview.content.starts_with("Directory:"));
        assert!(preview.content.contains("Entries: 3"));
        assert!(preview.content.contains("Permissions:"));
    }

    #[test]
    fn missing_paths_symlinks_and_invalid_options_report_paths() {
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path();
        let missing = root.join("missing.txt");
        let error = preview_path(&missing, &PreviewOptions::default()).expect_err("missing");
        assert!(matches!(error, SearchError::Io { ref path, .. } if path == &missing));

        let target = write(root, "target.txt", b"target text");
        let link = root.join("link.txt");
        symlink(&target, &link).expect("symlink");
        let preview = preview_path(&link, &PreviewOptions::default()).expect("symlink preview");
        assert_eq!(preview.content, "target text");
        assert_eq!(preview.path, link);

        let broken = root.join("broken");
        symlink(root.join("absent"), &broken).expect("broken symlink");
        assert!(matches!(
            preview_path(&broken, &PreviewOptions::default()),
            Err(SearchError::Io { ref path, .. }) if path == &broken
        ));

        assert!(matches!(
            preview_path(
                &target,
                &PreviewOptions {
                    max_bytes: 0,
                    max_lines: 1
                }
            ),
            Err(SearchError::InvalidQuery { .. })
        ));
        assert!(matches!(
            preview_path(
                &target,
                &PreviewOptions {
                    max_bytes: 1,
                    max_lines: 0
                }
            ),
            Err(SearchError::InvalidQuery { .. })
        ));
    }
}
