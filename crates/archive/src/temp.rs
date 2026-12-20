//! Unique temporary file and directory helpers used by archive writes.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn temp_candidate(parent: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".rcommander-tmp-{}-{counter}", std::process::id()))
}

pub(crate) fn create_temp_file(parent: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..1024 {
        let candidate = temp_candidate(parent);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "cannot allocate a temporary file name",
    ))
}

pub(crate) fn create_temp_symlink(parent: &Path, target: &Path) -> io::Result<PathBuf> {
    for _ in 0..1024 {
        let candidate = temp_candidate(parent);
        match std::os::unix::fs::symlink(target, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "cannot allocate a temporary symlink name",
    ))
}

pub(crate) fn create_temp_dir(parent: &Path) -> io::Result<PathBuf> {
    for _ in 0..1024 {
        let candidate = temp_candidate(parent);
        match DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "cannot allocate a temporary directory name",
    ))
}

pub(crate) fn remove_temp_path(path: &Path, is_dir: bool) {
    if is_dir {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}
