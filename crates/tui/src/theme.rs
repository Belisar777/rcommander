//! Terminal-derived colors for file types and panels (features 010 and 022).
//!
//! Only the sixteen named ANSI colors are used, never RGB values, so the
//! terminal's own palette and contrast settings apply. When `NO_COLOR` is set
//! to a non-empty value, foreground colors are dropped entirely; emphasis for
//! the active panel is kept through the bold attribute, which is not a color.
//!
//! See ADR-016 for the decision and its limits.

use std::ffi::OsStr;
use std::fmt;

use ratatui::style::{Color, Modifier, Style};

/// File type used to pick a highlight (feature 010).
///
/// Mapping filesystem metadata to this view type belongs to the local backend
/// (stage 2); the TUI must not duplicate that classification logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// Directory.
    Directory,
    /// Symbolic link.
    Symlink,
    /// Regular file with at least one execute bit.
    Executable,
    /// Archive file.
    Archive,
    /// Any other regular file.
    Regular,
}

/// Colors and emphasis derived from the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    colors_enabled: bool,
}

impl Theme {
    /// Builds a theme with an explicit color switch.
    ///
    /// Tests use this constructor; the binary calls [`Theme::from_env`].
    #[must_use]
    pub const fn new(colors_enabled: bool) -> Self {
        Self { colors_enabled }
    }

    /// Builds a theme from the process environment.
    ///
    /// `NO_COLOR` follows <https://no-color.org>: a present, non-empty value
    /// disables color regardless of its content.
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(!no_color_requested(std::env::var_os("NO_COLOR").as_deref()))
    }

    /// True when foreground colors are used.
    #[must_use]
    pub const fn colors_enabled(self) -> bool {
        self.colors_enabled
    }

    /// Style for a file type (feature 010).
    #[must_use]
    pub fn entry_style(self, kind: EntryKind) -> Style {
        if !self.colors_enabled {
            return Style::new();
        }

        let color = match kind {
            EntryKind::Directory => Color::Blue,
            EntryKind::Symlink => Color::Cyan,
            EntryKind::Executable => Color::Green,
            EntryKind::Archive => Color::Magenta,
            EntryKind::Regular => return Style::new(),
        };

        let style = Style::new().fg(color);
        if kind == EntryKind::Directory {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        }
    }

    /// Border style of a panel; the active panel is emphasized (feature 001).
    #[must_use]
    pub fn panel_border_style(self, active: bool) -> Style {
        if !active {
            return Style::new();
        }

        let style = Style::new().add_modifier(Modifier::BOLD);
        if self.colors_enabled {
            style.fg(Color::Cyan)
        } else {
            style
        }
    }

    /// Title style of a panel.
    #[must_use]
    pub fn panel_title_style(self, active: bool) -> Style {
        if active {
            Style::new().add_modifier(Modifier::BOLD)
        } else {
            Style::new()
        }
    }

    /// Style of the cursor row; reverse video works with any terminal palette.
    #[must_use]
    pub fn cursor_style(self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED)
    }

    /// Style of the mark indicator in front of a marked entry.
    #[must_use]
    pub fn mark_style(self) -> Style {
        if self.colors_enabled {
            Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::new().add_modifier(Modifier::BOLD)
        }
    }

    /// Style of temporary feedback shown in the status line.
    #[must_use]
    pub fn notice_style(self) -> Style {
        if self.colors_enabled {
            Style::new().fg(Color::Yellow)
        } else {
            Style::new()
        }
    }

    /// Emphasized warning style for irreversible actions.
    #[must_use]
    pub fn danger_style(self) -> Style {
        let style = Style::new().add_modifier(Modifier::BOLD);
        if self.colors_enabled {
            style.fg(Color::Red)
        } else {
            style
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::new(true)
    }
}

/// Returns true when a `NO_COLOR` value asks for plain output.
#[must_use]
pub fn no_color_requested(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

impl fmt::Display for EntryKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Directory => "directory",
            Self::Symlink => "symbolic link",
            Self::Executable => "executable",
            Self::Archive => "archive",
            Self::Regular => "regular file",
        };
        formatter.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_color_is_off_without_the_variable() {
        assert!(!no_color_requested(None));
        assert!(Theme::new(true).colors_enabled());
    }

    #[test]
    fn empty_no_color_value_does_not_disable_colors() {
        assert!(!no_color_requested(Some(OsStr::new(""))));
    }

    #[test]
    fn any_non_empty_no_color_value_disables_colors() {
        for value in ["1", "0", "false", "yes"] {
            assert!(
                no_color_requested(Some(OsStr::new(value))),
                "value {value:?} must disable colors"
            );
        }
    }

    #[test]
    fn directories_are_bold_blue() {
        let style = Theme::new(true).entry_style(EntryKind::Directory);

        assert_eq!(style.fg, Some(Color::Blue));
        assert!(style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn every_special_kind_uses_a_named_terminal_color() {
        let theme = Theme::new(true);

        assert_eq!(theme.entry_style(EntryKind::Symlink).fg, Some(Color::Cyan));
        assert_eq!(
            theme.entry_style(EntryKind::Executable).fg,
            Some(Color::Green)
        );
        assert_eq!(
            theme.entry_style(EntryKind::Archive).fg,
            Some(Color::Magenta)
        );
    }

    #[test]
    fn regular_files_keep_the_terminal_default() {
        let style = Theme::new(true).entry_style(EntryKind::Regular);

        assert_eq!(style.fg, None);
        assert!(style.add_modifier.is_empty());
    }

    #[test]
    fn no_color_removes_every_foreground_color() {
        let theme = Theme::new(false);

        for kind in [
            EntryKind::Directory,
            EntryKind::Symlink,
            EntryKind::Executable,
            EntryKind::Archive,
            EntryKind::Regular,
        ] {
            let style = theme.entry_style(kind);
            assert_eq!(style.fg, None, "kind {kind:?} must not set a color");
        }
    }

    #[test]
    fn active_panel_is_bold_and_cyan_with_colors() {
        let style = Theme::new(true).panel_border_style(true);

        assert_eq!(style.fg, Some(Color::Cyan));
        assert!(style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn active_panel_stays_bold_without_colors() {
        let style = Theme::new(false).panel_border_style(true);

        assert_eq!(style.fg, None);
        assert!(style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn inactive_panel_has_no_emphasis() {
        let style = Theme::new(true).panel_border_style(false);

        assert_eq!(style.fg, None);
        assert!(style.add_modifier.is_empty());
    }

    #[test]
    fn danger_style_is_bold_red_with_colors_and_bold_without() {
        let colored = Theme::new(true).danger_style();
        assert_eq!(colored.fg, Some(Color::Red));
        assert!(colored.add_modifier.contains(Modifier::BOLD));

        let plain = Theme::new(false).danger_style();
        assert_eq!(plain.fg, None);
        assert!(plain.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn kind_display_is_human_readable() {
        assert_eq!(EntryKind::Directory.to_string(), "directory");
        assert_eq!(EntryKind::Symlink.to_string(), "symbolic link");
    }

    #[test]
    fn cursor_uses_reverse_video() {
        assert!(
            Theme::new(true)
                .cursor_style()
                .add_modifier
                .contains(Modifier::REVERSED)
        );
        assert!(
            Theme::new(false)
                .cursor_style()
                .add_modifier
                .contains(Modifier::REVERSED),
            "reverse video is not a color and must survive NO_COLOR"
        );
    }

    #[test]
    fn marks_are_yellow_with_colors_and_bold_without() {
        let colored = Theme::new(true).mark_style();
        assert_eq!(colored.fg, Some(Color::Yellow));
        assert!(colored.add_modifier.contains(Modifier::BOLD));

        let plain = Theme::new(false).mark_style();
        assert_eq!(plain.fg, None);
        assert!(plain.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn notices_are_yellow_only_with_colors() {
        assert_eq!(Theme::new(true).notice_style().fg, Some(Color::Yellow));
        assert_eq!(Theme::new(false).notice_style().fg, None);
    }
}
