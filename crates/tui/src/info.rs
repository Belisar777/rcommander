//! Read-only file information view model (feature 016).
//!
//! The information overlay shows metadata already carried by [`PanelEntry`].
//! It performs no filesystem I/O; `fs-local` fills the metadata in stage 2.
//! Missing values are rendered honestly as `-`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::columns;
use crate::panel::PanelEntry;
use crate::theme::EntryKind;

/// Metadata shown in the file information overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    /// Entry name.
    pub name: String,
    /// Entry type.
    pub kind: EntryKind,
    /// Size in bytes when known.
    pub size: Option<u64>,
    /// Modification time when known.
    pub modified: Option<SystemTime>,
    /// Extension after the last dot, when present.
    pub extension: Option<String>,
    /// Directory containing the entry, when known.
    pub directory: Option<PathBuf>,
}

impl FileInfo {
    /// Builds the information view for a panel entry.
    #[must_use]
    pub fn for_entry(entry: &PanelEntry, directory: Option<&Path>) -> Self {
        Self {
            name: entry.name.clone(),
            kind: entry.kind,
            size: entry.size,
            modified: entry.modified,
            extension: entry.extension().map(str::to_owned),
            directory: directory.map(Path::to_path_buf),
        }
    }

    /// Shows the information as label/value rows for the overlay.
    #[must_use]
    pub fn details(&self) -> Vec<(&'static str, String)> {
        vec![
            ("Name", single_line(&self.name)),
            ("Type", self.kind.to_string()),
            (
                "Size",
                self.size
                    .map_or_else(|| "-".to_owned(), columns::size_label),
            ),
            (
                "Modified",
                self.modified
                    .map_or_else(|| "-".to_owned(), columns::date_label),
            ),
            (
                "Extension",
                self.extension
                    .as_deref()
                    .map_or_else(|| "-".to_owned(), single_line),
            ),
            (
                "Directory",
                self.directory.as_deref().map_or_else(
                    || "-".to_owned(),
                    |path| single_line(&path.display().to_string()),
                ),
            ),
        ]
    }
}

/// Replaces control characters so every value stays on one rendered line.
fn single_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                '?'
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn metadata_is_formatted_for_display() {
        let entry = PanelEntry::new("report.tar.gz", EntryKind::Archive)
            .with_size(1536)
            .with_modified(UNIX_EPOCH + Duration::from_secs(1_709_210_040));
        let info = FileInfo::for_entry(&entry, Some(Path::new("/tmp")));
        let details = info.details();

        assert_eq!(details[0], ("Name", "report.tar.gz".to_owned()));
        assert_eq!(details[1], ("Type", "archive".to_owned()));
        assert_eq!(details[2], ("Size", "1.5 KiB".to_owned()));
        assert_eq!(details[3], ("Modified", "2024-02-29 12:34".to_owned()));
        assert_eq!(details[4], ("Extension", "gz".to_owned()));
        assert_eq!(details[5], ("Directory", "/tmp".to_owned()));
    }

    #[test]
    fn missing_metadata_is_rendered_as_a_dash() {
        let entry = PanelEntry::new("plain", EntryKind::Regular);
        let details = FileInfo::for_entry(&entry, None).details();

        assert_eq!(details[0], ("Name", "plain".to_owned()));
        assert_eq!(details[2], ("Size", "-".to_owned()));
        assert_eq!(details[3], ("Modified", "-".to_owned()));
        assert_eq!(details[4], ("Extension", "-".to_owned()));
        assert_eq!(details[5], ("Directory", "-".to_owned()));
    }

    #[test]
    fn control_characters_are_replaced_for_single_line_rendering() {
        let entry = PanelEntry::new("bad\nname", EntryKind::Regular);
        let details = FileInfo::for_entry(&entry, Some(Path::new("/tmp"))).details();

        assert_eq!(details[0], ("Name", "bad?name".to_owned()));
    }
}
