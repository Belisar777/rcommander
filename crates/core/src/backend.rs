//! Backend interface shared by local, remote and archive filesystems.
//!
//! Stage 2 stabilises the read-only part of the interface (`list` and `stat`)
//! for the local backend. Mutation methods are added by the tasks that
//! implement them, so the trait never advertises behaviour that does not
//! exist yet. See `docs/architecture.md` and ADR-023.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::{CoreError, Result};

/// Type of a filesystem entry as reported by a backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// A directory.
    Directory,
    /// A symbolic link, regardless of what it points to.
    Symlink,
    /// A regular file.
    Regular,
    /// A socket, FIFO, device or any other special file.
    Other,
}

/// Metadata a backend can provide for one entry.
///
/// Fields that the operating system does not expose stay optional; they are
/// never replaced with invented values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    /// Entry type.
    pub kind: FileKind,
    /// Size in bytes; for a symbolic link this is the link length.
    pub size: u64,
    /// Last modification time when the platform provides it.
    pub modified: Option<SystemTime>,
    /// Permission bits without the file type (`0o0000..=0o7777`).
    pub permissions: u32,
    /// Owning user id.
    pub uid: u32,
    /// Owning group id.
    pub gid: u32,
    /// Raw link target for symbolic links, exactly as stored.
    pub link_target: Option<PathBuf>,
    /// True for a directory or a symbolic link that resolves to one.
    pub target_is_directory: bool,
}

impl FileMetadata {
    /// True for a regular file with at least one execute bit.
    ///
    /// Symbolic links are highlighted as links, so their target's execute bit
    /// does not change the classification.
    #[must_use]
    pub const fn is_executable(&self) -> bool {
        matches!(self.kind, FileKind::Regular) && self.permissions & 0o111 != 0
    }
}

/// One entry returned by [`FileBackend::list`] or [`FileBackend::stat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Exact file name as stored by the filesystem.
    ///
    /// The name is kept as `OsString` so non-UTF-8 names survive; only the
    /// display layer may convert it lossily.
    pub name: OsString,
    /// Exact path of the entry.
    pub path: PathBuf,
    /// Metadata when it could be read.
    ///
    /// A directory listing still includes an entry whose metadata could not be
    /// read, so the user can see and act on it. Callers must treat `None` as
    /// unknown, not as an empty or zero value.
    pub metadata: Option<FileMetadata>,
}

impl FileEntry {
    /// Creates an entry.
    #[must_use]
    pub fn new(name: OsString, path: PathBuf, metadata: Option<FileMetadata>) -> Self {
        Self {
            name,
            path,
            metadata,
        }
    }

    /// Name converted for display; invalid UTF-8 is replaced.
    #[must_use]
    pub fn display_name(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }

    /// Entry type when metadata is available.
    #[must_use]
    pub fn kind(&self) -> Option<FileKind> {
        self.metadata.as_ref().map(|metadata| metadata.kind)
    }

    /// True when entering this entry navigates into a directory.
    #[must_use]
    pub fn is_directory(&self) -> bool {
        self.metadata
            .as_ref()
            .is_some_and(|metadata| metadata.target_is_directory)
    }
}

/// Checks that `name` can be used as a single directory entry name.
///
/// The check works on raw bytes, so a valid non-UTF-8 name passes unchanged.
/// It rejects the empty name, the reserved `.` and `..`, names containing `/`
/// and names containing a NUL byte. Nothing is written; backends call this
/// before joining the name to a directory so a crafted name can never escape
/// the parent directory.
pub fn validate_entry_name(name: &OsStr) -> Result<()> {
    let bytes = name.as_bytes();

    if bytes.is_empty() {
        return Err(CoreError::Refused {
            reason: "the name is empty".to_owned(),
        });
    }
    if bytes == b"." || bytes == b".." {
        return Err(CoreError::Refused {
            reason: "'.' and '..' are reserved names".to_owned(),
        });
    }
    if bytes.contains(&b'/') {
        return Err(CoreError::Refused {
            reason: "the name contains '/'".to_owned(),
        });
    }
    if bytes.contains(&0) {
        return Err(CoreError::Refused {
            reason: "the name contains a NUL byte".to_owned(),
        });
    }

    Ok(())
}

/// Optional backend features.
///
/// A capability is only set when the backend actually implements it; the UI
/// must explain a missing capability instead of silently falling back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// Rename within one directory is atomic.
    pub atomic_rename: bool,
    /// Permission bits can be changed.
    pub chmod: bool,
    /// Ownership can be changed.
    pub chown: bool,
    /// Symbolic links can be created.
    pub symlink: bool,
    /// Hard links can be created.
    pub hardlink: bool,
    /// An interrupted transfer can be resumed.
    pub resume: bool,
    /// Contents can be streamed without loading them into memory.
    pub streaming: bool,
}

/// Read-only operations every backend provides.
///
/// Write operations are added by the stage 2 tasks that implement them; until
/// then the interface deliberately does not expose them.
pub trait FileBackend: std::fmt::Debug + Send + Sync {
    /// Features implemented by this backend.
    fn capabilities(&self) -> Capabilities;

    /// Lists `directory` without `.` and `..`.
    ///
    /// Hidden entries are included; filtering is a view concern. The order is
    /// unspecified, so callers sort for display.
    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>>;

    /// Reads metadata for a single path without following the final symlink.
    fn stat(&self, path: &Path) -> Result<FileEntry>;

    /// Creates an empty directory `name` inside `parent` and returns its path.
    ///
    /// `name` must be a single component (see [`validate_entry_name`]) and the
    /// target must not exist. Nothing is overwritten.
    fn create_dir(&self, parent: &Path, name: &OsStr) -> Result<PathBuf>;

    /// Creates a new empty file `name` inside `parent` and returns its path.
    ///
    /// `name` must be a single component (see [`validate_entry_name`]) and the
    /// target must not exist. The file is opened with create-new semantics, so
    /// an existing file is never truncated or replaced.
    fn create_file(&self, parent: &Path, name: &OsStr) -> Result<PathBuf>;

    /// Reads the complete content of the regular file at `path`.
    ///
    /// The backend streams the file internally; the returned buffer contains
    /// the exact bytes. A missing path or a non-regular entry returns a typed
    /// error instead of an empty buffer.
    fn read_file(&self, path: &Path) -> Result<Vec<u8>>;

    /// Writes `content` to `parent`/`name` and returns the final path.
    ///
    /// `name` must be a single component (see [`validate_entry_name`]). The
    /// backend writes to a temporary sibling and only then installs the
    /// target, so a failure leaves an existing target untouched and cleans up
    /// temporary data. With `replace == false` an existing target is never
    /// overwritten; with `replace == true` the caller has explicitly confirmed
    /// replacing the exact target.
    fn write_file(
        &self,
        parent: &Path,
        name: &OsStr,
        content: &[u8],
        replace: bool,
    ) -> Result<PathBuf>;

    /// Renames `source` within its own directory and returns the new path.
    ///
    /// `new_name` must be a single component and `source` must have a parent.
    /// With `replace == false` the operation uses no-replace semantics and
    /// fails when the target exists, so a concurrent file can never be
    /// overwritten silently. With `replace == true` the caller has explicitly
    /// confirmed overwriting the exact target.
    fn rename(&self, source: &Path, new_name: &OsStr, replace: bool) -> Result<PathBuf>;

    /// Copies `source` to `parent`/`name` and returns the new path.
    ///
    /// Writes the content to a temporary file in the same directory first,
    /// then atomically renames it into place. If the operation fails the
    /// original target is left untouched and the temporary file is cleaned up.
    /// Returns `Err` when the target already exists and `replace` is false
    /// (the dialog handles user confirmation separately).
    fn copy(&self, source: &Path, parent: &Path, name: &OsStr, replace: bool) -> Result<PathBuf>;

    /// Moves `source` to `parent`/`name` and returns the new path.
    ///
    /// Within one filesystem the entry is renamed atomically. Across
    /// filesystems the entry is first copied and the completed copy verified,
    /// and only then is the source removed; a failed copy leaves the source
    /// untouched. `replace == false` never overwrites an existing target.
    /// Moving a directory into itself or one of its descendants is refused
    /// before any write, including aliases through symbolic links.
    fn move_entry(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
        replace: bool,
    ) -> Result<PathBuf>;

    /// Permanently removes `path`.
    ///
    /// A symbolic link is removed itself, never its target. A directory is
    /// removed recursively, including all contents, only when
    /// `recursive == true`; otherwise the backend refuses before touching
    /// anything. There is no trash and no undo. Invalid or root paths are
    /// refused before any filesystem change.
    fn remove_entry(&self, path: &Path, recursive: bool) -> Result<()>;

    /// Creates a symbolic link `name` inside `parent` whose stored target is
    /// `target` and returns the link path.
    ///
    /// `target` is stored exactly as given, so it may be relative or absolute
    /// and is resolved from `parent` only for validation. An existing entry
    /// named `name` (including a broken link) is never overwritten. When
    /// `target` does not resolve to an existing path, the backend returns
    /// [`CoreError::DanglingSymlink`] unless the caller explicitly allowed a
    /// broken link with `allow_dangling == true`.
    fn create_symlink(
        &self,
        target: &Path,
        parent: &Path,
        name: &OsStr,
        allow_dangling: bool,
    ) -> Result<PathBuf>;

    /// Creates a hard link `name` inside `parent` to the existing file
    /// `source` and returns the link path.
    ///
    /// Directories are refused before any write. An existing entry named
    /// `name` is never overwritten. Links cannot cross filesystems; the
    /// backend reports that refusal clearly instead of falling back to a copy.
    fn create_hardlink(&self, source: &Path, parent: &Path, name: &OsStr) -> Result<PathBuf>;

    /// Changes the permission mode (features 043) of `path` to `mode`.
    ///
    /// `mode` carries permission and special bits only, so values outside
    /// `0..=0o7777` are refused before any filesystem call. The operation
    /// follows a final symbolic link and changes its target.
    fn chmod(&self, path: &Path, mode: u32) -> Result<()>;

    /// Changes the numeric owning user and group of `path` (feature 044).
    ///
    /// The operation follows a final symbolic link and changes its target.
    /// Permission errors name the exact path; a backend that cannot perform
    /// the change reports `Unsupported` instead of pretending success.
    fn chown(&self, path: &Path, uid: u32, gid: u32) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(kind: FileKind, permissions: u32) -> FileMetadata {
        FileMetadata {
            kind,
            size: 0,
            modified: None,
            permissions,
            uid: 1000,
            gid: 1000,
            link_target: None,
            target_is_directory: false,
        }
    }

    #[test]
    fn executable_requires_a_regular_file_and_an_execute_bit() {
        assert!(metadata(FileKind::Regular, 0o755).is_executable());
        assert!(metadata(FileKind::Regular, 0o100).is_executable());
        assert!(!metadata(FileKind::Regular, 0o644).is_executable());
        assert!(!metadata(FileKind::Directory, 0o755).is_executable());
        assert!(!metadata(FileKind::Symlink, 0o777).is_executable());
    }

    #[test]
    fn display_name_is_lossy_but_path_is_exact() {
        use std::os::unix::ffi::OsStringExt;

        let name = OsString::from_vec(b"bad\xffname".to_vec());
        let entry = FileEntry::new(name, PathBuf::from("/tmp/bad"), None);

        assert!(entry.display_name().starts_with("bad"));
        assert_eq!(entry.path, PathBuf::from("/tmp/bad"));
        assert_eq!(entry.kind(), None);
        assert!(!entry.is_directory());
    }

    #[test]
    fn default_capabilities_are_all_false() {
        let capabilities = Capabilities::default();

        assert!(!capabilities.atomic_rename);
        assert!(!capabilities.chmod);
        assert!(!capabilities.chown);
        assert!(!capabilities.symlink);
        assert!(!capabilities.hardlink);
        assert!(!capabilities.resume);
        assert!(!capabilities.streaming);
    }

    #[test]
    fn valid_entry_names_pass_unchanged() {
        for name in ["file.txt", ".hidden", "žlutý soubor", "a b", "x-y_z"] {
            validate_entry_name(OsStr::new(name)).expect("name must be valid");
        }
    }

    #[test]
    fn non_utf8_entry_name_is_valid() {
        use std::os::unix::ffi::OsStringExt;

        let name = OsString::from_vec(b"data-\xff.bin".to_vec());

        validate_entry_name(&name).expect("non-UTF-8 name must be valid");
    }

    #[test]
    fn empty_and_reserved_names_are_refused() {
        for name in ["", ".", ".."] {
            let error = validate_entry_name(OsStr::new(name)).expect_err("name must be refused");
            assert!(
                matches!(error, CoreError::Refused { .. }),
                "unexpected error: {error:?}"
            );
        }
    }

    #[test]
    fn separators_and_nul_are_refused() {
        for name in ["a/b", "..", "/", "a\0b"] {
            assert!(
                validate_entry_name(OsStr::new(name)).is_err(),
                "name {name:?} must be refused"
            );
        }
    }
}
