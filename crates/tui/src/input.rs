//! Translation from terminal key events to configured chords (feature 003).
//!
//! Crossterm reports key presses in its own vocabulary; the configuration
//! layer uses [`KeyChord`]. This module is the single place where the two meet,
//! so the mapping can be tested without a terminal.

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use rcommander_config::{Key, KeyChord, Modifiers};

/// What the pointer did, independent of the terminal library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerEvent {
    /// Terminal column of the event.
    pub column: u16,
    /// Terminal row of the event.
    pub row: u16,
    /// Kind of pointer action.
    pub kind: PointerKind,
}

/// Pointer actions the shell understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    /// Left button pressed.
    Click,
    /// Right button pressed (feature 020).
    ContextMenu,
    /// Wheel scrolled up.
    ScrollUp,
    /// Wheel scrolled down.
    ScrollDown,
}

/// Converts a crossterm mouse event to a pointer event.
///
/// Middle button, drags, releases and moves are ignored.
#[must_use]
pub fn pointer_event(event: MouseEvent) -> Option<PointerEvent> {
    let kind = match event.kind {
        MouseEventKind::Down(MouseButton::Left) => PointerKind::Click,
        MouseEventKind::Down(MouseButton::Right) => PointerKind::ContextMenu,
        MouseEventKind::ScrollUp => PointerKind::ScrollUp,
        MouseEventKind::ScrollDown => PointerKind::ScrollDown,
        _ => return None,
    };

    Some(PointerEvent {
        column: event.column,
        row: event.row,
        kind,
    })
}

/// One keystroke while the quick filter is being edited (feature 009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterInput {
    /// Append a printable character.
    Char(char),
    /// Remove the last character.
    Backspace,
    /// Keep the filter and leave editing mode.
    Confirm,
    /// Clear the filter and leave editing mode.
    Cancel,
}

/// Converts a key press to a quick-filter edit when the filter owns the
/// keyboard.
///
/// Only printable characters without Ctrl/Alt/Super are text. Enter confirms,
/// Esc cancels and Backspace edits; everything else is ignored so navigation
/// keys cannot move the panel behind the prompt.
#[must_use]
pub fn filter_input(event: KeyEvent) -> Option<FilterInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(FilterInput::Confirm),
        KeyCode::Esc => Some(FilterInput::Cancel),
        KeyCode::Backspace => Some(FilterInput::Backspace),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(FilterInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the integrated command line is being edited
/// (features 165–168).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandLineInput {
    /// Insert a printable character at the cursor.
    Char(char),
    /// Remove the character or byte before the cursor.
    Backspace,
    /// Remove the character or byte at the cursor.
    Delete,
    /// Move the cursor left.
    Left,
    /// Move the cursor right.
    Right,
    /// Move the cursor to the start of the line.
    Home,
    /// Move the cursor to the end of the line.
    End,
    /// Recall the previous command from command history.
    HistoryPrevious,
    /// Move forward in command history, restoring the draft at the end.
    HistoryNext,
    /// Complete the current path token.
    Complete,
    /// Execute the command line.
    Confirm,
    /// Discard the command line without executing it.
    Cancel,
}

/// Converts a key press to a command-line edit when the command line owns the
/// keyboard.
///
/// `Esc` and `Ctrl+C` cancel the input without executing anything. `Tab`
/// completes paths, arrow up/down navigate command history, and printable
/// characters without control modifiers edit the buffer. Other shortcuts are
/// ignored so panel actions cannot fire behind the input line.
#[must_use]
pub fn command_line_input(event: KeyEvent) -> Option<CommandLineInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    if event.code == KeyCode::Char('c')
        && event.modifiers.contains(KeyModifiers::CONTROL)
        && !event
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT)
    {
        return Some(CommandLineInput::Cancel);
    }

    match event.code {
        KeyCode::Enter => Some(CommandLineInput::Confirm),
        KeyCode::Esc => Some(CommandLineInput::Cancel),
        KeyCode::Tab => Some(CommandLineInput::Complete),
        KeyCode::Backspace => Some(CommandLineInput::Backspace),
        KeyCode::Delete => Some(CommandLineInput::Delete),
        KeyCode::Left => Some(CommandLineInput::Left),
        KeyCode::Right => Some(CommandLineInput::Right),
        KeyCode::Home => Some(CommandLineInput::Home),
        KeyCode::End => Some(CommandLineInput::End),
        KeyCode::Up => Some(CommandLineInput::HistoryPrevious),
        KeyCode::Down => Some(CommandLineInput::HistoryNext),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(CommandLineInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the command palette owns the keyboard (feature 003).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteInput {
    /// Append a printable character to the query.
    Char(char),
    /// Remove the last query character.
    Backspace,
    /// Run the selected command.
    Confirm,
    /// Close the palette without quitting.
    Cancel,
    /// Move the selection up.
    Up,
    /// Move the selection down.
    Down,
    /// Move the selection to the first match.
    Home,
    /// Move the selection to the last match.
    End,
}

/// One keystroke while keyboard shortcut help owns the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpInput {
    /// Close keyboard shortcut help.
    Cancel,
    /// Scroll up.
    Up,
    /// Scroll down.
    Down,
    /// Scroll to the first entry.
    Home,
}

/// Converts a key press to keyboard-help input.
#[must_use]
pub fn help_input(event: KeyEvent) -> Option<HelpInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Esc => Some(HelpInput::Cancel),
        KeyCode::Up => Some(HelpInput::Up),
        KeyCode::Down => Some(HelpInput::Down),
        KeyCode::Home => Some(HelpInput::Home),
        _ => None,
    }
}

/// Converts a key press to a palette input when the palette owns the keyboard.
///
/// Only printable characters without Ctrl/Alt/Super are text. Navigation keys,
/// Enter, Esc and Backspace are supported; everything else is ignored so panel
/// shortcuts cannot fire behind the modal.
#[must_use]
pub fn palette_input(event: KeyEvent) -> Option<PaletteInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(PaletteInput::Confirm),
        KeyCode::Esc => Some(PaletteInput::Cancel),
        KeyCode::Backspace => Some(PaletteInput::Backspace),
        KeyCode::Up => Some(PaletteInput::Up),
        KeyCode::Down => Some(PaletteInput::Down),
        KeyCode::Home => Some(PaletteInput::Home),
        KeyCode::End => Some(PaletteInput::End),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(PaletteInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the link dialog owns the keyboard (features 041, 042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkInput {
    /// Append a printable character to the active field.
    Char(char),
    /// Remove the last character from the active field.
    Backspace,
    /// Switch between the target and name fields.
    NextField,
    /// Submit the typed link request.
    Confirm,
    /// Close the dialog without creating anything.
    Cancel,
}

/// Converts a key press to a link-dialog input.
///
/// Tab and BackTab switch the active field of a symbolic-link dialog. Enter
/// confirms, Esc cancels and Backspace edits; unsupported keys are ignored so
/// panel shortcuts cannot fire behind the modal.
#[must_use]
pub fn link_input(event: KeyEvent) -> Option<LinkInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(LinkInput::Confirm),
        KeyCode::Esc => Some(LinkInput::Cancel),
        KeyCode::Backspace => Some(LinkInput::Backspace),
        KeyCode::Tab | KeyCode::BackTab => Some(LinkInput::NextField),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(LinkInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while a permission or ownership dialog owns the keyboard
/// (features 043 and 044).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionInput {
    /// Append a printable character to the active field.
    Char(char),
    /// Remove the last character from the active field.
    Backspace,
    /// Switch between the UID and GID fields.
    NextField,
    /// Validate and submit the change.
    Confirm,
    /// Close the dialog without changing anything.
    Cancel,
}

/// Converts a key press to a permission-dialog input.
///
/// Tab and BackTab switch between UID and GID. Enter applies, Esc cancels and
/// Backspace edits; unsupported keys are ignored so panel shortcuts cannot
/// fire behind the modal.
#[must_use]
pub fn permission_input(event: KeyEvent) -> Option<PermissionInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(PermissionInput::Confirm),
        KeyCode::Esc => Some(PermissionInput::Cancel),
        KeyCode::Backspace => Some(PermissionInput::Backspace),
        KeyCode::Tab | KeyCode::BackTab => Some(PermissionInput::NextField),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(PermissionInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the configuration dialog owns the keyboard
/// (feature 164).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigDialogInput {
    /// Move the selected row up.
    Up,
    /// Move the selected row down.
    Down,
    /// Select the first row.
    Home,
    /// Select the last row.
    End,
    /// Cycle the selected value backwards.
    ChangeBackward,
    /// Cycle or toggle the selected value forwards.
    ChangeForward,
    /// Apply the working configuration and close the dialog.
    Confirm,
    /// Discard the working configuration and close the dialog.
    Cancel,
}

/// Converts a key press to a configuration-dialog input.
///
/// The dialog owns the keyboard while open, so unsupported keys and shortcuts
/// are ignored instead of reaching the panels behind it.
#[must_use]
pub fn config_dialog_input(event: KeyEvent) -> Option<ConfigDialogInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(ConfigDialogInput::Confirm),
        KeyCode::Esc => Some(ConfigDialogInput::Cancel),
        KeyCode::Up => Some(ConfigDialogInput::Up),
        KeyCode::Down => Some(ConfigDialogInput::Down),
        KeyCode::Home => Some(ConfigDialogInput::Home),
        KeyCode::End => Some(ConfigDialogInput::End),
        KeyCode::Left => Some(ConfigDialogInput::ChangeBackward),
        KeyCode::Right => Some(ConfigDialogInput::ChangeForward),
        KeyCode::Char(' ')
            if !event.modifiers.intersects(
                KeyModifiers::CONTROL
                    | KeyModifiers::ALT
                    | KeyModifiers::SUPER
                    | KeyModifiers::HYPER
                    | KeyModifiers::META,
            ) =>
        {
            Some(ConfigDialogInput::ChangeForward)
        }
        _ => None,
    }
}

/// One keystroke while the batch rename dialog owns the keyboard
/// (features 051–057, 059–065, 070, 072).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchRenameInput {
    /// Append a printable character to the active parameter field.
    Char(char),
    /// Remove the last character from the active parameter field.
    Backspace,
    /// Confirm the rule menu, parameter field or whole dialog.
    Confirm,
    /// Cancel the rule menu, parameter field or whole dialog.
    Cancel,
    /// Move the rule or menu selection up.
    Up,
    /// Move the rule or menu selection down.
    Down,
    /// Delete the selected rule.
    Delete,
}

/// Converts a key press to a batch-rename dialog input.
///
/// The dialog owns the keyboard while open; Ctrl/Alt shortcuts are ignored so
/// panel actions cannot fire behind the modal.
#[must_use]
pub fn batch_rename_input(event: KeyEvent) -> Option<BatchRenameInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Enter => Some(BatchRenameInput::Confirm),
        KeyCode::Esc => Some(BatchRenameInput::Cancel),
        KeyCode::Backspace => Some(BatchRenameInput::Backspace),
        KeyCode::Up => Some(BatchRenameInput::Up),
        KeyCode::Down => Some(BatchRenameInput::Down),
        KeyCode::Delete => Some(BatchRenameInput::Delete),
        KeyCode::Char(character)
            if !character.is_control()
                && !event.modifiers.intersects(
                    KeyModifiers::CONTROL
                        | KeyModifiers::ALT
                        | KeyModifiers::SUPER
                        | KeyModifiers::HYPER
                        | KeyModifiers::META,
                ) =>
        {
            Some(BatchRenameInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the search dialog owns the keyboard
/// (features 073–084, 086–089, 192).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchInput {
    /// Append a printable character to the focused field.
    Char(char),
    /// Insert a space or toggle a checkbox in the focused field.
    Space,
    /// Remove the last character from a text field.
    Backspace,
    /// Focus the next field.
    NextField,
    /// Switch to the previous search mode.
    PreviousMode,
    /// Switch to the next search mode.
    NextMode,
    /// Validate and run the current search mode.
    Run,
    /// Validate and save the current filter into the configuration.
    Save,
    /// Close the dialog without running anything.
    Cancel,
}

/// Converts a key press to a search-dialog input.
///
/// Up/Left cycle to the previous mode and Down/Right to the next one, so
/// every mode is reachable without function keys. Tab switches fields,
/// Enter runs, Esc cancels and Ctrl+S saves the filter. Unsupported
/// shortcuts are ignored so panel actions cannot fire behind the modal.
#[must_use]
pub fn search_input(event: KeyEvent) -> Option<SearchInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    let control = event.modifiers.contains(KeyModifiers::CONTROL);
    let blocked = event.modifiers.intersects(
        KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META,
    );

    match event.code {
        KeyCode::Enter if !control && !blocked => Some(SearchInput::Run),
        KeyCode::Esc if !blocked => Some(SearchInput::Cancel),
        KeyCode::Backspace if !control && !blocked => Some(SearchInput::Backspace),
        KeyCode::Tab | KeyCode::BackTab if !control && !blocked => Some(SearchInput::NextField),
        KeyCode::Up | KeyCode::Left if !control && !blocked => Some(SearchInput::PreviousMode),
        KeyCode::Down | KeyCode::Right if !control && !blocked => Some(SearchInput::NextMode),
        KeyCode::Char(character) if control && !blocked && matches!(character, 's' | 'S') => {
            Some(SearchInput::Save)
        }
        KeyCode::Char(' ') if !control && !blocked => Some(SearchInput::Space),
        KeyCode::Char(character) if !character.is_control() && !control && !blocked => {
            Some(SearchInput::Char(character))
        }
        _ => None,
    }
}

/// One keystroke while the virtual results panel owns the keyboard
/// (feature 087).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualPanelInput {
    /// Move the cursor one result up.
    Up,
    /// Move the cursor one result down.
    Down,
    /// Move the cursor one page up.
    PageUp,
    /// Move the cursor one page down.
    PageDown,
    /// Move to the first result.
    Home,
    /// Move to the last result.
    End,
    /// Reveal the selected result location in the active panel, or enter an
    /// archive directory.
    Open,
    /// Toggle a mark on the current archive entry.
    ToggleMark,
    /// Move to the parent directory inside an archive.
    Parent,
    /// Close the virtual panel.
    Close,
}

/// Converts a key press to a virtual-panel input.
///
/// The virtual panel owns the keyboard while open; only navigation keys,
/// Enter and Esc are mapped.
#[must_use]
pub fn virtual_panel_input(event: KeyEvent) -> Option<VirtualPanelInput> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    match event.code {
        KeyCode::Up => Some(VirtualPanelInput::Up),
        KeyCode::Down => Some(VirtualPanelInput::Down),
        KeyCode::PageUp => Some(VirtualPanelInput::PageUp),
        KeyCode::PageDown => Some(VirtualPanelInput::PageDown),
        KeyCode::Home => Some(VirtualPanelInput::Home),
        KeyCode::End => Some(VirtualPanelInput::End),
        KeyCode::Enter => Some(VirtualPanelInput::Open),
        KeyCode::Char(' ') => Some(VirtualPanelInput::ToggleMark),
        KeyCode::Backspace => Some(VirtualPanelInput::Parent),
        KeyCode::Esc => Some(VirtualPanelInput::Close),
        _ => None,
    }
}

/// Converts a key press to the equivalent configured chord.
///
/// Returns `None` for key releases, repeats, unknown keys and modifiers that
/// the configuration grammar cannot express (Super, Hyper, Meta).
#[must_use]
pub fn chord_for(event: KeyEvent) -> Option<KeyChord> {
    if event.kind != KeyEventKind::Press {
        return None;
    }

    let pressed = event.modifiers;
    if pressed.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) {
        return None;
    }

    let (shift_from_code, key) = match event.code {
        KeyCode::Char(' ') => (false, Key::Space),
        KeyCode::Char(character) => (false, Key::Char(character.to_ascii_lowercase())),
        KeyCode::Tab => (false, Key::Tab),
        KeyCode::BackTab => (true, Key::Tab),
        KeyCode::Enter => (false, Key::Enter),
        KeyCode::Esc => (false, Key::Esc),
        KeyCode::Backspace => (false, Key::Backspace),
        KeyCode::Delete => (false, Key::Delete),
        KeyCode::Insert => (false, Key::Insert),
        KeyCode::Home => (false, Key::Home),
        KeyCode::End => (false, Key::End),
        KeyCode::PageUp => (false, Key::PageUp),
        KeyCode::PageDown => (false, Key::PageDown),
        KeyCode::Up => (false, Key::Up),
        KeyCode::Down => (false, Key::Down),
        KeyCode::Left => (false, Key::Left),
        KeyCode::Right => (false, Key::Right),
        KeyCode::F(number) => (false, Key::F(number)),
        _ => return None,
    };

    let modifiers = Modifiers {
        ctrl: pressed.contains(KeyModifiers::CONTROL),
        alt: pressed.contains(KeyModifiers::ALT),
        shift: pressed.contains(KeyModifiers::SHIFT) || shift_from_code,
    };

    Some(KeyChord::new(modifiers, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn link_input_switches_fields_and_ignores_shortcuts() {
        assert_eq!(
            link_input(press(KeyCode::Tab, KeyModifiers::NONE)),
            Some(LinkInput::NextField)
        );
        assert_eq!(
            link_input(press(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(LinkInput::NextField)
        );
        assert_eq!(
            link_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(LinkInput::Confirm)
        );
        assert_eq!(
            link_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(LinkInput::Cancel)
        );
        assert_eq!(
            link_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(LinkInput::Char('a'))
        );
        assert_eq!(
            link_input(press(KeyCode::Char('a'), KeyModifiers::CONTROL)),
            None
        );
    }

    #[test]
    fn batch_rename_input_accepts_editing_navigation_and_ignores_shortcuts() {
        assert_eq!(
            batch_rename_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(BatchRenameInput::Char('a'))
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(BatchRenameInput::Char(' '))
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(BatchRenameInput::Confirm)
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(BatchRenameInput::Cancel)
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Delete, KeyModifiers::NONE)),
            Some(BatchRenameInput::Delete)
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(BatchRenameInput::Down)
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Char('z'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            batch_rename_input(press(KeyCode::Char('r'), KeyModifiers::ALT)),
            None
        );
    }

    #[test]
    fn permission_input_switches_fields_and_ignores_shortcuts() {
        assert_eq!(
            permission_input(press(KeyCode::Tab, KeyModifiers::NONE)),
            Some(PermissionInput::NextField)
        );
        assert_eq!(
            permission_input(press(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(PermissionInput::NextField)
        );
        assert_eq!(
            permission_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(PermissionInput::Confirm)
        );
        assert_eq!(
            permission_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(PermissionInput::Cancel)
        );
        assert_eq!(
            permission_input(press(KeyCode::Char('6'), KeyModifiers::NONE)),
            Some(PermissionInput::Char('6'))
        );
        assert_eq!(
            permission_input(press(KeyCode::Char('6'), KeyModifiers::CONTROL)),
            None
        );
    }

    #[test]
    fn control_letter_becomes_a_chord() {
        let chord = chord_for(press(KeyCode::Char('p'), KeyModifiers::CONTROL));

        assert_eq!(chord, Some("Ctrl+P".parse().expect("chord parses")));
    }

    #[test]
    fn plain_characters_are_case_insensitive() {
        assert_eq!(
            chord_for(press(KeyCode::Char('P'), KeyModifiers::SHIFT)),
            Some("Shift+P".parse().expect("chord parses"))
        );
        assert_eq!(
            chord_for(press(KeyCode::Char('p'), KeyModifiers::NONE)),
            Some("p".parse().expect("chord parses"))
        );
    }

    #[test]
    fn named_keys_keep_their_names() {
        assert_eq!(
            chord_for(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some("Enter".parse().expect("chord parses"))
        );
        assert_eq!(
            chord_for(press(KeyCode::PageDown, KeyModifiers::NONE)),
            Some("PageDown".parse().expect("chord parses"))
        );
        assert_eq!(
            chord_for(press(KeyCode::Up, KeyModifiers::CONTROL)),
            Some("Ctrl+Up".parse().expect("chord parses"))
        );
    }

    #[test]
    fn space_is_a_named_key() {
        assert_eq!(
            chord_for(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some("Space".parse().expect("chord parses"))
        );
    }

    #[test]
    fn shift_tab_is_normalized() {
        let expected = "Shift+Tab".parse().expect("chord parses");

        assert_eq!(
            chord_for(press(KeyCode::Tab, KeyModifiers::SHIFT)),
            Some(expected)
        );
        assert_eq!(
            chord_for(press(KeyCode::BackTab, KeyModifiers::NONE)),
            Some(expected)
        );
    }

    #[test]
    fn function_keys_are_translated() {
        assert_eq!(
            chord_for(press(KeyCode::F(5), KeyModifiers::NONE)),
            Some("F5".parse().expect("chord parses"))
        );
    }

    #[test]
    fn releases_and_repeats_are_ignored() {
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, kind);

            assert_eq!(chord_for(event), None, "kind {kind:?} must be ignored");
        }
    }

    #[test]
    fn unsupported_modifiers_are_ignored() {
        assert_eq!(
            chord_for(press(KeyCode::Char('p'), KeyModifiers::SUPER)),
            None
        );
        assert_eq!(
            chord_for(press(KeyCode::Char('p'), KeyModifiers::META)),
            None
        );
    }

    #[test]
    fn unknown_keys_are_ignored() {
        assert_eq!(
            chord_for(press(KeyCode::CapsLock, KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn translated_chords_resolve_through_the_keymap() {
        use rcommander_config::{Action, KeyProfile, Keymap};

        let keymap = Keymap::for_profile(KeyProfile::Default);

        let palette =
            chord_for(press(KeyCode::Char('p'), KeyModifiers::CONTROL)).expect("Ctrl+P translates");
        let switch = chord_for(press(KeyCode::Tab, KeyModifiers::NONE)).expect("Tab translates");
        let cancel = chord_for(press(KeyCode::Esc, KeyModifiers::NONE)).expect("Esc translates");

        assert_eq!(keymap.action_for(&palette), Some(Action::CommandPalette));
        assert_eq!(keymap.action_for(&switch), Some(Action::SwitchPanel));
        assert_eq!(keymap.action_for(&cancel), Some(Action::Cancel));
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn command_line_input_maps_editing_history_completion_and_cancel() {
        assert_eq!(
            command_line_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(CommandLineInput::Char('a'))
        );
        assert_eq!(
            command_line_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(CommandLineInput::Char(' '))
        );
        assert_eq!(
            command_line_input(press(KeyCode::Up, KeyModifiers::NONE)),
            Some(CommandLineInput::HistoryPrevious)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(CommandLineInput::HistoryNext)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Tab, KeyModifiers::NONE)),
            Some(CommandLineInput::Complete)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(CommandLineInput::Confirm)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(CommandLineInput::Cancel)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(CommandLineInput::Cancel)
        );
        assert_eq!(
            command_line_input(press(KeyCode::Char('z'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            command_line_input(press(KeyCode::Char('x'), KeyModifiers::ALT)),
            None
        );
    }

    #[test]
    fn filter_input_accepts_text_and_editing_keys() {
        assert_eq!(
            filter_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(FilterInput::Char('a'))
        );
        assert_eq!(
            filter_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(FilterInput::Char(' '))
        );
        assert_eq!(
            filter_input(press(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(FilterInput::Backspace)
        );
        assert_eq!(
            filter_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(FilterInput::Confirm)
        );
        assert_eq!(
            filter_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(FilterInput::Cancel)
        );
    }

    #[test]
    fn filter_input_ignores_navigation_and_shortcuts() {
        for event in [
            press(KeyCode::Up, KeyModifiers::NONE),
            press(KeyCode::Tab, KeyModifiers::NONE),
            press(KeyCode::Char('f'), KeyModifiers::CONTROL),
            press(KeyCode::Char('x'), KeyModifiers::ALT),
            press(KeyCode::F(5), KeyModifiers::NONE),
        ] {
            assert_eq!(filter_input(event), None, "event {event:?}");
        }
    }

    #[test]
    fn left_click_becomes_a_pointer_click() {
        let event = pointer_event(mouse(MouseEventKind::Down(MouseButton::Left), 12, 4));

        assert_eq!(
            event,
            Some(PointerEvent {
                column: 12,
                row: 4,
                kind: PointerKind::Click,
            })
        );
    }

    #[test]
    fn right_click_requests_a_context_menu() {
        let event = pointer_event(mouse(MouseEventKind::Down(MouseButton::Right), 7, 9));

        assert_eq!(
            event.map(|event| event.kind),
            Some(PointerKind::ContextMenu)
        );
    }

    #[test]
    fn palette_input_accepts_text_editing_and_navigation() {
        assert_eq!(
            palette_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(PaletteInput::Char('a'))
        );
        assert_eq!(
            palette_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(PaletteInput::Char(' '))
        );
        assert_eq!(
            palette_input(press(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(PaletteInput::Backspace)
        );
        assert_eq!(
            palette_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(PaletteInput::Confirm)
        );
        assert_eq!(
            palette_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(PaletteInput::Cancel)
        );
        assert_eq!(
            palette_input(press(KeyCode::Up, KeyModifiers::NONE)),
            Some(PaletteInput::Up)
        );
        assert_eq!(
            palette_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(PaletteInput::Down)
        );
        assert_eq!(
            palette_input(press(KeyCode::Home, KeyModifiers::NONE)),
            Some(PaletteInput::Home)
        );
        assert_eq!(
            palette_input(press(KeyCode::End, KeyModifiers::NONE)),
            Some(PaletteInput::End)
        );
    }

    #[test]
    fn palette_input_ignores_shortcuts_and_other_keys() {
        for event in [
            press(KeyCode::Tab, KeyModifiers::NONE),
            press(KeyCode::Char('f'), KeyModifiers::CONTROL),
            press(KeyCode::Char('x'), KeyModifiers::ALT),
            press(KeyCode::F(5), KeyModifiers::NONE),
        ] {
            assert_eq!(palette_input(event), None, "event {event:?}");
        }
    }

    #[test]
    fn wheel_events_become_scrolls() {
        assert_eq!(
            pointer_event(mouse(MouseEventKind::ScrollUp, 1, 2)).map(|event| event.kind),
            Some(PointerKind::ScrollUp)
        );
        assert_eq!(
            pointer_event(mouse(MouseEventKind::ScrollDown, 1, 2)).map(|event| event.kind),
            Some(PointerKind::ScrollDown)
        );
    }

    #[test]
    fn other_buttons_and_moves_are_ignored() {
        for kind in [
            MouseEventKind::Down(MouseButton::Middle),
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            assert_eq!(pointer_event(mouse(kind, 1, 1)), None, "kind {kind:?}");
        }
    }
    #[test]
    fn config_dialog_input_maps_navigation_editing_and_confirmation() {
        assert_eq!(
            config_dialog_input(press(KeyCode::Up, KeyModifiers::NONE)),
            Some(ConfigDialogInput::Up)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(ConfigDialogInput::Down)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Home, KeyModifiers::NONE)),
            Some(ConfigDialogInput::Home)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::End, KeyModifiers::NONE)),
            Some(ConfigDialogInput::End)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Left, KeyModifiers::NONE)),
            Some(ConfigDialogInput::ChangeBackward)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Right, KeyModifiers::NONE)),
            Some(ConfigDialogInput::ChangeForward)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(ConfigDialogInput::ChangeForward)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(ConfigDialogInput::Confirm)
        );
        assert_eq!(
            config_dialog_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(ConfigDialogInput::Cancel)
        );
    }

    #[test]
    fn config_dialog_input_ignores_shortcuts_and_other_keys() {
        for event in [
            press(KeyCode::Tab, KeyModifiers::NONE),
            press(KeyCode::Backspace, KeyModifiers::NONE),
            press(KeyCode::Char(' '), KeyModifiers::CONTROL),
            press(KeyCode::Char('f'), KeyModifiers::CONTROL),
            press(KeyCode::Char('x'), KeyModifiers::ALT),
            press(KeyCode::F(5), KeyModifiers::NONE),
        ] {
            assert_eq!(config_dialog_input(event), None, "event {event:?}");
        }
    }

    #[test]
    fn search_input_maps_modes_fields_run_save_and_cancel() {
        assert_eq!(
            search_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            Some(SearchInput::Char('a'))
        );
        assert_eq!(
            search_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(SearchInput::Space)
        );
        assert_eq!(
            search_input(press(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(SearchInput::Backspace)
        );
        assert_eq!(
            search_input(press(KeyCode::Tab, KeyModifiers::NONE)),
            Some(SearchInput::NextField)
        );
        assert_eq!(
            search_input(press(KeyCode::Up, KeyModifiers::NONE)),
            Some(SearchInput::PreviousMode)
        );
        assert_eq!(
            search_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(SearchInput::NextMode)
        );
        assert_eq!(
            search_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(SearchInput::Run)
        );
        assert_eq!(
            search_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(SearchInput::Cancel)
        );
        assert_eq!(
            search_input(press(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            Some(SearchInput::Save)
        );
        for event in [
            press(KeyCode::F(5), KeyModifiers::NONE),
            press(KeyCode::Char('x'), KeyModifiers::ALT),
            press(KeyCode::Char('x'), KeyModifiers::CONTROL),
        ] {
            assert_eq!(search_input(event), None, "event {event:?}");
        }
    }

    #[test]
    fn virtual_panel_input_maps_navigation_open_and_close() {
        assert_eq!(
            virtual_panel_input(press(KeyCode::Up, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Up)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Down, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Down)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::PageUp, KeyModifiers::NONE)),
            Some(VirtualPanelInput::PageUp)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::PageDown, KeyModifiers::NONE)),
            Some(VirtualPanelInput::PageDown)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Home, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Home)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::End, KeyModifiers::NONE)),
            Some(VirtualPanelInput::End)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Enter, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Open)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Char(' '), KeyModifiers::NONE)),
            Some(VirtualPanelInput::ToggleMark)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Backspace, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Parent)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Esc, KeyModifiers::NONE)),
            Some(VirtualPanelInput::Close)
        );
        assert_eq!(
            virtual_panel_input(press(KeyCode::Char('a'), KeyModifiers::NONE)),
            None
        );
    }
}
