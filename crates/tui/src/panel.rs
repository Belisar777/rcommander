//! Panel view model (feature 001).
//!
//! The TUI renders two panels side by side. This module only describes what a
//! panel shows; loading directory contents is the local backend's job and
//! arrives in stage 2.

use crate::theme::EntryKind;

/// Identifies one of the two panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelId {
    /// Left panel.
    #[default]
    Left,
    /// Right panel.
    Right,
}

impl PanelId {
    /// Both panels in layout order.
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// The other panel.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Index into a two-element array.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// Panel title shown in the border.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// One visible entry in a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelEntry {
    /// File name as displayed to the user.
    pub name: String,
    /// File type that drives the highlight color.
    pub kind: EntryKind,
}

impl PanelEntry {
    /// Creates an entry.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: EntryKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }
}

/// Contents of one panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Panel {
    entries: Vec<PanelEntry>,
}

impl Panel {
    /// Creates an empty panel.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Entries in display order.
    #[must_use]
    pub fn entries(&self) -> &[PanelEntry] {
        &self.entries
    }

    /// Replaces all entries.
    pub fn set_entries(&mut self, entries: Vec<PanelEntry>) {
        self.entries = entries;
    }

    /// True when the panel has nothing to show yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_panels_are_distinct() {
        assert_ne!(PanelId::Left, PanelId::Right);
        assert_eq!(PanelId::Left.other(), PanelId::Right);
        assert_eq!(PanelId::Right.other(), PanelId::Left);
        assert_eq!(PanelId::Left.index(), 0);
        assert_eq!(PanelId::Right.index(), 1);
    }

    #[test]
    fn panel_titles_are_stable() {
        assert_eq!(PanelId::Left.title(), "Left");
        assert_eq!(PanelId::Right.title(), "Right");
    }

    #[test]
    fn new_panel_is_empty() {
        let panel = Panel::new();

        assert!(panel.is_empty());
        assert_eq!(panel.len(), 0);
        assert!(panel.entries().is_empty());
    }

    #[test]
    fn entries_can_be_replaced() {
        let mut panel = Panel::new();
        panel.set_entries(vec![
            PanelEntry::new("docs", EntryKind::Directory),
            PanelEntry::new("notes.txt", EntryKind::Regular),
        ]);

        assert_eq!(panel.len(), 2);
        assert_eq!(panel.entries()[0].name, "docs");
        assert_eq!(panel.entries()[0].kind, EntryKind::Directory);
    }

    #[test]
    fn panel_entry_names_are_not_trimmed_or_altered() {
        let entry = PanelEntry::new("  spaced name.txt  ", EntryKind::Regular);

        assert_eq!(entry.name, "  spaced name.txt  ");
    }
}
