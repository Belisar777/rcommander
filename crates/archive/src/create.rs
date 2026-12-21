//! Creation of new archives.
//!
//! TAR, TAR.GZ and ZIP archives are created natively. 7z archives are created
//! through the verified external `7z` program invoked with program + arguments
//! and no shell. RAR creation is intentionally not supported (feature 096 is
//! read/extract only).
//!
//! Every archive is written to a temporary path in the destination directory
//! and installed atomically after success; an existing archive is only
//! replaced when [`CreationOptions::overwrite`] is set.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use flate2::write::GzEncoder;

use crate::error::{
    ArchiveError, Result, looks_like_password_failure, password_failure, redact_password,
};
use crate::extract::{ExtractionOptions, extract_archive};
use crate::temp::{create_temp_dir, create_temp_file, remove_temp_path};
use crate::walk::{
    ArchiveFormat, ArchiveLimits, archive_entries_with_password, detect_format, spawn_with_retry,
    validate_symlink_target,
};

const S_IFREG: u32 = 0o100000;
const S_IFDIR: u32 = 0o040000;
const S_IFLNK: u32 = 0o120000;

/// Format of archive to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateFormat {
    /// Uncompressed TAR archive.
    Tar,
    /// Gzip-compressed TAR archive.
    TarGz,
    /// ZIP archive.
    Zip,
    /// 7z archive (external `7z` required).
    SevenZ,
}

impl fmt::Display for CreateFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CreateFormat::Tar => write!(f, "TAR"),
            CreateFormat::TarGz => write!(f, "TAR.GZ"),
            CreateFormat::Zip => write!(f, "ZIP"),
            CreateFormat::SevenZ => write!(f, "7z"),
        }
    }
}

/// Options for archive creation.
#[derive(Clone)]
pub struct CreationOptions {
    /// Compression level (0 = no compression, 9 = maximum).
    pub compression_level: u32,
    /// When true, symbolic links are stored as links instead of being skipped.
    pub preserve_symlinks: bool,
    /// When true, an existing target archive may be replaced atomically.
    pub overwrite: bool,
    /// When true, all archive writes are refused (read-only mode 198).
    pub read_only: bool,
    /// Optional password for formats that support encryption (ZIP, 7z).
    pub password: Option<String>,
}

impl Default for CreationOptions {
    fn default() -> Self {
        Self {
            compression_level: 6,
            preserve_symlinks: false,
            overwrite: false,
            read_only: false,
            password: None,
        }
    }
}

impl fmt::Debug for CreationOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreationOptions")
            .field("compression_level", &self.compression_level)
            .field("preserve_symlinks", &self.preserve_symlinks)
            .field("overwrite", &self.overwrite)
            .field("read_only", &self.read_only)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Report of one archive creation run.
#[derive(Debug, Default)]
pub struct CreationReport {
    /// Entries that were added to the archive.
    pub added: usize,
    /// Symlinks that were skipped because `preserve_symlinks` is false.
    pub skipped: usize,
    /// Errors encountered during creation (fatal errors are returned as `Err`).
    pub errors: Vec<ArchiveError>,
    /// True when the operation was truncated.
    pub truncated: bool,
}

impl CreationReport {
    /// True when no entry was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added == 0
    }
}

/// Options for adding entries to an existing archive by safe repacking.
#[derive(Clone)]
pub struct AddOptions {
    /// Compression level (0 = no compression, 9 = maximum).
    pub compression_level: u32,
    /// When true, symbolic links from the added sources are stored as links.
    pub preserve_symlinks: bool,
    /// When true, an added entry may replace an existing entry with the same path.
    pub replace_existing: bool,
    /// When true, all archive writes are refused (read-only mode 198).
    pub read_only: bool,
    /// Limits applied while validating and extracting the existing archive.
    pub limits: ArchiveLimits,
    /// Optional password for reading and recreating encrypted archives.
    pub password: Option<String>,
}

impl Default for AddOptions {
    fn default() -> Self {
        Self {
            compression_level: 6,
            preserve_symlinks: false,
            replace_existing: false,
            read_only: false,
            limits: ArchiveLimits::default(),
            password: None,
        }
    }
}

impl fmt::Debug for AddOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AddOptions")
            .field("compression_level", &self.compression_level)
            .field("preserve_symlinks", &self.preserve_symlinks)
            .field("replace_existing", &self.replace_existing)
            .field("read_only", &self.read_only)
            .field("limits", &self.limits)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Report of one safe archive repack (add) operation.
#[derive(Debug, Default)]
pub struct AddReport {
    /// New entries included from the added sources.
    pub added: usize,
    /// New symbolic links skipped because `preserve_symlinks` is false.
    pub skipped: usize,
    /// Existing entries replaced because `replace_existing` is true.
    pub replaced: usize,
}

#[derive(Debug)]
enum SourceKind {
    File,
    Directory,
    Symlink(PathBuf),
}

#[derive(Debug)]
struct SourceEntry {
    relative: PathBuf,
    absolute: PathBuf,
    kind: SourceKind,
    mode: u32,
}

struct TempCleanup {
    path: PathBuf,
    is_dir: bool,
}

impl Drop for TempCleanup {
    fn drop(&mut self) {
        remove_temp_path(&self.path, self.is_dir);
    }
}

/// Create a new archive from the contents of `source_dir`.
///
/// The archive is written to a temporary path in the target directory and
/// installed only after it was fully created. Any error leaves the existing
/// target archive untouched and removes temporary data.
pub fn create_archive(
    format: CreateFormat,
    source_dir: &Path,
    archive_path: &Path,
    options: &CreationOptions,
) -> Result<CreationReport> {
    if options.read_only {
        return Err(ArchiveError::ReadOnly);
    }
    if options.compression_level > 9 {
        return Err(ArchiveError::CreationError {
            message: format!(
                "compression level {} is outside 0..=9",
                options.compression_level
            ),
        });
    }
    if options.password.as_deref() == Some("") {
        return Err(ArchiveError::CreationError {
            message: "password must not be empty".to_owned(),
        });
    }
    if options.password.is_some() && matches!(format, CreateFormat::Tar | CreateFormat::TarGz) {
        return Err(ArchiveError::CreationError {
            message: format!("{format} archives do not support password protection"),
        });
    }

    let source_metadata =
        fs::metadata(source_dir).map_err(|error| ArchiveError::io(source_dir, error))?;
    if !source_metadata.is_dir() {
        return Err(ArchiveError::CreationError {
            message: format!("source is not a directory: {}", source_dir.display()),
        });
    }

    match fs::symlink_metadata(archive_path) {
        Ok(metadata) => {
            if !options.overwrite {
                return Err(ArchiveError::AlreadyExists {
                    path: archive_path.to_path_buf(),
                });
            }
            if metadata.is_dir() {
                return Err(ArchiveError::CreationError {
                    message: format!("target archive is a directory: {}", archive_path.display()),
                });
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(ArchiveError::io(archive_path, error)),
    }

    let parent = destination_parent(archive_path);
    match fs::metadata(parent) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            return Err(ArchiveError::CreationError {
                message: format!("destination is not a directory: {}", parent.display()),
            });
        }
        Err(error) => return Err(ArchiveError::io(parent, error)),
    }

    let (entries, skipped_symlinks) = prepare_source_entries(source_dir, options)?;
    let skipped = skipped_symlinks.len();

    match format {
        CreateFormat::Tar => {
            let (temp_path, file) =
                create_temp_file(parent).map_err(|error| ArchiveError::io(archive_path, error))?;
            let _cleanup = TempCleanup {
                path: temp_path.clone(),
                is_dir: false,
            };
            let file = write_tar(file, &entries)?;
            file.sync_all()
                .map_err(|error| ArchiveError::io(archive_path, error))?;
            install_archive(&temp_path, archive_path, options.overwrite)?;
        }
        CreateFormat::TarGz => {
            let (temp_path, file) =
                create_temp_file(parent).map_err(|error| ArchiveError::io(archive_path, error))?;
            let _cleanup = TempCleanup {
                path: temp_path.clone(),
                is_dir: false,
            };
            let file = write_tar_gz(file, &entries, options.compression_level)?;
            file.sync_all()
                .map_err(|error| ArchiveError::io(archive_path, error))?;
            install_archive(&temp_path, archive_path, options.overwrite)?;
        }
        CreateFormat::Zip => {
            let (temp_path, file) =
                create_temp_file(parent).map_err(|error| ArchiveError::io(archive_path, error))?;
            let _cleanup = TempCleanup {
                path: temp_path.clone(),
                is_dir: false,
            };
            let file = write_zip(file, &entries, options)?;
            file.sync_all()
                .map_err(|error| ArchiveError::io(archive_path, error))?;
            install_archive(&temp_path, archive_path, options.overwrite)?;
        }
        CreateFormat::SevenZ => {
            create_7z_with_program(
                OsStr::new("7z"),
                source_dir,
                &entries,
                &skipped_symlinks,
                archive_path,
                parent,
                options,
            )?;
        }
    }

    Ok(CreationReport {
        added: entries.len(),
        skipped,
        errors: Vec::new(),
        truncated: false,
    })
}

/// Create a new TAR archive from a directory.
pub fn create_tar_archive(
    source_dir: &Path,
    archive_path: &Path,
    options: &CreationOptions,
) -> Result<CreationReport> {
    create_archive(CreateFormat::Tar, source_dir, archive_path, options)
}

/// Create a new TAR.GZ archive from a directory.
pub fn create_tar_gz_archive(
    source_dir: &Path,
    archive_path: &Path,
    options: &CreationOptions,
) -> Result<CreationReport> {
    create_archive(CreateFormat::TarGz, source_dir, archive_path, options)
}

/// Create a new ZIP archive from a directory.
pub fn create_zip_archive(
    source_dir: &Path,
    archive_path: &Path,
    options: &CreationOptions,
) -> Result<CreationReport> {
    create_archive(CreateFormat::Zip, source_dir, archive_path, options)
}

/// Create a new 7z archive from a directory using the external `7z` program.
pub fn create_seven_z_archive(
    source_dir: &Path,
    archive_path: &Path,
    options: &CreationOptions,
) -> Result<CreationReport> {
    create_archive(CreateFormat::SevenZ, source_dir, archive_path, options)
}

/// Add files, directories or symlinks to an existing writable archive.
///
/// The existing archive is never modified in place. It is extracted into a
/// temporary directory, the new sources are merged there, a new archive is
/// created, verified and only then atomically installed in place of the
/// original. On any error the original archive stays untouched and temporary
/// data is removed. Supported writable formats are TAR, TAR.GZ, ZIP and 7z;
/// TAR.XZ and RAR are read-only for this operation.
pub fn add_to_archive(
    archive_path: &Path,
    sources: &[PathBuf],
    options: &AddOptions,
) -> Result<AddReport> {
    if options.read_only {
        return Err(ArchiveError::ReadOnly);
    }
    if options.compression_level > 9 {
        return Err(ArchiveError::CreationError {
            message: format!(
                "compression level {} is outside 0..=9",
                options.compression_level
            ),
        });
    }
    if options.password.as_deref() == Some("") {
        return Err(ArchiveError::CreationError {
            message: "password must not be empty".to_owned(),
        });
    }
    if sources.is_empty() {
        return Ok(AddReport::default());
    }

    let archive_metadata =
        fs::metadata(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    if !archive_metadata.is_file() {
        return Err(ArchiveError::CreationError {
            message: format!("archive is not a regular file: {}", archive_path.display()),
        });
    }
    let archive_format = detect_format(archive_path)?;
    let create_format = match archive_format {
        ArchiveFormat::Tar => CreateFormat::Tar,
        ArchiveFormat::TarGz => CreateFormat::TarGz,
        ArchiveFormat::Zip => CreateFormat::Zip,
        ArchiveFormat::SevenZ => CreateFormat::SevenZ,
        ArchiveFormat::TarXz | ArchiveFormat::Rar => {
            return Err(ArchiveError::UnsupportedFormat {
                format: format!(
                    "cannot add entries to {archive_format} archive {} (read-only format)",
                    archive_path.display()
                ),
            });
        }
    };
    if options.password.is_some()
        && matches!(create_format, CreateFormat::Tar | CreateFormat::TarGz)
    {
        return Err(ArchiveError::CreationError {
            message: format!("{create_format} archives do not support password protection"),
        });
    }

    let mut new_entries = Vec::new();
    let mut skipped = 0usize;
    for source in sources {
        let (mut entries, skipped_here) = collect_add_source(source, options.preserve_symlinks)?;
        skipped += skipped_here;
        new_entries.append(&mut entries);
    }
    new_entries.sort_by(|left, right| {
        left.relative
            .as_os_str()
            .as_bytes()
            .cmp(right.relative.as_os_str().as_bytes())
    });
    for pair in new_entries.windows(2) {
        if pair[0].relative == pair[1].relative {
            return Err(ArchiveError::EntryCollision {
                archive: archive_path.to_path_buf(),
                entry: pair[1].relative.clone(),
            });
        }
    }

    let parent = destination_parent(archive_path);
    match fs::metadata(parent) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            return Err(ArchiveError::CreationError {
                message: format!("destination is not a directory: {}", parent.display()),
            });
        }
        Err(error) => return Err(ArchiveError::io(parent, error)),
    }

    let temp_dir =
        create_temp_dir(parent).map_err(|error| ArchiveError::io(archive_path, error))?;
    let _cleanup = TempCleanup {
        path: temp_dir.clone(),
        is_dir: true,
    };
    let staging = temp_dir.join("staging");
    let extract_options = ExtractionOptions {
        max_total_bytes: options.limits.max_total_bytes,
        max_items: options.limits.max_items,
        max_archive_size: options.limits.max_archive_size,
        preserve_symlinks: true,
        include_hidden: true,
        overwrite: false,
        read_only: false,
        password: options.password.clone(),
    };
    let extraction = extract_archive(archive_path, &staging, &extract_options)?;
    if let Some(error) = extraction.errors.into_iter().next() {
        return Err(error);
    }

    let mut created_dirs = Vec::new();
    let mut replaced = 0usize;
    for entry in &new_entries {
        match install_new_entry(
            &staging,
            archive_path,
            entry,
            options.replace_existing,
            &mut created_dirs,
        )? {
            InstallOutcome::Added | InstallOutcome::Merged => {}
            InstallOutcome::Replaced => replaced += 1,
        }
    }
    for (directory, mode) in created_dirs.into_iter().rev() {
        fs::set_permissions(&directory, fs::Permissions::from_mode(mode))
            .map_err(|error| ArchiveError::io(&directory, error))?;
    }

    let new_archive = temp_dir.join("repacked.archive");
    let creation_options = CreationOptions {
        compression_level: options.compression_level,
        preserve_symlinks: true,
        overwrite: false,
        read_only: false,
        password: options.password.clone(),
    };
    create_archive(create_format, &staging, &new_archive, &creation_options)?;

    let verified_format = detect_format(&new_archive)?;
    if verified_format != archive_format {
        return Err(ArchiveError::CreationError {
            message: format!(
                "repacked archive has format {verified_format}, expected {archive_format}"
            ),
        });
    }
    let verify_limits = ArchiveLimits {
        max_items: options.limits.max_items,
        max_total_bytes: options.limits.max_total_bytes,
        max_archive_size: options.limits.max_archive_size,
    };
    archive_entries_with_password(
        &new_archive,
        verified_format,
        &verify_limits,
        options.password.as_deref(),
    )?;

    fs::set_permissions(&new_archive, archive_metadata.permissions())
        .map_err(|error| ArchiveError::io(&new_archive, error))?;
    File::open(&new_archive)
        .and_then(|file| file.sync_all())
        .map_err(|error| ArchiveError::io(&new_archive, error))?;
    fs::rename(&new_archive, archive_path)
        .map_err(|error| ArchiveError::io(archive_path, error))?;

    Ok(AddReport {
        added: new_entries.len(),
        skipped,
        replaced,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstallOutcome {
    Added,
    Replaced,
    Merged,
}

fn collect_add_source(source: &Path, preserve_symlinks: bool) -> Result<(Vec<SourceEntry>, usize)> {
    let name = source
        .file_name()
        .ok_or_else(|| ArchiveError::CreationError {
            message: format!("source has no file name: {}", source.display()),
        })?;
    let mut raw = Vec::new();
    collect_add_path(source, PathBuf::from(name), &mut raw)?;
    let mut entries = Vec::with_capacity(raw.len());
    let mut skipped = 0usize;
    for entry in raw {
        if let SourceKind::Symlink(target) = &entry.kind {
            if !preserve_symlinks {
                skipped += 1;
                continue;
            }
            validate_symlink_target(&entry.relative, target.as_os_str().as_bytes())?;
        }
        entries.push(entry);
    }
    Ok((entries, skipped))
}

fn collect_add_path(
    absolute: &Path,
    relative: PathBuf,
    entries: &mut Vec<SourceEntry>,
) -> Result<()> {
    let metadata =
        fs::symlink_metadata(absolute).map_err(|error| ArchiveError::io(absolute, error))?;
    let mode = metadata.permissions().mode() & 0o7777;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        let target = fs::read_link(absolute).map_err(|error| ArchiveError::io(absolute, error))?;
        entries.push(SourceEntry {
            relative,
            absolute: absolute.to_path_buf(),
            kind: SourceKind::Symlink(target),
            mode,
        });
    } else if file_type.is_dir() {
        entries.push(SourceEntry {
            relative: relative.clone(),
            absolute: absolute.to_path_buf(),
            kind: SourceKind::Directory,
            mode,
        });
        let read_dir = fs::read_dir(absolute).map_err(|error| ArchiveError::io(absolute, error))?;
        let mut children = Vec::new();
        for child in read_dir {
            children.push(child.map_err(|error| ArchiveError::io(absolute, error))?);
        }
        children.sort_by(|left, right| {
            left.file_name()
                .as_os_str()
                .as_bytes()
                .cmp(right.file_name().as_os_str().as_bytes())
        });
        for child in children {
            let child_name = child.file_name();
            collect_add_path(
                &absolute.join(&child_name),
                relative.join(&child_name),
                entries,
            )?;
        }
    } else if file_type.is_file() {
        entries.push(SourceEntry {
            relative,
            absolute: absolute.to_path_buf(),
            kind: SourceKind::File,
            mode,
        });
    } else {
        return Err(ArchiveError::UnsupportedEntry {
            path: relative,
            kind: "special file".to_owned(),
        });
    }
    Ok(())
}

fn ensure_staging_parent(staging: &Path, relative: &Path) -> Result<()> {
    let Some(parent) = relative.parent() else {
        return Ok(());
    };
    let mut current = staging.to_path_buf();
    for component in parent.components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                match fs::symlink_metadata(&current) {
                    Ok(metadata) if metadata.file_type().is_dir() => {}
                    Ok(_) => {
                        return Err(ArchiveError::CreationError {
                            message: format!(
                                "cannot add {}: parent {} is not a directory",
                                relative.display(),
                                current.display()
                            ),
                        });
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        fs::create_dir(&current)
                            .map_err(|error| ArchiveError::io(&current, error))?;
                    }
                    Err(error) => return Err(ArchiveError::io(&current, error)),
                }
            }
            _ => {
                return Err(ArchiveError::CreationError {
                    message: format!("invalid parent path for {}", relative.display()),
                });
            }
        }
    }
    Ok(())
}

fn install_new_entry(
    staging: &Path,
    archive_path: &Path,
    entry: &SourceEntry,
    replace_existing: bool,
    created_dirs: &mut Vec<(PathBuf, u32)>,
) -> Result<InstallOutcome> {
    ensure_staging_parent(staging, &entry.relative)?;
    let destination = staging.join(&entry.relative);
    let existing = match fs::symlink_metadata(&destination) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(ArchiveError::io(&destination, error)),
    };
    let is_directory = matches!(&entry.kind, SourceKind::Directory);
    let outcome = match existing {
        None => InstallOutcome::Added,
        Some(metadata) if is_directory && metadata.file_type().is_dir() => {
            return Ok(InstallOutcome::Merged);
        }
        Some(metadata) => {
            if !replace_existing {
                return Err(ArchiveError::EntryCollision {
                    archive: archive_path.to_path_buf(),
                    entry: entry.relative.clone(),
                });
            }
            if metadata.file_type().is_dir() {
                fs::remove_dir_all(&destination)
                    .map_err(|error| ArchiveError::io(&destination, error))?;
            } else {
                fs::remove_file(&destination)
                    .map_err(|error| ArchiveError::io(&destination, error))?;
            }
            InstallOutcome::Replaced
        }
    };

    match &entry.kind {
        SourceKind::Directory => {
            fs::create_dir(&destination).map_err(|error| ArchiveError::io(&destination, error))?;
            created_dirs.push((destination, entry.mode));
        }
        SourceKind::File => {
            let mut input = File::open(&entry.absolute)
                .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&destination)
                .map_err(|error| ArchiveError::io(&destination, error))?;
            io::copy(&mut input, &mut output)
                .map_err(|error| ArchiveError::io(&destination, error))?;
            output
                .sync_all()
                .map_err(|error| ArchiveError::io(&destination, error))?;
            drop(output);
            fs::set_permissions(&destination, fs::Permissions::from_mode(entry.mode))
                .map_err(|error| ArchiveError::io(&destination, error))?;
        }
        SourceKind::Symlink(target) => {
            std::os::unix::fs::symlink(target, &destination)
                .map_err(|error| ArchiveError::io(&destination, error))?;
        }
    }
    Ok(outcome)
}

fn destination_parent(archive_path: &Path) -> &Path {
    match archive_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn prepare_source_entries(
    source_dir: &Path,
    options: &CreationOptions,
) -> Result<(Vec<SourceEntry>, Vec<PathBuf>)> {
    let mut raw_entries = Vec::new();
    collect_source_entries(source_dir, source_dir, Path::new(""), &mut raw_entries)?;
    raw_entries.sort_by(|left, right| {
        left.relative
            .as_os_str()
            .as_bytes()
            .cmp(right.relative.as_os_str().as_bytes())
    });

    let mut entries = Vec::with_capacity(raw_entries.len());
    let mut skipped = Vec::new();
    for entry in raw_entries {
        if let SourceKind::Symlink(target) = &entry.kind {
            if !options.preserve_symlinks {
                skipped.push(entry.relative);
                continue;
            }
            validate_symlink_target(&entry.relative, target.as_os_str().as_bytes())?;
        }
        entries.push(entry);
    }
    Ok((entries, skipped))
}

fn collect_source_entries(
    root: &Path,
    directory: &Path,
    prefix: &Path,
    entries: &mut Vec<SourceEntry>,
) -> Result<()> {
    let read_dir = fs::read_dir(directory).map_err(|error| ArchiveError::io(directory, error))?;
    let mut children = Vec::new();
    for child in read_dir {
        children.push(child.map_err(|error| ArchiveError::io(directory, error))?);
    }
    children.sort_by(|left, right| {
        left.file_name()
            .as_os_str()
            .as_bytes()
            .cmp(right.file_name().as_os_str().as_bytes())
    });

    for child in children {
        let name = child.file_name();
        let relative = prefix.join(&name);
        let absolute = root.join(&relative);
        let metadata =
            fs::symlink_metadata(&absolute).map_err(|error| ArchiveError::io(&absolute, error))?;
        let mode = metadata.permissions().mode() & 0o7777;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            let target =
                fs::read_link(&absolute).map_err(|error| ArchiveError::io(&absolute, error))?;
            entries.push(SourceEntry {
                relative,
                absolute,
                kind: SourceKind::Symlink(target),
                mode,
            });
        } else if file_type.is_dir() {
            entries.push(SourceEntry {
                relative: relative.clone(),
                absolute: absolute.clone(),
                kind: SourceKind::Directory,
                mode,
            });
            collect_source_entries(root, &absolute, &relative, entries)?;
        } else if file_type.is_file() {
            entries.push(SourceEntry {
                relative,
                absolute,
                kind: SourceKind::File,
                mode,
            });
        } else {
            return Err(ArchiveError::UnsupportedEntry {
                path: relative,
                kind: "special file".to_owned(),
            });
        }
    }
    Ok(())
}

fn write_tar<W: Write>(writer: W, entries: &[SourceEntry]) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    builder.follow_symlinks(false);
    for entry in entries {
        match &entry.kind {
            SourceKind::Directory => {
                builder
                    .append_dir(&entry.relative, &entry.absolute)
                    .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
            }
            SourceKind::File => {
                let mut file = File::open(&entry.absolute)
                    .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
                builder
                    .append_file(&entry.relative, &mut file)
                    .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
            }
            SourceKind::Symlink(target) => {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_mode(entry.mode);
                header.set_mtime(0);
                builder
                    .append_link(&mut header, &entry.relative, target)
                    .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
            }
        }
    }
    builder
        .into_inner()
        .map_err(|error| ArchiveError::CreationError {
            message: format!("cannot finish TAR archive: {error}"),
        })
}

fn write_tar_gz(file: File, entries: &[SourceEntry], level: u32) -> Result<File> {
    let encoder = GzEncoder::new(file, flate2::Compression::new(level));
    let encoder = write_tar(encoder, entries)?;
    encoder
        .finish()
        .map_err(|error| ArchiveError::CreationError {
            message: format!("cannot finish TAR.GZ archive: {error}"),
        })
}

fn zip_file_options<'a>(
    mode: u32,
    compression_level: u32,
    password: Option<&'a str>,
) -> zip::write::FileOptions<'a, 'static, ()> {
    let mut options =
        zip::write::FileOptions::default().external_attributes((S_IFREG | (mode & 0o777)) << 16);
    if compression_level == 0 {
        options = options.compression_method(zip::CompressionMethod::Stored);
    } else {
        options = options
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(i64::from(compression_level)));
    }
    if let Some(password) = password {
        options = options.with_aes_encryption(zip::AesMode::Aes256, password);
    }
    options
}

fn zip_directory_options(mode: u32) -> zip::write::FileOptions<'static, 'static, ()> {
    zip::write::FileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .external_attributes(((S_IFDIR | (mode & 0o777)) << 16) | 0x10)
}

fn zip_symlink_options() -> zip::write::FileOptions<'static, 'static, ()> {
    zip::write::FileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .external_attributes((S_IFLNK | 0o777) << 16)
}

fn zip_error(error: zip::result::ZipError) -> ArchiveError {
    ArchiveError::CreationError {
        message: format!("cannot create ZIP archive: {error}"),
    }
}

fn write_zip(file: File, entries: &[SourceEntry], options: &CreationOptions) -> Result<File> {
    let mut writer = zip::ZipWriter::new(file);
    for entry in entries {
        let raw_name = entry.relative.as_os_str().as_bytes().to_vec();
        match &entry.kind {
            SourceKind::Directory => {
                let mut directory_name = raw_name;
                if !directory_name.ends_with(b"/") {
                    directory_name.push(b'/');
                }
                let file_options = zip_directory_options(entry.mode).name(&directory_name);
                writer
                    .start_file_with_options(file_options)
                    .map_err(zip_error)?;
            }
            SourceKind::Symlink(target) => {
                let file_options = zip_symlink_options().name(&raw_name);
                writer
                    .start_file_with_options(file_options)
                    .map_err(zip_error)?;
                writer
                    .write_all(target.as_os_str().as_bytes())
                    .map_err(|error| ArchiveError::CreationError {
                        message: format!(
                            "cannot add symlink {} to ZIP archive: {error}",
                            entry.relative.display()
                        ),
                    })?;
            }
            SourceKind::File => {
                let file_options = zip_file_options(
                    entry.mode,
                    options.compression_level,
                    options.password.as_deref(),
                )
                .name(&raw_name);
                writer
                    .start_file_with_options(file_options)
                    .map_err(zip_error)?;
                let mut input = File::open(&entry.absolute)
                    .map_err(|error| ArchiveError::io(&entry.absolute, error))?;
                io::copy(&mut input, &mut writer).map_err(|error| ArchiveError::CreationError {
                    message: format!(
                        "cannot add {} to ZIP archive: {error}",
                        entry.relative.display()
                    ),
                })?;
            }
        }
    }
    writer.finish().map_err(zip_error)
}

fn create_7z_with_program(
    program: &OsStr,
    source_dir: &Path,
    entries: &[SourceEntry],
    skipped_symlinks: &[PathBuf],
    archive_path: &Path,
    parent: &Path,
    options: &CreationOptions,
) -> Result<()> {
    let temp_dir =
        create_temp_dir(parent).map_err(|error| ArchiveError::io(archive_path, error))?;
    let _cleanup = TempCleanup {
        path: temp_dir.clone(),
        is_dir: true,
    };
    let temp_archive = temp_dir.join("archive.7z");

    let mut args: Vec<OsString> = vec![
        OsString::from("a"),
        OsString::from("-t7z"),
        OsString::from(format!("-mx={}", options.compression_level)),
        OsString::from("-y"),
        // Store symbolic links as links instead of following them, and match
        // excluded paths literally (no wildcards).
        OsString::from("-snl"),
        OsString::from("-spd"),
    ];
    for skipped in skipped_symlinks {
        let mut exclusion = OsString::from("-x!");
        exclusion.push(skipped.as_os_str());
        args.push(exclusion);
    }
    if let Some(password) = &options.password {
        args.push(OsString::from(format!("-p{password}")));
        args.push(OsString::from("-mhe=on"));
    }
    args.push(OsString::from("--"));
    args.push(temp_archive.as_os_str().to_os_string());
    for entry in entries {
        args.push(entry.relative.as_os_str().to_os_string());
    }

    let program_name = program.to_string_lossy().into_owned();
    let mut command = Command::new(program);
    command
        .args(&args)
        .current_dir(source_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = spawn_with_retry(&mut command)
        .and_then(|child| child.wait_with_output())
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                ArchiveError::ExternalProgramNotFound {
                    program: program_name.clone(),
                }
            } else {
                ArchiveError::CreationFailed {
                    program: program_name.clone(),
                    message: format!("cannot start {program_name}: {error}"),
                }
            }
        })?;
    if !output.status.success() {
        let detail =
            format_external_failure(&output.stderr, &output.status, options.password.as_deref());
        if looks_like_password_failure(&detail) {
            return Err(password_failure(archive_path, options.password.is_some()));
        }
        return Err(ArchiveError::CreationFailed {
            program: program_name,
            message: detail,
        });
    }
    if !temp_archive.is_file() {
        return Err(ArchiveError::CreationFailed {
            program: program_name,
            message: "7z finished without creating the archive".to_owned(),
        });
    }
    install_archive(&temp_archive, archive_path, options.overwrite)
}

fn install_archive(temp_path: &Path, archive_path: &Path, overwrite: bool) -> Result<()> {
    if overwrite {
        fs::rename(temp_path, archive_path).map_err(|error| ArchiveError::io(archive_path, error))
    } else {
        match fs::hard_link(temp_path, archive_path) {
            Ok(()) => {
                fs::remove_file(temp_path).map_err(|error| ArchiveError::io(archive_path, error))
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(ArchiveError::AlreadyExists {
                    path: archive_path.to_path_buf(),
                })
            }
            Err(error) => Err(ArchiveError::io(archive_path, error)),
        }
    }
}

fn format_external_failure(stderr: &[u8], status: &ExitStatus, password: Option<&str>) -> String {
    let text = String::from_utf8_lossy(stderr);
    let mut detail = text.trim().lines().take(4).collect::<Vec<_>>().join(" | ");
    if detail.chars().count() > 300 {
        detail = detail.chars().take(300).collect();
    }
    let detail = redact_password(&detail, password);
    let status = status.code().map_or_else(
        || "terminated by signal".to_owned(),
        |code| format!("exit code {code}"),
    );
    if detail.is_empty() {
        status
    } else {
        format!("{status}: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    fn write_script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
        path
    }

    fn sample_source() -> TempDir {
        let temp = TempDir::new().expect("tempdir");
        fs::create_dir_all(temp.path().join("src/sub")).expect("source dirs");
        fs::write(temp.path().join("src/top.txt"), b"hello\n").expect("write top");
        fs::write(temp.path().join("src/sub/b.txt"), b"world!\n").expect("write nested");
        temp
    }

    #[test]
    fn missing_seven_z_program_is_a_typed_error_and_leaves_no_temp_data() {
        let temp = sample_source();
        let source = temp.path().join("src");
        let target = temp.path().join("out.7z");
        let missing = temp.path().join("missing-7z");
        let options = CreationOptions::default();
        let (entries, _) = prepare_source_entries(&source, &options).expect("entries");
        let error = create_7z_with_program(
            missing.as_os_str(),
            &source,
            &entries,
            &[],
            &target,
            temp.path(),
            &options,
        )
        .expect_err("missing 7z");
        assert!(
            matches!(
                error,
                ArchiveError::ExternalProgramNotFound { ref program }
                    if program == &missing.to_string_lossy().into_owned()
            ),
            "unexpected error: {error}"
        );
        assert!(!target.exists());
        let leftovers: Vec<_> = fs::read_dir(temp.path())
            .expect("read temp")
            .map(|entry| entry.expect("entry").file_name())
            .filter(|name| name.to_string_lossy().starts_with(".rcommander-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
    }

    #[test]
    fn failing_seven_z_program_preserves_existing_archive_and_cleans_temp() {
        let temp = sample_source();
        let source = temp.path().join("src");
        let target = temp.path().join("out.7z");
        fs::write(&target, b"original").expect("existing archive");
        let script = write_script(temp.path(), "fake-7z", "echo boom >&2; exit 4");
        let options = CreationOptions {
            overwrite: true,
            ..CreationOptions::default()
        };
        let (entries, _) = prepare_source_entries(&source, &options).expect("entries");
        let error = create_7z_with_program(
            script.as_os_str(),
            &source,
            &entries,
            &[],
            &target,
            temp.path(),
            &options,
        )
        .expect_err("failing 7z");
        assert!(
            matches!(error, ArchiveError::CreationFailed { .. }),
            "unexpected error: {error}"
        );
        assert_eq!(fs::read(&target).expect("read target"), b"original");
        let leftovers: Vec<_> = fs::read_dir(temp.path())
            .expect("read temp")
            .map(|entry| entry.expect("entry").file_name())
            .filter(|name| name.to_string_lossy().starts_with(".rcommander-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
    }

    #[test]
    fn creation_options_debug_redacts_password() {
        let options = CreationOptions {
            password: Some("super-secret".to_owned()),
            ..CreationOptions::default()
        };
        let text = format!("{options:?}");
        assert!(text.contains("<redacted>"));
        assert!(!text.contains("super-secret"));
    }
}
