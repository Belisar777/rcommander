//! Deterministic archive entry traversal and content-based format detection.
//!
//! Supported read-only formats are ZIP, TAR, TAR.GZ, TAR.XZ, 7z and RAR.
//! ZIP and TAR variants are read natively; 7z and RAR are listed through
//! verified external programs (`7z` and `unrar`) invoked without a shell.
//!
//! Every entry is validated before it is returned: traversal components,
//! absolute paths, malformed names, unsupported entry types and symbolic
//! links escaping the archive root are rejected. Entries are sorted by raw
//! path bytes so traversal is deterministic.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

use flate2::read::GzDecoder;
use lzma_rust2::XzReader;

use crate::error::{
    ArchiveError, Result, looks_like_password_failure, password_failure, redact_password,
};

/// Maximum accepted symbolic link target length in bytes.
const MAX_SYMLINK_TARGET_BYTES: u64 = 4096;
/// Number of leading bytes read for format detection and TAR checks.
const PREFIX_BYTES: usize = 1024;

/// One entry from an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    /// Path relative to the archive root (normalized, forward components).
    pub relative_path: PathBuf,
    /// Path exactly as stored in the archive (needed by external tools).
    pub source_path: PathBuf,
    /// Original file name (last component of `relative_path`).
    pub name: OsString,
    /// True when this entry is a directory.
    pub is_directory: bool,
    /// True when this entry is a symbolic link inside the archive.
    pub is_symlink: bool,
    /// Stored link target (may be empty for non-links).
    pub symlink_target: Option<PathBuf>,
    /// Uncompressed size in bytes as reported by the archive.
    pub size: u64,
    /// Unix permission bits when reported by the archive.
    pub mode: Option<u32>,
}

impl ArchiveEntry {
    /// True when entering this entry navigates into a subdirectory.
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.is_directory
    }

    /// Name converted for display; invalid UTF-8 is replaced.
    #[must_use]
    pub fn display_name(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }
}

/// Control returned by the visitor to continue or stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkControl {
    /// Keep visiting entries.
    Continue,
    /// Stop the traversal immediately.
    Stop,
}

/// Archives that this crate can handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// TAR (uncompressed tar archive).
    Tar,
    /// ZIP (stored or compressed entries).
    Zip,
    /// TAR.GZ (tar with gzip compression).
    TarGz,
    /// TAR.XZ (tar with xz compression).
    TarXz,
    /// 7z (seven-zip archive, external 7z required).
    SevenZ,
    /// RAR (RAR archive, external unrar required; read-only).
    Rar,
}

impl std::fmt::Display for ArchiveFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArchiveFormat::Tar => write!(f, "Tar"),
            ArchiveFormat::Zip => write!(f, "Zip"),
            ArchiveFormat::TarGz => write!(f, "TarGz"),
            ArchiveFormat::TarXz => write!(f, "TarXz"),
            ArchiveFormat::SevenZ => write!(f, "SevenZ"),
            ArchiveFormat::Rar => write!(f, "Rar"),
        }
    }
}

/// Configurable limits for archive listing and extraction.
///
/// A zero value disables the corresponding limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArchiveLimits {
    /// Maximum number of entries; 0 means unlimited.
    pub max_items: usize,
    /// Maximum sum of uncompressed entry sizes in bytes; 0 means unlimited.
    pub max_total_bytes: u64,
    /// Maximum archive file size in bytes; 0 means unlimited.
    pub max_archive_size: u64,
}

/// Detect the archive format from the file contents, ignoring its extension.
///
/// Returns [`ArchiveError::UnsupportedFormat`] for unknown or unsupported
/// content, and [`ArchiveError::Io`] when the file cannot be read.
pub fn detect_format(path: &Path) -> Result<ArchiveFormat> {
    let prefix = read_prefix(path, PREFIX_BYTES)?;

    if is_zip(&prefix) {
        return Ok(ArchiveFormat::Zip);
    }
    if prefix.starts_with(b"7z\xbc\xaf\x27\x1c") {
        return Ok(ArchiveFormat::SevenZ);
    }
    if is_rar(&prefix) {
        return Ok(ArchiveFormat::Rar);
    }
    if prefix.starts_with(&[0x1f, 0x8b]) {
        let inner = decompress_prefix(path, CompressedKind::Gzip)?;
        if looks_like_tar(&inner) {
            return Ok(ArchiveFormat::TarGz);
        }
        return Err(ArchiveError::UnsupportedFormat {
            format: "gzip data that is not a TAR archive".to_owned(),
        });
    }
    if prefix.starts_with(&[0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00]) {
        let inner = decompress_prefix(path, CompressedKind::Xz)?;
        if looks_like_tar(&inner) {
            return Ok(ArchiveFormat::TarXz);
        }
        return Err(ArchiveError::UnsupportedFormat {
            format: "xz data that is not a TAR archive".to_owned(),
        });
    }
    if looks_like_tar(&prefix) {
        return Ok(ArchiveFormat::Tar);
    }

    Err(ArchiveError::UnsupportedFormat {
        format: "unknown archive content".to_owned(),
    })
}

/// List and validate all entries of an archive in deterministic order.
///
/// The archive is fully parsed and validated before the result is returned.
/// Any unsafe entry, unsupported entry type or exceeded limit fails the whole
/// operation; no partial result is returned.
pub fn archive_entries(
    root: &Path,
    format: ArchiveFormat,
    limits: &ArchiveLimits,
) -> Result<Vec<ArchiveEntry>> {
    archive_entries_with_password(root, format, limits, None)
}

/// List and validate all entries of an archive, optionally using a password
/// for encrypted archives.
///
/// Passwords are only passed to the archive backend; they are never included
/// in returned errors.
pub fn archive_entries_with_password(
    root: &Path,
    format: ArchiveFormat,
    limits: &ArchiveLimits,
    password: Option<&str>,
) -> Result<Vec<ArchiveEntry>> {
    check_archive_size(root, limits)?;
    let mut collector = Collector::new(limits);

    match format {
        ArchiveFormat::Tar => {
            let file = File::open(root).map_err(|error| ArchiveError::io(root, error))?;
            collect_tar(root, file, &mut collector)?;
        }
        ArchiveFormat::TarGz => {
            let file = File::open(root).map_err(|error| ArchiveError::io(root, error))?;
            collect_tar(root, GzDecoder::new(file), &mut collector)?;
        }
        ArchiveFormat::TarXz => {
            let file = File::open(root).map_err(|error| ArchiveError::io(root, error))?;
            collect_tar(root, XzReader::new(file, false), &mut collector)?;
        }
        ArchiveFormat::Zip => collect_zip(root, password, &mut collector)?,
        ArchiveFormat::SevenZ => {
            collect_7z(OsStr::new("7z"), root, password, &mut collector)?;
        }
        ArchiveFormat::Rar => {
            collect_rar(OsStr::new("unrar"), root, password, &mut collector)?;
        }
    }

    let mut entries = collector.entries;
    entries.sort_by(|left, right| {
        left.relative_path
            .as_os_str()
            .as_bytes()
            .cmp(right.relative_path.as_os_str().as_bytes())
    });
    Ok(entries)
}

/// Walk all entries in an archive, calling `visit` for each in sorted order.
///
/// The archive is fully validated, including limits, before `visit` is called
/// for the first entry. Returning [`WalkControl::Stop`] stops the traversal.
pub fn archive_walk<F>(
    root: &Path,
    format: ArchiveFormat,
    limits: &ArchiveLimits,
    visit: F,
) -> Result<()>
where
    F: FnMut(&ArchiveEntry) -> WalkControl,
{
    archive_walk_with_password(root, format, limits, None, visit)
}

/// Walk all entries in an archive, optionally using a password for encrypted
/// archives.
pub fn archive_walk_with_password<F>(
    root: &Path,
    format: ArchiveFormat,
    limits: &ArchiveLimits,
    password: Option<&str>,
    mut visit: F,
) -> Result<()>
where
    F: FnMut(&ArchiveEntry) -> WalkControl,
{
    let entries = archive_entries_with_password(root, format, limits, password)?;
    for entry in &entries {
        if visit(entry) == WalkControl::Stop {
            break;
        }
    }
    Ok(())
}

/// Check whether the `7z` program is available.
#[must_use]
pub fn seven_z_available() -> bool {
    seven_z_available_with_program(OsStr::new("7z"))
}

/// Check whether the `unrar` program is available.
#[must_use]
pub fn unrar_available() -> bool {
    unrar_available_with_program(OsStr::new("unrar"))
}

fn seven_z_available_with_program(program: &OsStr) -> bool {
    program_available(program, &["i"])
}

fn unrar_available_with_program(program: &OsStr) -> bool {
    program_available(program, &["-?"])
}

fn program_available(program: &OsStr, args: &[&str]) -> bool {
    let mut command = Command::new(program);
    command
        .args(args.iter().copied())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    spawn_with_retry(&mut command)
        .and_then(|child| child.wait_with_output())
        .is_ok_and(|output| output.status.success())
}

/// Spawn an external program, retrying briefly on `ETXTBSY`.
///
/// Executing a freshly written script while another thread has just forked
/// can transiently fail with `ExecutableFileBusy` (the forked child briefly
/// inherits the write descriptor). Retrying the spawn avoids spurious
/// failures without ever using a shell.
pub(crate) fn spawn_with_retry(command: &mut Command) -> io::Result<std::process::Child> {
    const MAX_ATTEMPTS: usize = 16;
    let mut attempt = 0;
    loop {
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy && attempt < MAX_ATTEMPTS =>
            {
                attempt += 1;
                std::thread::yield_now();
            }
            Err(error) => return Err(error),
        }
    }
}

fn check_archive_size(root: &Path, limits: &ArchiveLimits) -> Result<()> {
    let metadata = std::fs::metadata(root).map_err(|error| ArchiveError::io(root, error))?;
    if limits.max_archive_size > 0 && metadata.len() > limits.max_archive_size {
        return Err(ArchiveError::LimitError {
            message: format!(
                "archive {} is {} bytes, limit is {} bytes",
                root.display(),
                metadata.len(),
                limits.max_archive_size
            ),
        });
    }
    Ok(())
}

struct Collector<'a> {
    entries: Vec<ArchiveEntry>,
    total_bytes: u64,
    limits: &'a ArchiveLimits,
}

impl<'a> Collector<'a> {
    fn new(limits: &'a ArchiveLimits) -> Self {
        Self {
            entries: Vec::new(),
            total_bytes: 0,
            limits,
        }
    }

    fn push(&mut self, entry: ArchiveEntry) -> Result<()> {
        if self.limits.max_items > 0 && self.entries.len() >= self.limits.max_items {
            return Err(ArchiveError::LimitError {
                message: format!("archive has more than {} entries", self.limits.max_items),
            });
        }
        let total =
            self.total_bytes
                .checked_add(entry.size)
                .ok_or_else(|| ArchiveError::LimitError {
                    message: "total uncompressed size overflows u64".to_owned(),
                })?;
        if self.limits.max_total_bytes > 0 && total > self.limits.max_total_bytes {
            return Err(ArchiveError::LimitError {
                message: format!(
                    "total uncompressed size exceeds {} bytes",
                    self.limits.max_total_bytes
                ),
            });
        }
        self.total_bytes = total;
        self.entries.push(entry);
        Ok(())
    }
}

fn collect_tar<R: Read>(root: &Path, reader: R, collector: &mut Collector<'_>) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|error| ArchiveError::read(root, format!("cannot list TAR archive: {error}")))?;

    for entry_result in entries {
        let entry = entry_result
            .map_err(|error| ArchiveError::read(root, format!("cannot read TAR entry: {error}")))?;
        let entry_type = entry.header().entry_type();
        if is_tar_metadata(entry_type) {
            continue;
        }

        let raw_path = entry.path_bytes().to_vec();
        let mode = entry.header().mode().ok();
        let (is_dir, is_symlink, target_raw, size) = if entry_type.is_dir() {
            (true, false, None, 0)
        } else if entry_type.is_symlink() {
            let target = entry.link_name_bytes().map(|bytes| bytes.to_vec());
            (false, true, target, entry.size())
        } else if entry_type.is_file() || entry_type.is_contiguous() {
            (false, false, None, entry.size())
        } else {
            let path = normalize_entry_path(&raw_path)
                .ok()
                .flatten()
                .unwrap_or_else(|| lossy_path(&raw_path));
            return Err(ArchiveError::UnsupportedEntry {
                path,
                kind: format!("{entry_type:?}"),
            });
        };

        if let Some(entry) = make_entry(
            &raw_path,
            is_dir,
            is_symlink,
            target_raw.as_deref(),
            size,
            mode,
        )? {
            collector.push(entry)?;
        }
    }
    Ok(())
}

/// Open one ZIP entry with optional password, mapping password failures to
/// clear typed errors and never exposing the password in messages.
pub(crate) fn open_zip_entry<'a, R: Read + Seek>(
    archive: &'a mut zip::ZipArchive<R>,
    index: usize,
    root: &Path,
    password: Option<&str>,
) -> Result<zip::read::ZipFile<'a, R>> {
    let result = match password {
        Some(password) => archive.by_index_decrypt(index, password.as_bytes()),
        None => archive.by_index(index),
    };
    result.map_err(|error| match error {
        zip::result::ZipError::UnsupportedArchive(message)
            if message == zip::result::ZipError::PASSWORD_REQUIRED =>
        {
            ArchiveError::PasswordRequired {
                path: root.to_path_buf(),
            }
        }
        zip::result::ZipError::InvalidPassword => password_failure(root, password.is_some()),
        other => ArchiveError::read(root, format!("cannot read ZIP entry {index}: {other}")),
    })
}

fn collect_zip(root: &Path, password: Option<&str>, collector: &mut Collector<'_>) -> Result<()> {
    let file = File::open(root).map_err(|error| ArchiveError::io(root, error))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| ArchiveError::read(root, format!("cannot open ZIP archive: {error}")))?;

    for index in 0..archive.len() {
        let mut entry = open_zip_entry(&mut archive, index, root, password)?;
        let raw_path = entry.name_raw().to_vec();
        let is_dir = entry.is_dir();
        let is_symlink = entry.is_symlink();
        let size = entry.size();
        let mode = entry.unix_mode().map(|mode| mode & 0o7777);
        let target_raw = if is_symlink {
            if size > MAX_SYMLINK_TARGET_BYTES {
                return Err(ArchiveError::InvalidEntryName {
                    path: lossy_path(&raw_path),
                    reason: format!(
                        "symbolic link target exceeds {MAX_SYMLINK_TARGET_BYTES} bytes"
                    ),
                });
            }
            let mut buffer = Vec::new();
            let mut limited = (&mut entry).take(MAX_SYMLINK_TARGET_BYTES + 1);
            limited.read_to_end(&mut buffer).map_err(|error| {
                ArchiveError::read(
                    root,
                    format!("cannot read ZIP symbolic link target: {error}"),
                )
            })?;
            if buffer.len() as u64 > MAX_SYMLINK_TARGET_BYTES {
                return Err(ArchiveError::InvalidEntryName {
                    path: lossy_path(&raw_path),
                    reason: format!(
                        "symbolic link target exceeds {MAX_SYMLINK_TARGET_BYTES} bytes"
                    ),
                });
            }
            Some(buffer)
        } else {
            None
        };

        if let Some(entry) = make_entry(
            &raw_path,
            is_dir,
            is_symlink,
            target_raw.as_deref(),
            size,
            mode,
        )? {
            collector.push(entry)?;
        }
    }
    Ok(())
}

fn collect_7z(
    program: &OsStr,
    root: &Path,
    password: Option<&str>,
    collector: &mut Collector<'_>,
) -> Result<()> {
    let mut args = vec![
        OsString::from("l"),
        OsString::from("-slt"),
        OsString::from("-ba"),
    ];
    args.push(external_password_arg(password));
    args.push(OsString::from("--"));
    args.push(root.as_os_str().to_os_string());
    let output = command_output(program, &args, root, password)?;
    parse_7z_listing(program, root, password, &output.stdout, collector)
}

fn parse_7z_listing(
    program: &OsStr,
    root: &Path,
    password: Option<&str>,
    listing: &[u8],
    collector: &mut Collector<'_>,
) -> Result<()> {
    let mut current: Option<SevenZRecord> = None;
    for raw_line in listing.split(|byte| *byte == b'\n') {
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        if line.is_empty() {
            if let Some(record) = current.take() {
                finish_7z_record(program, root, password, record, collector)?;
            }
            continue;
        }
        if let Some(value) = line.strip_prefix(b"Path = ".as_slice()) {
            if let Some(record) = current.take() {
                finish_7z_record(program, root, password, record, collector)?;
            }
            current = Some(SevenZRecord {
                path: value.to_vec(),
                ..SevenZRecord::default()
            });
        } else if let Some(value) = line.strip_prefix(b"Size = ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.size = parse_decimal_u64(value, root, "7z entry size")?;
            }
        } else if let Some(value) = line.strip_prefix(b"Attributes = ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.attributes = value.to_vec();
            }
        }
    }
    if let Some(record) = current.take() {
        finish_7z_record(program, root, password, record, collector)?;
    }
    Ok(())
}

#[derive(Default)]
struct SevenZRecord {
    path: Vec<u8>,
    size: u64,
    attributes: Vec<u8>,
}

fn finish_7z_record(
    program: &OsStr,
    root: &Path,
    password: Option<&str>,
    record: SevenZRecord,
    collector: &mut Collector<'_>,
) -> Result<()> {
    let (is_dir, is_symlink) = parse_7z_attributes(&record.attributes);
    let mode = parse_unix_mode(&record.attributes);
    let target_raw = if is_symlink {
        if record.size > MAX_SYMLINK_TARGET_BYTES {
            return Err(ArchiveError::InvalidEntryName {
                path: lossy_path(&record.path),
                reason: format!("symbolic link target exceeds {MAX_SYMLINK_TARGET_BYTES} bytes"),
            });
        }
        let entry_path = OsStr::from_bytes(&record.path);
        let args = vec![
            OsString::from("x"),
            OsString::from("-so"),
            OsString::from("-y"),
            OsString::from("-spd"),
            external_password_arg(password),
            OsString::from("--"),
            root.as_os_str().to_os_string(),
            entry_path.to_os_string(),
        ];
        let output = command_output(program, &args, root, password)?;
        if output.stdout.len() as u64 > MAX_SYMLINK_TARGET_BYTES {
            return Err(ArchiveError::InvalidEntryName {
                path: lossy_path(&record.path),
                reason: format!("symbolic link target exceeds {MAX_SYMLINK_TARGET_BYTES} bytes"),
            });
        }
        Some(output.stdout)
    } else {
        None
    };

    if let Some(entry) = make_entry(
        &record.path,
        is_dir,
        is_symlink,
        target_raw.as_deref(),
        record.size,
        mode,
    )? {
        collector.push(entry)?;
    }
    Ok(())
}

fn parse_7z_attributes(attributes: &[u8]) -> (bool, bool) {
    let text = String::from_utf8_lossy(attributes);
    let mut is_dir = false;
    let mut is_symlink = false;
    for token in text.split_whitespace() {
        if token == "D" || token.starts_with("D....") {
            is_dir = true;
        }
        if token.len() >= 10 {
            match token.as_bytes()[0] {
                b'd' => is_dir = true,
                b'l' => is_symlink = true,
                _ => {}
            }
        }
    }
    (is_dir, is_symlink)
}

fn collect_rar(
    program: &OsStr,
    root: &Path,
    password: Option<&str>,
    collector: &mut Collector<'_>,
) -> Result<()> {
    let args = vec![
        OsString::from("lt"),
        external_password_arg(password),
        OsString::from("--"),
        root.as_os_str().to_os_string(),
    ];
    let output = command_output(program, &args, root, password)?;
    parse_rar_listing(root, &output.stdout, collector)
}

fn parse_rar_listing(root: &Path, listing: &[u8], collector: &mut Collector<'_>) -> Result<()> {
    let mut current: Option<RarRecord> = None;
    for raw_line in listing.split(|byte| *byte == b'\n') {
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        if line.is_empty() {
            if let Some(record) = current.take() {
                finish_rar_record(root, record, collector)?;
            }
            continue;
        }
        let trimmed = trim_start_spaces(line);
        if let Some(value) = trimmed.strip_prefix(b"Name: ".as_slice()) {
            if let Some(record) = current.take() {
                finish_rar_record(root, record, collector)?;
            }
            current = Some(RarRecord {
                path: value.to_vec(),
                ..RarRecord::default()
            });
        } else if let Some(value) = trimmed.strip_prefix(b"Type: ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.kind = value.to_vec();
            }
        } else if let Some(value) = trimmed.strip_prefix(b"Target: ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.target = Some(value.to_vec());
            }
        } else if let Some(value) = trimmed.strip_prefix(b"Size: ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.size = parse_decimal_u64(value, root, "RAR entry size")?;
            }
        } else if let Some(value) = trimmed.strip_prefix(b"Attributes: ".as_slice()) {
            if let Some(record) = current.as_mut() {
                record.attributes = value.to_vec();
            }
        }
    }
    if let Some(record) = current.take() {
        finish_rar_record(root, record, collector)?;
    }
    Ok(())
}

#[derive(Default)]
struct RarRecord {
    path: Vec<u8>,
    kind: Vec<u8>,
    target: Option<Vec<u8>>,
    size: u64,
    attributes: Vec<u8>,
}

fn finish_rar_record(root: &Path, record: RarRecord, collector: &mut Collector<'_>) -> Result<()> {
    let kind = String::from_utf8_lossy(&record.kind).to_ascii_lowercase();
    let first_attribute = record.attributes.first().copied();
    let is_dir =
        first_attribute == Some(b'd') || record.path.ends_with(b"/") || kind.contains("directory");
    let is_symlink = kind.contains("symbolic link") || first_attribute == Some(b'l');
    let target_raw = if is_symlink { record.target } else { None };
    let mode = parse_unix_mode(&record.attributes);

    if let Some(entry) = make_entry(
        &record.path,
        is_dir,
        is_symlink,
        target_raw.as_deref(),
        record.size,
        mode,
    )? {
        collector.push(entry)?;
    } else if record.path.is_empty() {
        return Err(ArchiveError::read(
            root,
            "RAR listing contained an entry without a name",
        ));
    }
    Ok(())
}

fn parse_unix_mode(attributes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(attributes).ok()?;
    let token = text.split_whitespace().find(|token| {
        token.len() == 10 && matches!(token.as_bytes().first(), Some(b'-' | b'd' | b'l'))
    })?;
    let bytes = token.as_bytes();
    let mut mode = 0u32;
    let groups = [
        (bytes[1], bytes[2], bytes[3], 0o400, 0o200, 0o100, 0o4000),
        (bytes[4], bytes[5], bytes[6], 0o040, 0o020, 0o010, 0o2000),
        (bytes[7], bytes[8], bytes[9], 0o004, 0o002, 0o001, 0o1000),
    ];
    for (read, write, exec, read_bit, write_bit, exec_bit, special_bit) in groups {
        match read {
            b'r' => mode |= read_bit,
            b'-' => {}
            _ => return None,
        }
        match write {
            b'w' => mode |= write_bit,
            b'-' => {}
            _ => return None,
        }
        match exec {
            b'x' => mode |= exec_bit,
            b'-' => {}
            b's' | b'S' | b't' | b'T' => {
                mode |= exec_bit;
                mode |= special_bit;
            }
            _ => return None,
        }
    }
    Some(mode)
}

fn make_entry(
    raw_path: &[u8],
    is_dir: bool,
    is_symlink: bool,
    symlink_target_raw: Option<&[u8]>,
    size: u64,
    mode: Option<u32>,
) -> Result<Option<ArchiveEntry>> {
    let Some(relative_path) = normalize_entry_path(raw_path)? else {
        return Ok(None);
    };
    let name = relative_path
        .file_name()
        .ok_or_else(|| ArchiveError::InvalidEntryName {
            path: relative_path.clone(),
            reason: "entry has no file name".to_owned(),
        })?
        .to_os_string();
    let symlink_target = if is_symlink {
        let raw_target = symlink_target_raw.ok_or_else(|| ArchiveError::InvalidEntryName {
            path: relative_path.clone(),
            reason: "symbolic link has no target".to_owned(),
        })?;
        Some(validate_symlink_target(&relative_path, raw_target)?)
    } else {
        None
    };

    let source_path = PathBuf::from(OsStr::from_bytes(raw_path));
    Ok(Some(ArchiveEntry {
        relative_path,
        source_path,
        name,
        is_directory: is_dir && !is_symlink,
        is_symlink,
        symlink_target,
        size,
        mode,
    }))
}

pub(crate) fn normalize_entry_path(raw: &[u8]) -> Result<Option<PathBuf>> {
    if raw.is_empty() {
        return Err(ArchiveError::InvalidEntryName {
            path: PathBuf::new(),
            reason: "empty entry name".to_owned(),
        });
    }
    if raw.contains(&0) {
        return Err(ArchiveError::InvalidEntryName {
            path: lossy_path(raw),
            reason: "entry name contains a NUL byte".to_owned(),
        });
    }
    let path = Path::new(OsStr::from_bytes(raw));
    if path.is_absolute() {
        return Err(ArchiveError::AbsolutePath {
            path: path.to_path_buf(),
        });
    }

    let mut normalized = PathBuf::new();
    let mut has_component = false;
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                normalized.push(part);
                has_component = true;
            }
            Component::ParentDir => {
                return Err(ArchiveError::PathTraversal {
                    path: path.to_path_buf(),
                });
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::AbsolutePath {
                    path: path.to_path_buf(),
                });
            }
        }
    }

    if has_component {
        Ok(Some(normalized))
    } else {
        Ok(None)
    }
}

pub(crate) fn validate_symlink_target(entry_path: &Path, raw_target: &[u8]) -> Result<PathBuf> {
    let target_path = PathBuf::from(OsStr::from_bytes(raw_target));
    if raw_target.is_empty() || raw_target.contains(&0) {
        return Err(ArchiveError::UnsafeSymlink {
            path: entry_path.to_path_buf(),
            target: target_path,
        });
    }
    let target = Path::new(OsStr::from_bytes(raw_target));
    if target.is_absolute() {
        return Err(ArchiveError::UnsafeSymlink {
            path: entry_path.to_path_buf(),
            target: target.to_path_buf(),
        });
    }

    let mut resolved: Vec<OsString> = Vec::new();
    if let Some(parent) = entry_path.parent() {
        for component in parent.components() {
            if let Component::Normal(part) = component {
                resolved.push(part.to_os_string());
            }
        }
    }
    for component in target.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => resolved.push(part.to_os_string()),
            Component::ParentDir => {
                if resolved.pop().is_none() {
                    return Err(ArchiveError::UnsafeSymlink {
                        path: entry_path.to_path_buf(),
                        target: target.to_path_buf(),
                    });
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::UnsafeSymlink {
                    path: entry_path.to_path_buf(),
                    target: target.to_path_buf(),
                });
            }
        }
    }
    Ok(target.to_path_buf())
}

fn read_prefix(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    read_limited_prefix(&mut file, limit, path, "cannot read archive")
}

#[derive(Clone, Copy)]
enum CompressedKind {
    Gzip,
    Xz,
}

fn decompress_prefix(path: &Path, kind: CompressedKind) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    match kind {
        CompressedKind::Gzip => {
            let mut decoder = GzDecoder::new(file);
            read_limited_prefix(
                &mut decoder,
                PREFIX_BYTES,
                path,
                "cannot decompress gzip stream",
            )
        }
        CompressedKind::Xz => {
            let mut decoder = XzReader::new(file, false);
            read_limited_prefix(
                &mut decoder,
                PREFIX_BYTES,
                path,
                "cannot decompress xz stream",
            )
        }
    }
}

fn read_limited_prefix<R: Read>(
    reader: &mut R,
    limit: usize,
    path: &Path,
    context: &str,
) -> Result<Vec<u8>> {
    let mut buffer = vec![0u8; limit];
    let mut filled = 0;
    while filled < limit {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(ArchiveError::read(path, format!("{context}: {error}")));
            }
        }
    }
    buffer.truncate(filled);
    Ok(buffer)
}

fn looks_like_tar(bytes: &[u8]) -> bool {
    if bytes.len() >= 512 && &bytes[257..262] == b"ustar" {
        return true;
    }
    bytes.len() >= 1024 && bytes[..1024].iter().all(|byte| *byte == 0)
}

pub(crate) fn is_tar_metadata(entry_type: tar::EntryType) -> bool {
    entry_type.is_pax_global_extensions()
        || entry_type.is_pax_local_extensions()
        || entry_type.is_gnu_longname()
        || entry_type.is_gnu_longlink()
}

fn is_zip(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes[0] != b'P' || bytes[1] != b'K' {
        return false;
    }
    matches!((bytes[2], bytes[3]), (3, 4) | (5, 6) | (7, 8))
}

fn is_rar(bytes: &[u8]) -> bool {
    bytes.starts_with(b"Rar!\x1a\x07\x00") || bytes.starts_with(b"Rar!\x1a\x07\x01\x00")
}

/// Password switch for external archive tools: `-p-` disables prompting and
/// `-p<secret>` supplies a password as a single program argument (never via a
/// shell). The value is never included in errors.
pub(crate) fn external_password_arg(password: Option<&str>) -> OsString {
    match password {
        Some(password) => {
            let mut arg = OsString::from("-p");
            arg.push(password);
            arg
        }
        None => OsString::from("-p-"),
    }
}

pub(crate) fn command_output(
    program: &OsStr,
    args: &[OsString],
    path: &Path,
    password: Option<&str>,
) -> Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let output = spawn_with_retry(&mut command)
        .and_then(|child| child.wait_with_output())
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                ArchiveError::ExternalProgramNotFound {
                    program: program.to_string_lossy().into_owned(),
                }
            } else {
                ArchiveError::read(
                    path,
                    format!("cannot run {}: {error}", program.to_string_lossy()),
                )
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let raw_detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        let detail = redact_password(raw_detail, password);
        if looks_like_password_failure(&detail) {
            return Err(password_failure(path, password.is_some()));
        }
        let status = output.status.code().map_or_else(
            || "terminated by signal".to_owned(),
            |code| format!("exit code {code}"),
        );
        let mut detail = detail.lines().take(4).collect::<Vec<_>>().join(" | ");
        if detail.chars().count() > 300 {
            detail = detail.chars().take(300).collect();
        }
        return Err(ArchiveError::ExternalProgramFailed {
            program: program.to_string_lossy().into_owned(),
            message: format!("{status}: {detail}"),
        });
    }
    Ok(output)
}

fn parse_decimal_u64(value: &[u8], path: &Path, what: &str) -> Result<u64> {
    let text = std::str::from_utf8(value)
        .map_err(|_| ArchiveError::read(path, format!("{what} is not valid UTF-8")))?;
    text.trim()
        .parse::<u64>()
        .map_err(|_| ArchiveError::read(path, format!("invalid {what}: {text:?}")))
}

fn trim_start_spaces(mut line: &[u8]) -> &[u8] {
    while let Some((first, rest)) = line.split_first() {
        if *first == b' ' {
            line = rest;
        } else {
            break;
        }
    }
    line
}

fn lossy_path(raw: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(raw).into_owned())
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

    #[test]
    fn availability_checks_use_valid_arguments_and_report_missing_programs() {
        let temp = TempDir::new().expect("tempdir");
        let fake_7z = write_script(
            temp.path(),
            "fake-7z",
            "if [ \"$1\" = \"i\" ]; then exit 0; else exit 2; fi",
        );
        assert!(seven_z_available_with_program(fake_7z.as_os_str()));

        let fake_unrar = write_script(
            temp.path(),
            "fake-unrar",
            "if [ \"$1\" = \"-?\" ]; then exit 0; else exit 2; fi",
        );
        assert!(unrar_available_with_program(fake_unrar.as_os_str()));

        let missing = temp.path().join("missing-program");
        assert!(!seven_z_available_with_program(missing.as_os_str()));
        assert!(!unrar_available_with_program(missing.as_os_str()));
    }

    #[test]
    fn missing_external_programs_return_clear_errors() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing-program");
        let limits = ArchiveLimits::default();

        let mut collector = Collector::new(&limits);
        let error = collect_7z(missing.as_os_str(), temp.path(), None, &mut collector)
            .expect_err("missing 7z");
        assert!(
            matches!(
                error,
                ArchiveError::ExternalProgramNotFound { ref program }
                    if program == &missing.to_string_lossy().into_owned()
            ),
            "unexpected error: {error}"
        );

        let mut collector = Collector::new(&limits);
        let error = collect_rar(missing.as_os_str(), temp.path(), None, &mut collector)
            .expect_err("missing unrar");
        assert!(
            matches!(
                error,
                ArchiveError::ExternalProgramNotFound { ref program }
                    if program == &missing.to_string_lossy().into_owned()
            ),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn external_password_failures_are_typed_and_redacted() {
        let temp = TempDir::new().expect("tempdir");
        let fake_7z = write_script(
            temp.path(),
            "fake-7z",
            "echo \"wrong password: $*\" >&2; exit 2",
        );
        let limits = ArchiveLimits::default();

        let mut collector = Collector::new(&limits);
        let error = collect_7z(fake_7z.as_os_str(), temp.path(), None, &mut collector)
            .expect_err("missing password");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == temp.path()),
            "unexpected error: {error}"
        );

        let mut collector = Collector::new(&limits);
        let secret = "super-secret-value";
        let error = collect_7z(
            fake_7z.as_os_str(),
            temp.path(),
            Some(secret),
            &mut collector,
        )
        .expect_err("wrong password");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == temp.path()),
            "unexpected error: {error}"
        );
        assert!(!error.to_string().contains(secret));

        let failing = write_script(
            temp.path(),
            "failing-7z",
            "printf '%s\\n' \"$*\" >&2; exit 5",
        );
        let mut collector = Collector::new(&limits);
        let error = collect_7z(
            failing.as_os_str(),
            temp.path(),
            Some(secret),
            &mut collector,
        )
        .expect_err("tool failure");
        assert!(
            matches!(error, ArchiveError::ExternalProgramFailed { .. }),
            "unexpected error: {error}"
        );
        let message = error.to_string();
        assert!(!message.contains(secret), "password leaked: {message}");
        assert!(
            message.contains("<redacted>"),
            "password not redacted: {message}"
        );
    }

    #[test]
    fn path_normalization_rejects_traversal_and_absolute_paths() {
        assert!(matches!(
            normalize_entry_path(b"../../escape"),
            Err(ArchiveError::PathTraversal { .. })
        ));
        assert!(matches!(
            normalize_entry_path(b"dir/../../escape"),
            Err(ArchiveError::PathTraversal { .. })
        ));
        assert!(matches!(
            normalize_entry_path(b"/etc/passwd"),
            Err(ArchiveError::AbsolutePath { .. })
        ));
        assert_eq!(
            normalize_entry_path(b"./dir//file.txt").expect("normalize"),
            Some(PathBuf::from("dir/file.txt"))
        );
        assert_eq!(normalize_entry_path(b"./").expect("normalize"), None);
    }

    #[test]
    fn symlink_validation_rejects_escape_and_allows_internal_targets() {
        let error = validate_symlink_target(Path::new("link.txt"), b"../../outside")
            .expect_err("escaping target");
        assert!(matches!(error, ArchiveError::UnsafeSymlink { .. }));
        let error = validate_symlink_target(Path::new("link.txt"), b"/etc/passwd")
            .expect_err("absolute target");
        assert!(matches!(error, ArchiveError::UnsafeSymlink { .. }));

        assert_eq!(
            validate_symlink_target(Path::new("sub/link.txt"), b"../target.txt")
                .expect("internal target"),
            PathBuf::from("../target.txt")
        );
        assert_eq!(
            validate_symlink_target(Path::new("sub/link.txt"), b"a.txt").expect("sibling target"),
            PathBuf::from("a.txt")
        );
    }

    #[test]
    fn unix_modes_are_parsed_from_attribute_strings() {
        assert_eq!(parse_unix_mode(b"A -rw-r--r--"), Some(0o644));
        assert_eq!(parse_unix_mode(b"D drwxrwxr-x"), Some(0o775));
        assert_eq!(parse_unix_mode(b"A lrwxrwxrwx"), Some(0o777));
        assert_eq!(parse_unix_mode(b"drwxr-xr-x"), Some(0o755));
        assert_eq!(parse_unix_mode(b"-rwsr-xr-x"), Some(0o4755));
        assert_eq!(parse_unix_mode(b"invalid"), None);
    }

    #[test]
    fn seven_z_listing_rejects_absolute_paths() {
        let limits = ArchiveLimits::default();
        let mut collector = Collector::new(&limits);
        let listing = b"Path = /etc/passwd\nSize = 1\nAttributes = A -rw-r--r--\n\n";
        let error = parse_7z_listing(
            OsStr::new("missing-7z"),
            Path::new("archive.7z"),
            None,
            listing,
            &mut collector,
        )
        .expect_err("absolute path");
        assert!(
            matches!(
                error,
                ArchiveError::AbsolutePath { ref path } if path == Path::new("/etc/passwd")
            ),
            "unexpected error: {error}"
        );
    }
}
