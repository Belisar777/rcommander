//! Archive integrity verification.
//!
//! Native TAR/TAR.GZ/TAR.XZ and ZIP archives are fully read and checked
//! in-process (headers, decompression streams, CRC/authentication tags).
//! 7z and RAR archives are verified by the external `7z` and `unrar`
//! programs invoked with program + arguments and no shell. A failed external
//! program is never reported as a successful check.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use flate2::read::GzDecoder;
use lzma_rust2::XzReader;

use crate::error::{ArchiveError, Result};
use crate::walk::{
    ArchiveFormat, ArchiveLimits, archive_entries_with_password, command_output, detect_format,
    external_password_arg, open_zip_entry,
};

/// Options for an archive integrity test.
#[derive(Clone, Default)]
pub struct IntegrityOptions {
    /// Optional password for encrypted archives (ZIP, 7z, RAR).
    pub password: Option<String>,
    /// Limits applied while validating and reading archive entries.
    pub limits: ArchiveLimits,
}

impl fmt::Debug for IntegrityOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IntegrityOptions")
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("limits", &self.limits)
            .finish()
    }
}

/// Result of a successful integrity test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityReport {
    /// Detected archive format.
    pub format: ArchiveFormat,
    /// Number of validated entries.
    pub entries: usize,
    /// Sum of uncompressed entry sizes reported by the archive.
    pub total_bytes: u64,
}

/// Verify the integrity of an archive of any supported format.
///
/// Returns [`ArchiveError::IntegrityFailed`] for corrupt or truncated
/// archives, [`ArchiveError::PasswordRequired`] or
/// [`ArchiveError::InvalidPassword`] for encryption failures, and
/// [`ArchiveError::ExternalProgramNotFound`] when a required external tool is
/// missing. Limits, path validation and symlink validation are enforced
/// before and during the check.
pub fn test_archive_integrity(
    archive_path: &Path,
    options: &IntegrityOptions,
) -> Result<IntegrityReport> {
    let format = detect_format(archive_path).map_err(|error| match error {
        ArchiveError::ReadError { path, message } => {
            ArchiveError::IntegrityFailed { path, message }
        }
        other => other,
    })?;
    let entries = archive_entries_with_password(
        archive_path,
        format,
        &options.limits,
        options.password.as_deref(),
    )
    .map_err(|error| map_listing_error(archive_path, error))?;
    let entry_count = entries.len();
    let total_bytes = entries
        .iter()
        .try_fold(0u64, |total, entry| total.checked_add(entry.size))
        .ok_or_else(|| ArchiveError::IntegrityFailed {
            path: archive_path.to_path_buf(),
            message: "total uncompressed size overflows u64".to_owned(),
        })?;

    match format {
        ArchiveFormat::Tar => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            verify_tar_reader(archive_path, file)?;
        }
        ArchiveFormat::TarGz => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            verify_tar_reader(archive_path, GzDecoder::new(file))?;
        }
        ArchiveFormat::TarXz => {
            let file =
                File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
            verify_tar_reader(archive_path, XzReader::new(file, false))?;
        }
        ArchiveFormat::Zip => verify_zip(archive_path, options.password.as_deref())?,
        ArchiveFormat::SevenZ => {
            if entry_count > 0 {
                verify_external(
                    OsStr::new("7z"),
                    ExternalKind::SevenZ,
                    archive_path,
                    options.password.as_deref(),
                )?;
            }
        }
        ArchiveFormat::Rar => {
            // `unrar t` exits with code 10 ("No files to extract") for a
            // valid empty RAR archive; the listing already validated it.
            if entry_count > 0 {
                verify_external(
                    OsStr::new("unrar"),
                    ExternalKind::Rar,
                    archive_path,
                    options.password.as_deref(),
                )?;
            }
        }
    }

    Ok(IntegrityReport {
        format,
        entries: entry_count,
        total_bytes,
    })
}

fn map_listing_error(archive_path: &Path, error: ArchiveError) -> ArchiveError {
    match error {
        ArchiveError::ReadError { path, message } => {
            ArchiveError::IntegrityFailed { path, message }
        }
        ArchiveError::ExternalProgramFailed { program, message } => ArchiveError::IntegrityFailed {
            path: archive_path.to_path_buf(),
            message: format!("{program}: {message}"),
        },
        other => other,
    }
}

fn integrity_failure(path: &Path, message: impl Into<String>) -> ArchiveError {
    ArchiveError::IntegrityFailed {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

fn verify_tar_reader<R: Read>(archive_path: &Path, mut reader: R) -> Result<()> {
    {
        let mut archive = tar::Archive::new(&mut reader);
        let entries = archive.entries().map_err(|error| {
            integrity_failure(archive_path, format!("cannot list TAR archive: {error}"))
        })?;
        for entry in entries {
            let mut entry = entry.map_err(|error| {
                integrity_failure(archive_path, format!("cannot read TAR entry: {error}"))
            })?;
            io::copy(&mut entry, &mut io::sink()).map_err(|error| {
                integrity_failure(archive_path, format!("cannot read TAR entry data: {error}"))
            })?;
        }
    }

    // Drain the remaining stream so compressed formats validate their trailer
    // (gzip CRC/length, xz checksum) and truncation is detected.
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(integrity_failure(
                    archive_path,
                    format!("cannot read archive stream: {error}"),
                ));
            }
        }
    }
    Ok(())
}

fn verify_zip(archive_path: &Path, password: Option<&str>) -> Result<()> {
    let file = File::open(archive_path).map_err(|error| ArchiveError::io(archive_path, error))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        integrity_failure(archive_path, format!("cannot open ZIP archive: {error}"))
    })?;
    for index in 0..archive.len() {
        let mut entry = open_zip_entry(&mut archive, index, archive_path, password)?;
        io::copy(&mut entry, &mut io::sink()).map_err(|error| {
            integrity_failure(
                archive_path,
                format!("cannot read ZIP entry {index}: {error}"),
            )
        })?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ExternalKind {
    SevenZ,
    Rar,
}

fn verify_external(
    program: &OsStr,
    kind: ExternalKind,
    archive_path: &Path,
    password: Option<&str>,
) -> Result<()> {
    let mut args = Vec::new();
    match kind {
        ExternalKind::SevenZ => {
            args.push(OsString::from("t"));
            args.push(OsString::from("-y"));
        }
        ExternalKind::Rar => {
            args.push(OsString::from("t"));
        }
    }
    args.push(external_password_arg(password));
    args.push(OsString::from("--"));
    args.push(archive_path.as_os_str().to_os_string());

    command_output(program, &args, archive_path, password).map_err(|error| match error {
        ArchiveError::ExternalProgramFailed { program, message } => ArchiveError::IntegrityFailed {
            path: archive_path.to_path_buf(),
            message: format!("{program}: {message}"),
        },
        other => other,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    fn write_script(directory: &Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = directory.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
        path
    }

    #[test]
    fn missing_external_tool_is_typed_error() {
        let temp = TempDir::new().expect("tempdir");
        let missing = temp.path().join("missing-7z");
        let archive = temp.path().join("archive.7z");
        fs::write(&archive, b"not relevant").expect("archive placeholder");
        let error = verify_external(missing.as_os_str(), ExternalKind::SevenZ, &archive, None)
            .expect_err("missing tool");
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
    fn failing_external_tool_is_not_success_and_password_is_redacted() {
        let temp = TempDir::new().expect("tempdir");
        let archive = temp.path().join("archive.7z");
        fs::write(&archive, b"corrupt").expect("archive placeholder");
        let secret = "super-secret-integrity";
        let script = write_script(
            temp.path(),
            "failing-7z",
            "echo \"test failed: $*\" >&2; exit 2",
        );
        let error = verify_external(
            script.as_os_str(),
            ExternalKind::SevenZ,
            &archive,
            Some(secret),
        )
        .expect_err("failing tool must fail");
        assert!(
            matches!(error, ArchiveError::IntegrityFailed { ref path, .. } if path == &archive),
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
    fn wrong_password_from_external_tool_is_typed() {
        let temp = TempDir::new().expect("tempdir");
        let archive = temp.path().join("archive.7z");
        fs::write(&archive, b"encrypted").expect("archive placeholder");
        let script = write_script(
            temp.path(),
            "password-7z",
            "echo 'Wrong password' >&2; exit 2",
        );
        let error = verify_external(script.as_os_str(), ExternalKind::SevenZ, &archive, None)
            .expect_err("missing password");
        assert!(
            matches!(error, ArchiveError::PasswordRequired { ref path } if path == &archive),
            "unexpected error: {error}"
        );
        let error = verify_external(
            script.as_os_str(),
            ExternalKind::SevenZ,
            &archive,
            Some("wrong"),
        )
        .expect_err("wrong password");
        assert!(
            matches!(error, ArchiveError::InvalidPassword { ref path } if path == &archive),
            "unexpected error: {error}"
        );
    }
}
