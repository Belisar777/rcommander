//! Backend interface shared by local, remote and archive filesystems.
//!
//! Stage 2 stabilises the read-only part of the interface (`list` and `stat`)
//! for the local backend. Mutation methods are added by the tasks that
//! implement them, so the trait never advertises behaviour that does not
//! exist yet. See `docs/architecture.md` and ADR-023.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Result;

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
}
