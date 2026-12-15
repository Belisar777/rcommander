//! Translation from terminal key events to configured chords (feature 003).
//!
//! Crossterm reports key presses in its own vocabulary; the configuration
//! layer uses [`KeyChord`]. This module is the single place where the two meet,
//! so the mapping can be tested without a terminal.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use rcommander_config::{Key, KeyChord, Modifiers};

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
}
