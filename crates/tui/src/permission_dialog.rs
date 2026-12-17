//! Dialogs for changing permission bits and ownership (features 043 and 044).
#![allow(unused_mut)]
//!'#[allow(unused_mut)]' -- mut is used in test functions via type_text.
//!
//! `#![allow(unused_mut)]` -- mut is used in test functions via type_text.

//!
//! The dialog only validates typed input and carries the exact target path;
//! the event loop performs the backend call. Invalid octal modes and
//! non-numeric owner ids are rejected before any filesystem operation, and a
//! backend failure keeps the dialog open with the exact path.

use std::path::{Path, PathBuf};

/// Kind of metadata change collected by a [`PermissionDialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionKind {
    /// Change permission bits using an octal mode (feature 043).
    Mode,
    /// Change the numeric owning user and group (feature 044).
    Owner,
}

impl PermissionKind {
    /// Dialog title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Mode => "Change permissions",
            Self::Owner => "Change owner",
        }
    }

    /// What the operation changes, used in notices and errors.
    #[must_use]
    pub const fn noun(self) -> &'static str {
        match self {
            Self::Mode => "permissions",
            Self::Owner => "owner",
        }
    }
}

/// Field currently receiving typed characters in an owner dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerField {
    /// Numeric user id.
    Uid,
    /// Numeric group id.
    Gid,
}

/// Input model for one permission or ownership change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDialog {
    kind: PermissionKind,
    target: PathBuf,
    target_name: String,
    current_permissions: Option<u32>,
    current_uid: Option<u32>,
    current_gid: Option<u32>,
    mode_input: String,
    uid_input: String,
    gid_input: String,
    field: OwnerField,
    error: Option<String>,
}

impl PermissionDialog {
    /// Creates a dialog for changing the permission mode of `target`.
    #[must_use]
    pub fn chmod(target: PathBuf, target_name: String, current_permissions: Option<u32>) -> Self {
        Self {
            kind: PermissionKind::Mode,
            target,
            target_name,
            current_permissions,
            current_uid: None,
            current_gid: None,
            mode_input: String::new(),
            uid_input: String::new(),
            gid_input: String::new(),
            field: OwnerField::Uid,
            error: None,
        }
    }

    /// Creates a dialog for changing the numeric owner of `target`.
    #[must_use]
    pub fn chown(
        target: PathBuf,
        target_name: String,
        current_uid: Option<u32>,
        current_gid: Option<u32>,
    ) -> Self {
        Self {
            kind: PermissionKind::Owner,
            target,
            target_name,
            current_permissions: None,
            current_uid,
            current_gid,
            mode_input: String::new(),
            uid_input: String::new(),
            gid_input: String::new(),
            field: OwnerField::Uid,
            error: None,
        }
    }

    /// What kind of change this dialog requests.
    #[must_use]
    pub const fn kind(&self) -> PermissionKind {
        self.kind
    }

    /// Exact path being changed.
    #[must_use]
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Current display name of the selected entry.
    #[must_use]
    pub fn target_name(&self) -> &str {
        &self.target_name
    }

    /// Permission bits reported by the panel listing, when known.
    #[must_use]
    pub const fn current_permissions(&self) -> Option<u32> {
        self.current_permissions
    }

    /// Owning user id reported by the panel listing, when known.
    #[must_use]
    pub const fn current_uid(&self) -> Option<u32> {
        self.current_uid
    }

    /// Owning group id reported by the panel listing, when known.
    #[must_use]
    pub const fn current_gid(&self) -> Option<u32> {
        self.current_gid
    }

    /// Typed octal mode.
    #[must_use]
    pub fn mode_input(&self) -> &str {
        &self.mode_input
    }

    /// Typed numeric user id.
    #[must_use]
    pub fn uid_input(&self) -> &str {
        &self.uid_input
    }

    /// Typed numeric group id.
    #[must_use]
    pub fn gid_input(&self) -> &str {
        &self.gid_input
    }

    /// Active field for an owner dialog.
    #[must_use]
    pub const fn field(&self) -> OwnerField {
        self.field
    }

    /// Error from the last attempt, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Appends a printable character to the active field and clears the error.
    pub fn push(&mut self, character: char) {
        if character.is_control() {
            return;
        }
        match self.kind {
            PermissionKind::Mode => self.mode_input.push(character),
            PermissionKind::Owner => match self.field {
                OwnerField::Uid => self.uid_input.push(character),
                OwnerField::Gid => self.gid_input.push(character),
            },
        }
        self.error = None;
    }

    /// Removes the last character from the active field and clears the error.
    pub fn backspace(&mut self) {
        match self.kind {
            PermissionKind::Mode => {
                self.mode_input.pop();
            }
            PermissionKind::Owner => match self.field {
                OwnerField::Uid => {
                    self.uid_input.pop();
                }
                OwnerField::Gid => {
                    self.gid_input.pop();
                }
            },
        }
        self.error = None;
    }

    /// Switches between UID and GID in an owner dialog.
    pub fn next_field(&mut self) {
        if self.kind == PermissionKind::Owner {
            self.field = match self.field {
                OwnerField::Uid => OwnerField::Gid,
                OwnerField::Gid => OwnerField::Uid,
            };
            self.error = None;
        }
    }

    /// Stores an error inside the dialog.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Parses the typed octal mode `0..=0o7777`.
    pub fn parse_mode(&self) -> Result<u32, String> {
        let text = self.mode_input.trim();
        if text.is_empty() {
            return Err("Invalid mode: enter an octal mode between 0 and 7777.".to_owned());
        }
        let digits = text
            .strip_prefix("0o")
            .or_else(|| text.strip_prefix("0O"))
            .unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
            return Err(format!("Invalid mode '{text}': use octal digits 0-7 only."));
        }
        let mode = u32::from_str_radix(digits, 8)
            .map_err(|_| format!("Invalid mode '{text}': number is too large."))?;
        if mode > 0o7777 {
            return Err(format!(
                "Invalid mode '{text}': must be between 0 and 7777."
            ));
        }
        Ok(mode)
    }

    /// Parses the typed numeric UID and GID.
    pub fn parse_owner(&self) -> Result<(u32, u32), String> {
        let uid = parse_id("UID", &self.uid_input)?;
        let gid = parse_id("GID", &self.gid_input)?;
        Ok((uid, gid))
    }

    /// Text preview of a valid typed mode, used by the renderer.
    #[must_use]
    pub fn mode_preview(&self) -> Option<String> {
        self.parse_mode().ok().map(mode_label)
    }

    /// Text preview of valid typed owner ids, used by the renderer.
    #[must_use]
    pub fn owner_preview(&self) -> Option<String> {
        self.parse_owner()
            .ok()
            .map(|(uid, gid)| format!("{uid}:{gid}"))
    }
}

fn parse_id(label: &str, text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("Invalid {label}: enter a numeric id."));
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "Invalid {label} '{text}': use decimal digits 0-9 only."
        ));
    }
    text.parse::<u32>()
        .map_err(|_| format!("Invalid {label} '{text}': number is too large."))
}

/// Formats a numeric mode as four octal digits and symbolic permissions.
#[must_use]
pub fn mode_label(mode: u32) -> String {
    let mode = mode & 0o7777;
    format!("{mode:04o} ({})", symbolic_permissions(mode))
}

/// Formats permission bits (`0o0000..=0o7777`) as nine symbolic characters.
///
/// Setuid, setgid and sticky bits are shown as `s`/`S` and `t`/`T` in the
/// corresponding execute position, matching `ls -l`.
#[must_use]
pub fn symbolic_permissions(mode: u32) -> String {
    let mode = mode & 0o7777;
    let mut permissions = String::with_capacity(9);
    let groups = [(6, 0o4000, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')];
    for (shift, special_bit, special_character) in groups {
        let bits = (mode >> shift) & 0o7;
        permissions.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        permissions.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        let executable = bits & 0o1 != 0;
        let special = mode & special_bit != 0;
        permissions.push(match (executable, special) {
            (true, true) => special_character,
            (false, true) => special_character.to_ascii_uppercase(),
            (true, false) => 'x',
            (false, false) => '-',
        });
    }
    permissions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_text(dialog: &mut PermissionDialog, text: &str) {
        for character in text.chars() {
            dialog.push(character);
        }
    }

    #[test]
    fn octal_modes_are_parsed_and_bounded() {
        let mut dialog = PermissionDialog::chmod(
            PathBuf::from("/dir/file.txt"),
            "file.txt".to_owned(),
            Some(0o644),
        );
        assert_eq!(dialog.kind(), PermissionKind::Mode);
        assert_eq!(dialog.current_permissions(), Some(0o644));

        for (input, expected) in [
            ("644", 0o644),
            ("0644", 0o644),
            ("0o755", 0o755),
            (" 4755 ", 0o4755),
            ("7777", 0o7777),
            ("0", 0),
        ] {
            let mut dialog = PermissionDialog::chmod(PathBuf::new(), String::new(), None);
            type_text(&mut dialog, input);
            assert_eq!(dialog.parse_mode(), Ok(expected), "input {input:?}");
        }
    }

    #[test]
    fn invalid_modes_are_rejected_before_any_backend_call() {
        let mut dialog = PermissionDialog::chmod(PathBuf::new(), String::new(), None);
        assert!(
            dialog
                .parse_mode()
                .expect_err("empty mode")
                .contains("Invalid mode")
        );

        for input in ["888", "9", "abc", "0o", "644x", "-644"] {
            let mut dialog = PermissionDialog::chmod(PathBuf::new(), String::new(), None);
            type_text(&mut dialog, input);
            let error = dialog.parse_mode().expect_err("invalid octal mode");
            assert!(
                error.contains("octal digits 0-7"),
                "input {input:?}: error {error}"
            );
        }

        for input in ["10000", "77777", "777777777777777777777"] {
            let mut dialog = PermissionDialog::chmod(PathBuf::new(), String::new(), None);
            type_text(&mut dialog, input);
            let error = dialog.parse_mode().expect_err("out-of-range mode");
            assert!(
                error.contains("Invalid mode"),
                "input {input:?}: error {error}"
            );
        }
    }

    #[test]
    fn mode_label_shows_octal_and_symbolic_permissions() {
        assert_eq!(mode_label(0o644), "0644 (rw-r--r--)");
        assert_eq!(mode_label(0o755), "0755 (rwxr-xr-x)");
        assert_eq!(mode_label(0o4755), "4755 (rwsr-xr-x)");
        assert_eq!(mode_label(0o4644), "4644 (rwSr--r--)");
        assert_eq!(mode_label(0o2640), "2640 (rw-r-S---)");
        assert_eq!(mode_label(0o1777), "1777 (rwxrwxrwt)");
        assert_eq!(mode_label(0o1776), "1776 (rwxrwxrwT)");
        assert_eq!(mode_label(0), "0000 (---------)");
    }

    #[test]
    fn owner_dialog_switches_fields_and_parses_numeric_ids() {
        let mut dialog = PermissionDialog::chown(
            PathBuf::from("/dir/file.txt"),
            "file.txt".to_owned(),
            Some(1000),
            Some(1000),
        );
        assert_eq!(dialog.kind(), PermissionKind::Owner);
        assert_eq!(dialog.current_uid(), Some(1000));
        assert_eq!(dialog.current_gid(), Some(1000));
        assert_eq!(dialog.field(), OwnerField::Uid);

        type_text(&mut dialog, "0");
        dialog.next_field();
        assert_eq!(dialog.field(), OwnerField::Gid);
        type_text(&mut dialog, "1000");
        assert_eq!(dialog.parse_owner(), Ok((0, 1000)));
        assert_eq!(dialog.owner_preview(), Some("0:1000".to_owned()));
    }

    #[test]
    fn owner_dialog_rejects_missing_and_non_numeric_ids() {
        let mut dialog = PermissionDialog::chown(PathBuf::new(), String::new(), None, None);
        assert!(
            dialog
                .parse_owner()
                .expect_err("empty ids")
                .contains("Invalid UID")
        );

        type_text(&mut dialog, "12x");
        assert!(
            dialog
                .parse_owner()
                .expect_err("non-numeric uid")
                .contains("decimal digits")
        );

        dialog.backspace();
        dialog.backspace();
        dialog.backspace();
        type_text(&mut dialog, "4294967296");
        assert!(
            dialog
                .parse_owner()
                .expect_err("uid overflow")
                .contains("too large")
        );

        let mut dialog = PermissionDialog::chown(PathBuf::new(), String::new(), None, None);
        type_text(&mut dialog, "1000");
        dialog.next_field();
        assert!(
            dialog
                .parse_owner()
                .expect_err("missing gid")
                .contains("Invalid GID")
        );
    }

    #[test]
    fn editing_clears_errors_and_ignores_control_characters() {
        let mut dialog =
            PermissionDialog::chmod(PathBuf::from("/dir/file.txt"), "file.txt".to_owned(), None);
        type_text(&mut dialog, "064");
        dialog.set_error("failed");
        dialog.push('\n');
        dialog.push('\u{7}');
        assert_eq!(dialog.mode_input(), "064");
        assert_eq!(dialog.error(), Some("failed"));

        dialog.backspace();
        assert_eq!(dialog.mode_input(), "06");
        assert_eq!(dialog.error(), None);
        assert_eq!(dialog.mode_preview(), Some("0006 (------rw-)".to_owned()));

        dialog.next_field();
        assert_eq!(dialog.field(), OwnerField::Uid);
    }
}
