//! Key chords, profiles and keymap conflict detection (features 003, 150–154).
//!
//! Chords are written as `Ctrl+Shift+P`, `F5`, `Tab` or a single character.
//! Parsing is case-insensitive for named keys and modifiers, and the canonical
//! display form can be parsed back to the same chord.
//!
//! The `default` profile never requires F1–F10, as demanded by `SPEC.md` §5;
//! those keys are only accepted in the optional `mc` profile. Terminals deliver
//! several Ctrl+letter combinations as the same byte sequence as named keys, so
//! parsing canonicalizes `Ctrl+M` to `Enter`, `Ctrl+I` to `Tab`, `Ctrl+H` to
//! `Backspace` and `Ctrl+[` to `Esc`. See ADR-015.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

use crate::model::KeyProfile;

/// Modifier keys held while pressing a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    /// Control key.
    pub ctrl: bool,
    /// Alt (Meta) key.
    pub alt: bool,
    /// Shift key.
    pub shift: bool,
}

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
    };

    /// Control only.
    pub const CTRL: Self = Self {
        ctrl: true,
        alt: false,
        shift: false,
    };

    /// Alt only.
    pub const ALT: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
    };

    /// Shift only.
    pub const SHIFT: Self = Self {
        ctrl: false,
        alt: false,
        shift: true,
    };

    /// True when no modifier is pressed.
    pub const fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift
    }
}

/// Key part of a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// Printable character, stored lowercase for ASCII letters.
    Char(char),
    /// Enter / Return key.
    Enter,
    /// Tab key.
    Tab,
    /// Escape key.
    Esc,
    /// Backspace key.
    Backspace,
    /// Delete key.
    Delete,
    /// Insert key.
    Insert,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Space bar.
    Space,
    /// Function key `F1`–`F24`.
    F(u8),
}

impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(character) => write!(formatter, "{character}"),
            Self::Enter => formatter.write_str("Enter"),
            Self::Tab => formatter.write_str("Tab"),
            Self::Esc => formatter.write_str("Esc"),
            Self::Backspace => formatter.write_str("Backspace"),
            Self::Delete => formatter.write_str("Delete"),
            Self::Insert => formatter.write_str("Insert"),
            Self::Home => formatter.write_str("Home"),
            Self::End => formatter.write_str("End"),
            Self::PageUp => formatter.write_str("PageUp"),
            Self::PageDown => formatter.write_str("PageDown"),
            Self::Up => formatter.write_str("Up"),
            Self::Down => formatter.write_str("Down"),
            Self::Left => formatter.write_str("Left"),
            Self::Right => formatter.write_str("Right"),
            Self::Space => formatter.write_str("Space"),
            Self::F(number) => write!(formatter, "F{number}"),
        }
    }
}

/// A key together with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Modifiers held with the key.
    pub modifiers: Modifiers,
    /// The key itself.
    pub key: Key,
}

impl KeyChord {
    /// Builds a chord, canonicalizing combinations the terminal cannot tell
    /// apart from a named key.
    #[must_use]
    pub const fn new(modifiers: Modifiers, key: Key) -> Self {
        if modifiers.ctrl && !modifiers.alt && !modifiers.shift {
            if let Key::Char(character) = key {
                match character {
                    'm' => {
                        return Self {
                            modifiers: Modifiers::NONE,
                            key: Key::Enter,
                        };
                    }
                    'i' => {
                        return Self {
                            modifiers: Modifiers::NONE,
                            key: Key::Tab,
                        };
                    }
                    'h' => {
                        return Self {
                            modifiers: Modifiers::NONE,
                            key: Key::Backspace,
                        };
                    }
                    '[' => {
                        return Self {
                            modifiers: Modifiers::NONE,
                            key: Key::Esc,
                        };
                    }
                    _ => {}
                }
            }
        }

        Self { modifiers, key }
    }

    /// Builds a chord without modifiers.
    #[must_use]
    pub const fn plain(key: Key) -> Self {
        Self::new(Modifiers::NONE, key)
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.ctrl {
            formatter.write_str("Ctrl+")?;
        }
        if self.modifiers.alt {
            formatter.write_str("Alt+")?;
        }
        if self.modifiers.shift {
            formatter.write_str("Shift+")?;
        }

        match self.key {
            Key::Char(character) if character.is_ascii_alphabetic() => {
                write!(formatter, "{}", character.to_ascii_uppercase())
            }
            key => write!(formatter, "{key}"),
        }
    }
}

impl FromStr for KeyChord {
    type Err = KeymapError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl KeyChord {
    /// Parses a chord written by the user.
    ///
    /// Whitespace around `+` is ignored, modifiers and key names are
    /// case-insensitive.
    pub fn parse(text: &str) -> Result<Self, KeymapError> {
        let input = text.trim();

        if input.is_empty() {
            return Err(invalid(input, "chord is empty"));
        }

        let mut modifiers = Modifiers::NONE;
        let mut key = None;

        for part in input.split('+') {
            let part = part.trim();

            if part.is_empty() {
                return Err(invalid(
                    input,
                    "empty part; the '+' key cannot be used in a chord",
                ));
            }

            if let Some(modifier) = parse_modifier(part) {
                let slot = match modifier {
                    Modifier::Ctrl => &mut modifiers.ctrl,
                    Modifier::Alt => &mut modifiers.alt,
                    Modifier::Shift => &mut modifiers.shift,
                };

                if *slot {
                    return Err(invalid(input, format!("modifier {part} is repeated")));
                }
                *slot = true;
            } else {
                if key.is_some() {
                    return Err(invalid(input, "chord has more than one key"));
                }
                key = Some(parse_key(input, part)?);
            }
        }

        let key = key.ok_or_else(|| invalid(input, "chord has no key"))?;

        Ok(Self::new(modifiers, key))
    }
}

/// Action that can be bound to a key chord.
///
/// Only the mandatory actions from `SPEC.md` §5 are modelled here; further
/// actions are added together with the stages that implement them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Switch the active panel (feature 002).
    SwitchPanel,
    /// Move the cursor up one entry.
    MoveUp,
    /// Move the cursor down one entry.
    MoveDown,
    /// Move the cursor one page up.
    MovePageUp,
    /// Move the cursor one page down.
    MovePageDown,
    /// Move the cursor to the first entry.
    MoveHome,
    /// Move the cursor to the last entry.
    MoveEnd,
    /// Open or enter the selected entry.
    Open,
    /// Open the selected file in the configured external editor (feature 132).
    Edit,
    /// Run the selected executable after explicit confirmation.
    Run,
    /// Go to the parent directory.
    ParentDirectory,
    /// Mark or unmark the selected entry.
    ToggleSelection,
    /// Show or hide entries whose name starts with a dot (feature 006).
    ToggleHidden,
    /// Cycle the sort key of the active panel (feature 007).
    CycleSort,
    /// Start the quick filter for the active panel (feature 009).
    QuickFilter,
    /// Go back in the active panel's directory history (feature 012).
    HistoryBack,
    /// Go forward in the active panel's directory history (feature 012).
    HistoryForward,
    /// Show the list of favorite directories (feature 013).
    ShowFavorites,
    /// Show information about the selected entry (feature 016).
    FileInfo,
    /// Open the search and metadata dialog (features 073–084, 086–089, 192).
    Search,
    /// Toggle a plain-text or metadata preview in the other panel (feature 015).
    QuickPreview,
    /// Extract selected archive entries or the current archive (features 090–092, 099–101).
    ExtractArchive,
    /// Create a new archive from the active panel directory (features 090, 092).
    CreateArchive,
    /// Add marked entries to an archive (feature 103).
    AddToArchive,
    /// Test archive integrity (features 105–106).
    TestArchive,
    /// Select visible entries by a shell-like mask (feature 034).
    SelectByMask,
    /// Select visible entries by a regular expression (feature 036).
    SelectByRegex,
    /// Invert marks on visible entries (feature 035).
    InvertSelection,
    /// Open the TUI configuration dialog (feature 164).
    ConfigDialog,
    /// Reload the TOML configuration while the application is running
    /// (feature 162).
    ReloadConfiguration,
    /// Open the command palette (feature 003).
    CommandPalette,
    /// Show keyboard shortcuts (feature 003).
    KeyboardHelp,
    /// Open the integrated command line (feature 165).
    CommandLine,
    /// Run a command line program with the selected paths as arguments
    /// (features 174–176).
    RunCommandWithSelection,
    /// Switch to the configured interactive shell in the active directory
    /// (feature 169).
    Shell,
    /// Open Bash in the active directory (feature 170).
    Bash,
    /// Open Zsh in the active directory (feature 171).
    Zsh,
    /// Open a terminal emulator in the active directory (feature 173).
    OpenTerminal,
    /// Create an empty file (feature 027).
    CreateFile,
    /// Create a new directory (feature 026).
    CreateDirectory,
    /// Rename the selected entry (feature 025).
    Rename,
    /// Open the batch rename dialog for marked or current entries
    /// (features 051–057, 059–065, 070, 072).
    BatchRename,
    /// Undo the last undoable operation such as a batch rename
    /// (features 050, 071).
    Undo,
    /// Copy the selected entry (feature 023).
    Copy,
    /// Copy the name of the selected entry to the clipboard (feature 037).
    CopyName,
    /// Copy the path of the selected entry to the clipboard (feature 038).
    CopyPath,
    /// Copy the names of marked entries to the clipboard (feature 039).
    CopyMarked,
    /// Move the selected entry into the other panel (feature 024).
    Move,
    /// Permanently delete the current or marked entries (features 030 and 032).
    Delete,
    /// Create a symbolic link (feature 041).
    Symlink,
    /// Create a hard link to the selected entry (feature 042).
    Hardlink,
    /// Change permission bits of the selected entry (feature 043).
    Chmod,
    /// Change numeric owner and group of the selected entry (feature 044).
    Chown,
    /// Open the saved remote connection profiles (features 120, 123).
    ShowConnections,
    /// Copy the selected entry into the other panel through the transfer worker
    /// (features 124, 128, 129).
    CopyToOtherPanel,
    /// Request cancellation of the running background transfer
    /// (features 128, 129).
    CancelTransfer,
    /// Pause the running background transfer at a safe checkpoint (feature 185).
    PauseTransfer,
    /// Resume the paused background transfer (feature 186).
    ResumeTransfer,
    /// Plan and confirm a one-way directory synchronization (features 047,
    /// 189, 190). Bidirectional synchronization (feature 191) is not offered.
    SynchronizeDirectories,
    /// Close a dialog or cancel the current operation.
    Cancel,
}

impl fmt::Display for Action {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::SwitchPanel => "switch panel",
            Self::MoveUp => "move up",
            Self::MoveDown => "move down",
            Self::MovePageUp => "page up",
            Self::MovePageDown => "page down",
            Self::MoveHome => "home",
            Self::MoveEnd => "end",
            Self::Open => "open",
            Self::Edit => "edit in external editor",
            Self::Run => "run executable",
            Self::ParentDirectory => "parent directory",
            Self::ToggleSelection => "toggle selection",
            Self::ToggleHidden => "toggle hidden files",
            Self::CycleSort => "cycle sort",
            Self::QuickFilter => "quick filter",
            Self::HistoryBack => "history back",
            Self::HistoryForward => "history forward",
            Self::ShowFavorites => "favorite directories",
            Self::FileInfo => "file info",
            Self::Search => "search",
            Self::QuickPreview => "quick preview",
            Self::ExtractArchive => "extract archive",
            Self::CreateArchive => "create archive",
            Self::AddToArchive => "add to archive",
            Self::TestArchive => "test archive integrity",
            Self::SelectByMask => "select by mask",
            Self::SelectByRegex => "select by regex",
            Self::InvertSelection => "invert selection",
            Self::ConfigDialog => "configuration",
            Self::ReloadConfiguration => "reload configuration",
            Self::CommandPalette => "command palette",
            Self::KeyboardHelp => "keyboard help",
            Self::CommandLine => "command line",
            Self::RunCommandWithSelection => "run command with selection",
            Self::Shell => "open shell",
            Self::Bash => "open Bash",
            Self::Zsh => "open Zsh",
            Self::OpenTerminal => "open terminal in directory",
            Self::CreateFile => "create file",
            Self::CreateDirectory => "create directory",
            Self::Rename => "rename",
            Self::BatchRename => "batch rename",
            Self::Undo => "undo",
            Self::Copy => "copy",
            Self::CopyName => "copy name",
            Self::CopyPath => "copy path",
            Self::CopyMarked => "copy marked",
            Self::Move => "move",
            Self::Delete => "delete",
            Self::Symlink => "create symbolic link",
            Self::Hardlink => "create hard link",
            Self::Chmod => "change permissions",
            Self::Chown => "change owner",
            Self::ShowConnections => "remote connections",
            Self::CopyToOtherPanel => "copy to other panel",
            Self::CancelTransfer => "cancel transfer",
            Self::PauseTransfer => "pause transfer",
            Self::ResumeTransfer => "resume transfer",
            Self::SynchronizeDirectories => "synchronize directories",
            Self::Cancel => "cancel",
        };
        formatter.write_str(name)
    }
}

/// One key map entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// Chord that triggers the action.
    pub chord: KeyChord,
    /// Action triggered by the chord.
    pub action: Action,
}

/// Errors from chord parsing and keymap construction.
#[derive(Debug, Error)]
pub enum KeymapError {
    /// The chord text cannot be interpreted.
    #[error("invalid key chord '{input}': {reason}")]
    Parse {
        /// Original chord text.
        input: String,
        /// What is wrong with it.
        reason: String,
    },

    /// The chord is already bound to another action.
    #[error("key chord '{chord}' is already bound to {existing}")]
    Conflict {
        /// Offending chord.
        chord: KeyChord,
        /// Action that already owns the chord.
        existing: Action,
    },

    /// The chord cannot reach the application in this profile.
    #[error("key chord '{chord}' is not available in profile '{profile}': {reason}")]
    Undeliverable {
        /// Offending chord.
        chord: KeyChord,
        /// Profile that rejected it.
        profile: &'static str,
        /// Explanation and suggested alternative.
        reason: String,
    },
}

impl KeyProfile {
    /// True when the profile may rely on F1–F10.
    pub const fn allows_function_keys(self) -> bool {
        matches!(self, Self::Mc)
    }

    /// Human readable profile name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Mc => "mc",
        }
    }
}

/// Actions whose default chords are part of the mandatory minimum.
///
/// `SPEC.md` §5 requires these operations without F1–F10, so a configuration
/// value may not silently take their chords away.
const fn is_mandatory(action: Action) -> bool {
    matches!(
        action,
        Action::SwitchPanel
            | Action::MoveUp
            | Action::MoveDown
            | Action::MovePageUp
            | Action::MovePageDown
            | Action::MoveHome
            | Action::MoveEnd
            | Action::Open
            | Action::ParentDirectory
            | Action::ToggleSelection
            | Action::Cancel
    )
}

/// Key map for one profile with conflict detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    profile: KeyProfile,
    bindings: Vec<Binding>,
}

impl Keymap {
    /// Builds the mandatory minimum bindings from `SPEC.md` §5.
    #[must_use]
    pub fn for_profile(profile: KeyProfile) -> Self {
        let bindings = vec![
            Binding {
                chord: KeyChord::plain(Key::Tab),
                action: Action::SwitchPanel,
            },
            Binding {
                chord: KeyChord::plain(Key::Up),
                action: Action::MoveUp,
            },
            Binding {
                chord: KeyChord::plain(Key::Down),
                action: Action::MoveDown,
            },
            Binding {
                chord: KeyChord::plain(Key::PageUp),
                action: Action::MovePageUp,
            },
            Binding {
                chord: KeyChord::plain(Key::PageDown),
                action: Action::MovePageDown,
            },
            Binding {
                chord: KeyChord::plain(Key::Home),
                action: Action::MoveHome,
            },
            Binding {
                chord: KeyChord::plain(Key::End),
                action: Action::MoveEnd,
            },
            Binding {
                chord: KeyChord::plain(Key::Enter),
                action: Action::Open,
            },
            Binding {
                chord: KeyChord::plain(Key::Backspace),
                action: Action::ParentDirectory,
            },
            Binding {
                chord: KeyChord::plain(Key::Space),
                action: Action::ToggleSelection,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('h')),
                action: Action::ToggleHidden,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('s')),
                action: Action::CycleSort,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('f')),
                action: Action::QuickFilter,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Left),
                action: Action::HistoryBack,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Right),
                action: Action::HistoryForward,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('b')),
                action: Action::ShowFavorites,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('i')),
                action: Action::FileInfo,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('s')),
                action: Action::Search,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('q')),
                action: Action::QuickPreview,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('m')),
                action: Action::SelectByMask,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('r')),
                action: Action::SelectByRegex,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('v')),
                action: Action::InvertSelection,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('c')),
                action: Action::ConfigDialog,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('u'),
                ),
                action: Action::ReloadConfiguration,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('p')),
                action: Action::CommandPalette,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('/')),
                action: Action::KeyboardHelp,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('l'),
                ),
                action: Action::CommandLine,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('h'),
                ),
                action: Action::Shell,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('b'),
                ),
                action: Action::Bash,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('z'),
                ),
                action: Action::Zsh,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('t')),
                action: Action::OpenTerminal,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('n')),
                action: Action::CreateFile,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('n')),
                action: Action::CreateDirectory,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('r')),
                action: Action::Rename,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: true,
                        alt: false,
                        shift: true,
                    },
                    Key::Char('r'),
                ),
                action: Action::BatchRename,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('z')),
                action: Action::Undo,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('d')),
                action: Action::Copy,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('p')),
                action: Action::Move,
            },
            Binding {
                chord: KeyChord::plain(Key::Delete),
                action: Action::Delete,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('l')),
                action: Action::Symlink,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('l')),
                action: Action::Hardlink,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('x')),
                action: Action::Chmod,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('o')),
                action: Action::Chown,
            },
            Binding {
                chord: KeyChord::new(Modifiers::CTRL, Key::Char('e')),
                action: Action::Edit,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Enter),
                action: Action::Run,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: true,
                        alt: false,
                        shift: true,
                    },
                    Key::Char('e'),
                ),
                action: Action::ExtractArchive,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: true,
                        alt: false,
                        shift: true,
                    },
                    Key::Char('a'),
                ),
                action: Action::CreateArchive,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('a'),
                ),
                action: Action::AddToArchive,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('t'),
                ),
                action: Action::TestArchive,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('k')),
                action: Action::ShowConnections,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('d'),
                ),
                action: Action::CopyToOtherPanel,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('x'),
                ),
                action: Action::CancelTransfer,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('s'),
                ),
                action: Action::PauseTransfer,
            },
            Binding {
                chord: KeyChord::new(
                    Modifiers {
                        ctrl: false,
                        alt: true,
                        shift: true,
                    },
                    Key::Char('r'),
                ),
                action: Action::ResumeTransfer,
            },
            Binding {
                chord: KeyChord::new(Modifiers::ALT, Key::Char('y')),
                action: Action::SynchronizeDirectories,
            },
            Binding {
                chord: KeyChord::plain(Key::Esc),
                action: Action::Cancel,
            },
        ];

        Self { profile, bindings }
    }

    /// Profile this keymap belongs to.
    pub fn profile(&self) -> KeyProfile {
        self.profile
    }

    /// All bindings in insertion order.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Parses and binds a chord.
    ///
    /// Binding the same chord to the same action again is a no-op, so default
    /// values copied into the configuration do not conflict with themselves.
    pub fn bind_str(&mut self, text: &str, action: Action) -> Result<(), KeymapError> {
        let chord = KeyChord::parse(text)?;
        self.bind(chord, action)
    }

    /// Binds a chord, rejecting conflicts and undeliverable combinations.
    ///
    /// A new chord for an action replaces the action's previous chord, so a
    /// configured binding really overrides the default; the old chord becomes
    /// free for another action.
    pub fn bind(&mut self, chord: KeyChord, action: Action) -> Result<(), KeymapError> {
        self.check_deliverable(chord)?;

        if let Some(existing) = self.bindings.iter().find(|binding| binding.chord == chord) {
            if existing.action == action {
                return Ok(());
            }

            return Err(KeymapError::Conflict {
                chord,
                existing: existing.action,
            });
        }

        self.bindings.retain(|binding| binding.action != action);
        self.bindings.push(Binding { chord, action });
        Ok(())
    }

    /// Binds a chord taken from the configuration file.
    ///
    /// An explicit configuration value may replace an optional built-in
    /// default, so changing `cycle_sort` is not blocked by the default chord
    /// of another optional action. Chords that belong to the mandatory
    /// navigation minimum from `SPEC.md` §5 stay reserved and produce a
    /// conflict. Two explicitly configured actions still may not share a
    /// chord.
    pub(crate) fn bind_configured(
        &mut self,
        chord: KeyChord,
        action: Action,
        configured: &mut Vec<(KeyChord, Action)>,
    ) -> Result<(), KeymapError> {
        self.check_deliverable(chord)?;

        if let Some((_, existing)) = configured
            .iter()
            .find(|(configured_chord, _)| *configured_chord == chord)
        {
            if *existing != action {
                return Err(KeymapError::Conflict {
                    chord,
                    existing: *existing,
                });
            }
        }

        if let Some(existing) = self.bindings.iter().find(|binding| binding.chord == chord) {
            if existing.action != action && is_mandatory(existing.action) {
                return Err(KeymapError::Conflict {
                    chord,
                    existing: existing.action,
                });
            }
        }

        self.bindings.retain(|binding| binding.chord != chord);
        self.bindings.retain(|binding| binding.action != action);
        self.bindings.push(Binding { chord, action });

        if !configured
            .iter()
            .any(|(configured_chord, configured_action)| {
                *configured_chord == chord && *configured_action == action
            })
        {
            configured.push((chord, action));
        }

        Ok(())
    }

    /// Returns the action bound to a chord, if any.
    pub fn action_for(&self, chord: &KeyChord) -> Option<Action> {
        self.bindings
            .iter()
            .find(|binding| binding.chord == *chord)
            .map(|binding| binding.action)
    }

    /// Returns the chord currently bound to an action, if any.
    pub fn chord_for(&self, action: Action) -> Option<KeyChord> {
        self.bindings
            .iter()
            .find(|binding| binding.action == action)
            .map(|binding| binding.chord)
    }

    fn check_deliverable(&self, chord: KeyChord) -> Result<(), KeymapError> {
        if let Key::F(number) = chord.key {
            if number <= 10 && !self.profile.allows_function_keys() {
                return Err(KeymapError::Undeliverable {
                    chord,
                    profile: self.profile.name(),
                    reason: "F1–F10 are reserved for the optional 'mc' profile; choose another chord or switch profile".to_owned(),
                });
            }
        }

        Ok(())
    }
}

/// Modifier keyword accepted in chord text.
#[derive(Debug, Clone, Copy)]
enum Modifier {
    Ctrl,
    Alt,
    Shift,
}

fn parse_modifier(part: &str) -> Option<Modifier> {
    match part.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(Modifier::Ctrl),
        "alt" | "meta" | "opt" => Some(Modifier::Alt),
        "shift" => Some(Modifier::Shift),
        _ => None,
    }
}

fn parse_key(input: &str, part: &str) -> Result<Key, KeymapError> {
    let mut characters = part.chars();

    if let (Some(character), None) = (characters.next(), characters.next()) {
        if character.is_control() {
            return Err(invalid(input, "control characters cannot be used as a key"));
        }
        if character == '+' {
            return Err(invalid(
                input,
                "the '+' key cannot be expressed; use a named key instead",
            ));
        }
        if character.is_ascii_alphabetic() {
            return Ok(Key::Char(character.to_ascii_lowercase()));
        }
        return Ok(Key::Char(character));
    }

    let name = part.to_ascii_lowercase();
    let key = match name.as_str() {
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Esc,
        "backspace" | "bs" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "insert" | "ins" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" | "page_up" => Key::PageUp,
        "pagedown" | "pgdn" | "page_down" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "space" => Key::Space,
        _ => {
            let number = name
                .strip_prefix('f')
                .and_then(|digits| digits.parse::<u8>().ok())
                .filter(|number| (1..=24).contains(number));

            match number {
                Some(number) => Key::F(number),
                None => {
                    return Err(invalid(
                        input,
                        format!(
                            "unknown key name '{part}'; use a character, F1–F24 or a name such as Tab, Enter, Esc, Up, Home, PageDown"
                        ),
                    ));
                }
            }
        }
    };

    Ok(key)
}

fn invalid(input: &str, reason: impl Into<String>) -> KeymapError {
    KeymapError::Parse {
        input: input.to_owned(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> KeyChord {
        text.parse().expect("chord must parse")
    }

    fn parse_error(text: &str) -> String {
        KeyChord::parse(text)
            .expect_err("chord must be rejected")
            .to_string()
    }

    #[test]
    fn parses_control_character_chord() {
        assert_eq!(
            chord("Ctrl+P"),
            KeyChord {
                modifiers: Modifiers::CTRL,
                key: Key::Char('p'),
            }
        );
    }

    #[test]
    fn parsing_is_case_insensitive() {
        assert_eq!(chord("ctrl+p"), chord("Ctrl+P"));
        assert_eq!(chord("SHIFT+TAB"), chord("Shift+Tab"));
        assert_eq!(chord("alt+enter"), chord("Alt+Enter"));
    }

    #[test]
    fn whitespace_around_separator_is_ignored() {
        assert_eq!(chord("Ctrl + P"), chord("Ctrl+P"));
        assert_eq!(chord("  F5  "), chord("F5"));
    }

    #[test]
    fn named_keys_are_parsed() {
        assert_eq!(chord("Tab").key, Key::Tab);
        assert_eq!(chord("Esc").key, Key::Esc);
        assert_eq!(chord("Escape").key, Key::Esc);
        assert_eq!(chord("PgUp").key, Key::PageUp);
        assert_eq!(chord("PageDown").key, Key::PageDown);
        assert_eq!(chord("Space").key, Key::Space);
        assert_eq!(chord("F12").key, Key::F(12));
    }

    #[test]
    fn terminal_aliases_become_named_keys() {
        assert_eq!(chord("Ctrl+M"), chord("Enter"));
        assert_eq!(chord("Ctrl+I"), chord("Tab"));
        assert_eq!(chord("Ctrl+H"), chord("Backspace"));
        assert_eq!(chord("Ctrl+["), chord("Esc"));
    }

    #[test]
    fn aliases_only_apply_to_plain_control() {
        assert_ne!(chord("Ctrl+Alt+I"), chord("Tab"));
        assert_ne!(chord("Ctrl+Shift+I"), chord("Tab"));
    }

    #[test]
    fn shift_is_part_of_the_chord_identity() {
        assert_ne!(chord("Ctrl+P"), chord("Ctrl+Shift+P"));
        assert_eq!(chord("Ctrl+Shift+P"), chord("Ctrl+Shift+p"));
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "Ctrl+P",
            "Ctrl+Shift+P",
            "Alt+Enter",
            "Shift+Tab",
            "F5",
            "PageUp",
            "Space",
            "Esc",
        ] {
            let parsed = chord(text);
            assert_eq!(parsed.to_string(), text, "display of {text}");
            assert_eq!(chord(&parsed.to_string()), parsed, "roundtrip of {text}");
        }
    }

    #[test]
    fn empty_chord_is_rejected() {
        let message = parse_error("   ");
        assert!(message.contains("chord is empty"), "message: {message}");
    }

    #[test]
    fn repeated_modifier_is_rejected() {
        let message = parse_error("Ctrl+Ctrl+P");
        assert!(message.contains("is repeated"), "message: {message}");
    }

    #[test]
    fn two_keys_are_rejected() {
        let message = parse_error("Ctrl+P+Q");
        assert!(message.contains("more than one key"), "message: {message}");
    }

    #[test]
    fn missing_key_is_rejected() {
        let message = parse_error("Ctrl+");
        assert!(
            message.contains("empty part") || message.contains("no key"),
            "message: {message}"
        );
    }

    #[test]
    fn unknown_key_name_is_rejected() {
        let message = parse_error("Ctrl+Frobnicate");
        assert!(message.contains("unknown key name"), "message: {message}");
        assert!(message.contains("F1–F24"), "message: {message}");
    }

    #[test]
    fn out_of_range_function_key_is_rejected() {
        assert!(parse_error("F0").contains("unknown key name"));
        assert!(parse_error("F25").contains("unknown key name"));
    }

    #[test]
    fn control_character_key_is_rejected() {
        let message = parse_error("Ctrl+\u{1}");
        assert!(message.contains("control characters"), "message: {message}");
    }

    #[test]
    fn plus_key_is_rejected_with_explanation() {
        let message = parse_error("+");
        assert!(message.contains("'+' key"), "message: {message}");
    }

    #[test]
    fn default_keymap_contains_the_mandatory_bindings() {
        let keymap = Keymap::for_profile(KeyProfile::Default);

        assert_eq!(keymap.action_for(&chord("Tab")), Some(Action::SwitchPanel));
        assert_eq!(keymap.action_for(&chord("Enter")), Some(Action::Open));
        assert_eq!(
            keymap.action_for(&chord("Ctrl+P")),
            Some(Action::CommandPalette)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+L")),
            Some(Action::CommandLine)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+H")),
            Some(Action::Shell)
        );
        assert_eq!(keymap.action_for(&chord("Alt+Shift+B")), Some(Action::Bash));
        assert_eq!(keymap.action_for(&chord("Alt+Shift+Z")), Some(Action::Zsh));
        assert_eq!(
            keymap.action_for(&chord("Alt+T")),
            Some(Action::OpenTerminal)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+H")),
            Some(Action::ToggleHidden)
        );
        assert_eq!(keymap.action_for(&chord("Alt+S")), Some(Action::CycleSort));
        assert_eq!(
            keymap.action_for(&chord("Ctrl+F")),
            Some(Action::QuickFilter)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Left")),
            Some(Action::HistoryBack)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Right")),
            Some(Action::HistoryForward)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+B")),
            Some(Action::ShowFavorites)
        );
        assert_eq!(keymap.action_for(&chord("Alt+I")), Some(Action::FileInfo));
        assert_eq!(
            keymap.action_for(&chord("Alt+C")),
            Some(Action::ConfigDialog)
        );
        assert_eq!(keymap.action_for(&chord("Ctrl+S")), Some(Action::Search));
        assert_eq!(
            keymap.action_for(&chord("Alt+Q")),
            Some(Action::QuickPreview)
        );
        assert_eq!(keymap.action_for(&chord("Ctrl+R")), Some(Action::Rename));
        assert_eq!(
            keymap.action_for(&chord("Ctrl+Shift+R")),
            Some(Action::BatchRename)
        );
        assert_eq!(keymap.action_for(&chord("Ctrl+Z")), Some(Action::Undo));
        assert_eq!(keymap.action_for(&chord("Alt+D")), Some(Action::Copy));
        assert_eq!(keymap.action_for(&chord("Alt+P")), Some(Action::Move));
        assert_eq!(keymap.action_for(&chord("Delete")), Some(Action::Delete));
        assert_eq!(keymap.action_for(&chord("Ctrl+L")), Some(Action::Symlink));
        assert_eq!(keymap.action_for(&chord("Alt+L")), Some(Action::Hardlink));
        assert_eq!(keymap.action_for(&chord("Esc")), Some(Action::Cancel));
        assert_eq!(keymap.action_for(&chord("Alt+X")), Some(Action::Chmod));
        assert_eq!(keymap.action_for(&chord("Alt+O")), Some(Action::Chown));
        assert_eq!(keymap.action_for(&chord("Ctrl+E")), Some(Action::Edit));
        assert_eq!(keymap.action_for(&chord("Alt+Enter")), Some(Action::Run));
        assert_eq!(
            keymap.action_for(&chord("Ctrl+Shift+E")),
            Some(Action::ExtractArchive)
        );
        assert_eq!(
            keymap.action_for(&chord("Ctrl+Shift+A")),
            Some(Action::CreateArchive)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+A")),
            Some(Action::AddToArchive)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+T")),
            Some(Action::TestArchive)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+S")),
            Some(Action::PauseTransfer)
        );
        assert_eq!(
            keymap.action_for(&chord("Alt+Shift+R")),
            Some(Action::ResumeTransfer)
        );
        assert_eq!(keymap.action_for(&chord("Up")), Some(Action::MoveUp));
        assert_eq!(keymap.profile(), KeyProfile::Default);
        assert_eq!(
            keymap.chord_for(Action::CommandPalette),
            Some(chord("Ctrl+P"))
        );
        assert_eq!(keymap.chord_for(Action::SwitchPanel), Some(chord("Tab")));
    }

    #[test]
    fn aliases_resolve_to_the_bound_action() {
        let keymap = Keymap::for_profile(KeyProfile::Default);

        assert_eq!(
            keymap.action_for(&chord("Ctrl+I")),
            Some(Action::SwitchPanel)
        );
        assert_eq!(keymap.action_for(&chord("Ctrl+M")), Some(Action::Open));
    }

    #[test]
    fn unbound_chord_has_no_action() {
        let keymap = Keymap::for_profile(KeyProfile::Default);

        assert_eq!(keymap.action_for(&chord("Ctrl+Alt+Q")), None);
    }

    #[test]
    fn binding_the_same_action_again_is_a_no_op() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);
        let before = keymap.bindings().len();

        keymap
            .bind(chord("Ctrl+P"), Action::CommandPalette)
            .expect("rebinding the same action must succeed");

        assert_eq!(keymap.bindings().len(), before);
    }

    #[test]
    fn rebinding_an_action_replaces_its_previous_chord() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);
        let before = keymap.bindings().len();

        keymap
            .bind(chord("Ctrl+K"), Action::CommandPalette)
            .expect("new palette chord must bind");

        assert_eq!(
            keymap.action_for(&chord("Ctrl+K")),
            Some(Action::CommandPalette)
        );
        assert_eq!(
            keymap.action_for(&chord("Ctrl+P")),
            None,
            "the default chord must be released when the action is rebound"
        );
        assert_eq!(keymap.bindings().len(), before);
    }

    #[test]
    fn conflicting_binding_names_the_existing_action() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);

        let error = keymap
            .bind(chord("Ctrl+P"), Action::CreateFile)
            .expect_err("Ctrl+P is already taken");

        let message = error.to_string();
        assert!(message.contains("already bound"), "message: {message}");
        assert!(message.contains("command palette"), "message: {message}");
    }

    #[test]
    fn alias_conflict_is_detected() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);

        let error = keymap
            .bind(chord("Ctrl+I"), Action::CreateFile)
            .expect_err("Ctrl+I is delivered as Tab");

        assert!(
            error.to_string().contains("switch panel"),
            "message: {error}"
        );
    }

    #[test]
    fn default_profile_rejects_function_keys() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);

        let error = keymap
            .bind(chord("F5"), Action::CreateFile)
            .expect_err("F5 must not be used in the default profile");

        let message = error.to_string();
        assert!(message.contains("'default'"), "message: {message}");
        assert!(message.contains("mc"), "message: {message}");
    }

    #[test]
    fn mc_profile_accepts_function_keys() {
        let mut keymap = Keymap::for_profile(KeyProfile::Mc);

        keymap
            .bind(chord("F5"), Action::CreateFile)
            .expect("the mc profile may use F5");

        assert_eq!(keymap.action_for(&chord("F5")), Some(Action::CreateFile));
        assert_eq!(keymap.profile(), KeyProfile::Mc);
    }

    #[test]
    fn function_keys_above_ten_are_allowed_in_default_profile() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);

        keymap
            .bind(chord("F11"), Action::CreateFile)
            .expect("F11 is outside the restricted F1–F10 range");
    }

    #[test]
    fn binding_through_text_rejects_invalid_chords() {
        let mut keymap = Keymap::for_profile(KeyProfile::Default);

        let error = keymap
            .bind_str("Nonsense", Action::CreateFile)
            .expect_err("unknown chord must be rejected");

        assert!(matches!(error, KeymapError::Parse { .. }));
    }

    #[test]
    fn action_display_is_human_readable() {
        assert_eq!(Action::CommandPalette.to_string(), "command palette");
        assert_eq!(Action::SwitchPanel.to_string(), "switch panel");
        assert_eq!(Action::Symlink.to_string(), "create symbolic link");
        assert_eq!(Action::Hardlink.to_string(), "create hard link");
    }
}
