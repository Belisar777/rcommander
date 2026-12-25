//! Read-only decorator over any [`FileBackend`].
//!
//! Read operations delegate to the wrapped backend unchanged, while every
//! mutating operation is refused with [`CoreError::ReadOnly`] before the
//! wrapped backend is called. The decorator makes the read-only guarantee an
//! explicit property of the backend layer instead of relying only on UI
//! checks, so local and remote backends share the same enforcement.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::backend::{Capabilities, FileBackend, FileEntry};
use crate::{CoreError, Result};

/// Backend wrapper that refuses every write and delegates reads.
#[derive(Debug, Clone)]
pub struct ReadOnlyBackend {
    inner: Arc<dyn FileBackend>,
}

impl ReadOnlyBackend {
    /// Wraps `inner` so all mutations are refused.
    #[must_use]
    pub fn new(inner: Arc<dyn FileBackend>) -> Self {
        Self { inner }
    }

    /// Shared handle to the wrapped backend.
    #[must_use]
    pub fn inner(&self) -> Arc<dyn FileBackend> {
        Arc::clone(&self.inner)
    }
}

fn refuse<T>(operation: &str) -> Result<T> {
    Err(CoreError::read_only(operation))
}

impl FileBackend for ReadOnlyBackend {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn list(&self, directory: &Path) -> Result<Vec<FileEntry>> {
        self.inner.list(directory)
    }

    fn stat(&self, path: &Path) -> Result<FileEntry> {
        self.inner.stat(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>> {
        self.inner.read_file(path)
    }

    fn create_dir(&self, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
        refuse("creating directories")
    }

    fn create_file(&self, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
        refuse("creating files")
    }

    fn write_file(
        &self,
        _parent: &Path,
        _name: &OsStr,
        _content: &[u8],
        _replace: bool,
    ) -> Result<PathBuf> {
        refuse("writing files")
    }

    fn rename(&self, _source: &Path, _new_name: &OsStr, _replace: bool) -> Result<PathBuf> {
        refuse("renaming entries")
    }

    fn copy(
        &self,
        _source: &Path,
        _parent: &Path,
        _name: &OsStr,
        _replace: bool,
    ) -> Result<PathBuf> {
        refuse("copying entries")
    }

    fn move_entry(
        &self,
        _source: &Path,
        _parent: &Path,
        _name: &OsStr,
        _replace: bool,
    ) -> Result<PathBuf> {
        refuse("moving entries")
    }

    fn remove_entry(&self, _path: &Path, _recursive: bool) -> Result<()> {
        refuse("removing entries")
    }

    fn create_symlink(
        &self,
        _target: &Path,
        _parent: &Path,
        _name: &OsStr,
        _allow_dangling: bool,
    ) -> Result<PathBuf> {
        refuse("creating symbolic links")
    }

    fn create_hardlink(
        &self,
        _source: &Path,
        _parent: &Path,
        _name: &OsStr,
    ) -> Result<PathBuf> {
        refuse("creating hard links")
    }

    fn chmod(&self, _path: &Path, _mode: u32) -> Result<()> {
        refuse("changing permissions")
    }

    fn chown(&self, _path: &Path, _uid: u32, _gid: u32) -> Result<()> {
        refuse("changing ownership")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::backend::FileKind;

    #[derive(Debug, Default)]
    struct RecordingBackend {
        calls: Mutex<Vec<String>>,
    }

    impl RecordingBackend {
        fn record(&self, call: &str) -> Result<()> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(call.to_owned());
            Ok(())
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl FileBackend for RecordingBackend {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                streaming: true,
                ..Capabilities::default()
            }
        }

        fn list(&self, _directory: &Path) -> Result<Vec<FileEntry>> {
            self.record("list")?;
            Ok(vec![FileEntry::new(
                std::ffi::OsString::from("file.txt"),
                PathBuf::from("/remote/file.txt"),
                Some(crate::backend::FileMetadata {
                    kind: FileKind::Regular,
                    size: 7,
                    modified: None,
                    permissions: 0o644,
                    uid: 0,
                    gid: 0,
                    link_target: None,
                    target_is_directory: false,
                }),
            )])
        }

        fn stat(&self, path: &Path) -> Result<FileEntry> {
            self.record("stat")?;
            Ok(FileEntry::new(
                std::ffi::OsString::from("file.txt"),
                path.to_path_buf(),
                None,
            ))
        }

        fn read_file(&self, _path: &Path) -> Result<Vec<u8>> {
            self.record("read_file")?;
            Ok(b"content".to_vec())
        }

        fn create_dir(&self, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
            self.record("create_dir")?;
            Ok(PathBuf::from("/out"))
        }

        fn create_file(&self, _parent: &Path, _name: &OsStr) -> Result<PathBuf> {
            self.record("create_file")?;
            Ok(PathBuf::from("/out"))
        }

        fn write_file(
            &self,
            _parent: &Path,
            _name: &OsStr,
            _content: &[u8],
            _replace: bool,
        ) -> Result<PathBuf> {
            self.record("write_file")?;
            Ok(PathBuf::from("/out"))
        }

        fn rename(&self, _source: &Path, _new_name: &OsStr, _replace: bool) -> Result<PathBuf> {
            self.record("rename")?;
            Ok(PathBuf::from("/out"))
        }

        fn copy(
            &self,
            _source: &Path,
            _parent: &Path,
            _name: &OsStr,
            _replace: bool,
        ) -> Result<PathBuf> {
            self.record("copy")?;
            Ok(PathBuf::from("/out"))
        }

        fn move_entry(
            &self,
            _source: &Path,
            _parent: &Path,
            _name: &OsStr,
            _replace: bool,
        ) -> Result<PathBuf> {
            self.record("move_entry")?;
            Ok(PathBuf::from("/out"))
        }

        fn remove_entry(&self, _path: &Path, _recursive: bool) -> Result<()> {
            self.record("remove_entry")
        }

        fn create_symlink(
            &self,
            _target: &Path,
            _parent: &Path,
            _name: &OsStr,
            _allow_dangling: bool,
        ) -> Result<PathBuf> {
            self.record("create_symlink")?;
            Ok(PathBuf::from("/out"))
        }

        fn create_hardlink(
            &self,
            _source: &Path,
            _parent: &Path,
            _name: &OsStr,
        ) -> Result<PathBuf> {
            self.record("create_hardlink")?;
            Ok(PathBuf::from("/out"))
        }

        fn chmod(&self, _path: &Path, _mode: u32) -> Result<()> {
            self.record("chmod")
        }

        fn chown(&self, _path: &Path, _uid: u32, _gid: u32) -> Result<()> {
            self.record("chown")
        }
    }

    #[test]
    fn reads_delegate_and_every_write_is_refused() {
        let inner = Arc::new(RecordingBackend::default());
        let backend = ReadOnlyBackend::new(Arc::clone(&inner) as Arc<dyn FileBackend>);
        let root = Path::new("/remote");

        assert!(backend.capabilities().streaming);
        assert_eq!(backend.list(root).expect("list").len(), 1);
        assert!(backend.stat(root).is_ok());
        assert_eq!(backend.read_file(root).expect("read"), b"content");
        assert_eq!(inner.calls(), vec!["list", "stat", "read_file"]);

        let cases: Vec<Result<()>> = vec![
            backend.create_dir(root, OsStr::new("dir")).map(|_| ()),
            backend.create_file(root, OsStr::new("file")).map(|_| ()),
            backend
                .write_file(root, OsStr::new("file"), b"data", true)
                .map(|_| ()),
            backend.rename(root, OsStr::new("new"), false).map(|_| ()),
            backend
                .copy(root, root, OsStr::new("copy"), false)
                .map(|_| ()),
            backend
                .move_entry(root, root, OsStr::new("moved"), false)
                .map(|_| ()),
            backend.remove_entry(root, true),
            backend
                .create_symlink(root, root, OsStr::new("link"), false)
                .map(|_| ()),
            backend
                .create_hardlink(root, root, OsStr::new("hardlink"))
                .map(|_| ()),
            backend.chmod(root, 0o600),
            backend.chown(root, 1000, 1000),
        ];

        for result in cases {
            let error = result.expect_err("write must be refused");
            assert!(
                matches!(error, CoreError::ReadOnly { .. }),
                "unexpected error: {error:?}"
            );
        }
        assert_eq!(
            inner.calls().len(),
            3,
            "no write may reach the wrapped backend: {:?}",
            inner.calls()
        );
    }

    #[test]
    fn inner_handle_returns_the_wrapped_backend() {
        let inner = Arc::new(RecordingBackend::default());
        let backend = ReadOnlyBackend::new(Arc::clone(&inner) as Arc<dyn FileBackend>);

        let inner: Arc<dyn FileBackend> = inner;
        assert!(Arc::ptr_eq(&inner, &backend.inner()));
    }
}
