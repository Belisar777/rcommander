//! Background archive operations requested by the TUI (features 090–093,
//! 099–103, 105–106).
//!
//! Extraction, creation, repacking and integrity checks run on a worker
//! thread so the terminal event loop keeps handling input. Requests are plain
//! data; results arrive through a standard channel with exact paths in every
//! error message. Passwords are never part of the TUI request yet, so
//! encrypted archives report a clear password error from the archive crate.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use rcommander_archive::{
    AddOptions, CreateFormat, CreationOptions, ExtractionOptions, IntegrityOptions, add_to_archive,
    create_archive, extract_archive, extract_selected_entries, test_archive_integrity,
};
use rcommander_core::{OperationKind, OperationLogEntry, OperationStatus};

/// Plain-data archive operation waiting for the worker thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveRequest {
    /// Extract selected entries (or the whole archive when empty) to a target.
    Extract {
        /// Exact archive path.
        archive: PathBuf,
        /// Exact destination directory.
        target_dir: PathBuf,
        /// Relative archive paths; empty means the whole archive.
        selected: Vec<PathBuf>,
        /// Refuse writes in read-only mode.
        read_only: bool,
    },
    /// Create a new archive from the contents of one directory.
    Create {
        /// Output archive format.
        format: CreateFormat,
        /// Directory whose contents are archived.
        source_dir: PathBuf,
        /// Exact output archive path.
        archive_path: PathBuf,
        /// Refuse writes in read-only mode.
        read_only: bool,
    },
    /// Add local entries to an existing archive by safe repacking.
    Add {
        /// Exact target archive path.
        archive_path: PathBuf,
        /// Exact local source paths to add.
        sources: Vec<PathBuf>,
        /// Refuse writes in read-only mode.
        read_only: bool,
    },
    /// Verify an archive's integrity.
    Test {
        /// Exact archive path.
        archive_path: PathBuf,
    },
}

impl ArchiveRequest {
    /// True when the request modifies files and must respect read-only mode.
    #[must_use]
    pub const fn is_write(&self) -> bool {
        matches!(
            self,
            Self::Extract { .. } | Self::Create { .. } | Self::Add { .. }
        )
    }
}

/// Finished archive operation delivered back to the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveOutcome {
    /// Human-readable success message or exact-path error.
    pub result: Result<String, String>,
    /// True when directory listings may have changed and should reload.
    pub refresh_panels: bool,
}

/// Executes one archive request synchronously.
///
/// Exposed for tests and for callers that do not need a worker thread; the
/// TUI always calls it through [`spawn_archive_request`].
#[must_use]
pub fn execute_archive_request(request: &ArchiveRequest) -> ArchiveOutcome {
    let outcome = match request {
        ArchiveRequest::Extract {
            archive,
            target_dir,
            selected,
            read_only,
        } => {
            let options = ExtractionOptions {
                include_hidden: true,
                preserve_symlinks: false,
                overwrite: false,
                read_only: *read_only,
                ..ExtractionOptions::default()
            };
            let result = if selected.is_empty() {
                extract_archive(archive, target_dir, &options)
            } else {
                extract_selected_entries(archive, target_dir, selected, &options)
            };
            match result {
                Ok(report) if !report.errors.is_empty() => {
                    let errors = report
                        .errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ");
                    ArchiveOutcome {
                        result: Err(format!(
                            "Extraction of {} to {} failed: {errors}",
                            archive.display(),
                            target_dir.display()
                        )),
                        refresh_panels: true,
                    }
                }
                Ok(report) => {
                    let count =
                        report.extracted + report.symlinks_created + report.directories_created;
                    let mut message = format!(
                        "Extracted {count} entries from {} to {}.",
                        archive.display(),
                        target_dir.display()
                    );
                    if report.skipped > 0 {
                        message.push_str(&format!(" {} skipped.", report.skipped));
                    }
                    ArchiveOutcome {
                        result: Ok(message),
                        refresh_panels: true,
                    }
                }
                Err(error) => ArchiveOutcome {
                    result: Err(format!(
                        "Cannot extract {} to {}: {error}",
                        archive.display(),
                        target_dir.display()
                    )),
                    refresh_panels: false,
                },
            }
        }
        ArchiveRequest::Create {
            format,
            source_dir,
            archive_path,
            read_only,
        } => {
            let options = CreationOptions {
                read_only: *read_only,
                ..CreationOptions::default()
            };
            match create_archive(*format, source_dir, archive_path, &options) {
                Ok(report) => ArchiveOutcome {
                    result: Ok(format!(
                        "Created archive {} ({} entries).",
                        archive_path.display(),
                        report.added
                    )),
                    refresh_panels: true,
                },
                Err(error) => ArchiveOutcome {
                    result: Err(format!(
                        "Cannot create archive {}: {error}",
                        archive_path.display()
                    )),
                    refresh_panels: false,
                },
            }
        }
        ArchiveRequest::Add {
            archive_path,
            sources,
            read_only,
        } => {
            let options = AddOptions {
                read_only: *read_only,
                ..AddOptions::default()
            };
            match add_to_archive(archive_path, sources, &options) {
                Ok(report) => ArchiveOutcome {
                    result: Ok(format!(
                        "Added {} entries to {}.",
                        report.added,
                        archive_path.display()
                    )),
                    refresh_panels: true,
                },
                Err(error) => ArchiveOutcome {
                    result: Err(format!(
                        "Cannot add to archive {}: {error}",
                        archive_path.display()
                    )),
                    refresh_panels: false,
                },
            }
        }
        ArchiveRequest::Test { archive_path } => {
            match test_archive_integrity(archive_path, &IntegrityOptions::default()) {
                Ok(report) => ArchiveOutcome {
                    result: Ok(format!(
                        "Archive OK: {} ({} entries, {} bytes).",
                        archive_path.display(),
                        report.entries,
                        report.total_bytes
                    )),
                    refresh_panels: false,
                },
                Err(error) => ArchiveOutcome {
                    result: Err(format!(
                        "Archive integrity test failed for {}: {error}",
                        archive_path.display()
                    )),
                    refresh_panels: false,
                },
            }
        }
    };
    log_archive_request(request, &outcome);
    outcome
}

/// Records a completed archive request in the safe operation log.
///
/// Only operation kind, exact paths and the already safe result message are
/// logged; archive contents and passwords are never part of the entry.
fn log_archive_request(request: &ArchiveRequest, outcome: &ArchiveOutcome) {
    let (operation, paths) = match request {
        ArchiveRequest::Extract {
            archive,
            target_dir,
            ..
        } => (
            OperationKind::ArchiveExtract,
            vec![archive.clone(), target_dir.clone()],
        ),
        ArchiveRequest::Create {
            source_dir,
            archive_path,
            ..
        } => (
            OperationKind::ArchiveCreate,
            vec![source_dir.clone(), archive_path.clone()],
        ),
        ArchiveRequest::Add {
            archive_path,
            sources,
            ..
        } => {
            let mut paths = Vec::with_capacity(sources.len() + 1);
            paths.push(archive_path.clone());
            paths.extend(sources.iter().cloned());
            (OperationKind::ArchiveAdd, paths)
        }
        ArchiveRequest::Test { archive_path } => {
            (OperationKind::ArchiveTest, vec![archive_path.clone()])
        }
    };
    let (status, detail) = match &outcome.result {
        Ok(message) => (OperationStatus::Succeeded, message.as_str()),
        Err(message) if request.read_only_write() => (OperationStatus::Refused, message.as_str()),
        Err(message) => (OperationStatus::Failed, message.as_str()),
    };
    OperationLogEntry::new(operation, status, paths, Some(detail)).emit();
}

impl ArchiveRequest {
    /// True for a write request carrying the read-only mode flag.
    const fn read_only_write(&self) -> bool {
        matches!(
            self,
            Self::Extract {
                read_only: true,
                ..
            } | Self::Create {
                read_only: true,
                ..
            } | Self::Add {
                read_only: true,
                ..
            }
        )
    }
}

/// Starts a worker thread for one request and returns the result channel.
pub fn spawn_archive_request(request: ArchiveRequest) -> io::Result<Receiver<ArchiveOutcome>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-archive".to_owned())
        .spawn(move || {
            let outcome = execute_archive_request(&request);
            let _ = sender.send(outcome);
        })?;
    Ok(receiver)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use rcommander_archive::{ArchiveLimits, archive_entries, create_zip_archive};
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn background_extraction_reports_exact_paths_and_extracts_selected_entries() {
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("source");
        fs::create_dir_all(source.join("sub")).expect("source dirs");
        fs::write(source.join("top.txt"), b"top").expect("top");
        fs::write(source.join("sub/inner.txt"), b"inner").expect("inner");
        let archive = temp.path().join("sample.zip");
        create_zip_archive(&source, &archive, &CreationOptions::default()).expect("archive");

        let target = temp.path().join("out");
        let receiver = spawn_archive_request(ArchiveRequest::Extract {
            archive: archive.clone(),
            target_dir: target.clone(),
            selected: vec![PathBuf::from("sub/inner.txt")],
            read_only: false,
        })
        .expect("worker");
        let outcome = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("outcome");
        let message = outcome.result.expect("extraction succeeds");
        assert!(
            message.contains(&archive.display().to_string()),
            "{message}"
        );
        assert!(target.join("sub/inner.txt").is_file());
        assert!(!target.join("top.txt").exists());
    }

    #[test]
    fn read_only_requests_fail_with_clear_message() {
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("source");
        fs::create_dir_all(&source).expect("source dir");
        fs::write(source.join("a.txt"), b"a").expect("file");
        let archive = temp.path().join("out.zip");
        let outcome = execute_archive_request(&ArchiveRequest::Create {
            format: CreateFormat::Zip,
            source_dir: source,
            archive_path: archive.clone(),
            read_only: true,
        });
        let message = outcome.result.expect_err("read-only must fail");
        assert!(message.contains("read-only"), "{message}");
        assert!(
            message.contains(&archive.display().to_string()),
            "{message}"
        );
        assert!(!archive.exists());
    }

    #[derive(Clone)]
    struct CapturedLog(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for CapturedLog {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLog {
        type Writer = CapturedLog;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn read_only_extract_create_and_add_are_refused_without_writing_and_log_safely() {
        let _log_guard = crate::lock_log_capture();
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("source");
        fs::create_dir_all(&source).expect("source dir");
        fs::write(source.join("secret.txt"), b"TOP_SECRET_BODY").expect("source file");
        let archive = temp.path().join("existing.zip");
        create_zip_archive(&source, &archive, &CreationOptions::default()).expect("archive");
        let original_archive = fs::read(&archive).expect("original archive bytes");

        let target = temp.path().join("out");
        let new_archive = temp.path().join("new.zip");
        let extra = temp.path().join("extra-secret.txt");
        fs::write(&extra, b"EXTRA_SECRET_BODY").expect("extra");

        let buffer = CapturedLog(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_ansi(false)
            .without_time()
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let extract = execute_archive_request(&ArchiveRequest::Extract {
                archive: archive.clone(),
                target_dir: target.clone(),
                selected: Vec::new(),
                read_only: true,
            });
            let message = extract.result.expect_err("read-only extraction");
            assert!(message.contains("read-only"), "{message}");
            assert!(
                message.contains(&archive.display().to_string())
                    && message.contains(&target.display().to_string()),
                "{message}"
            );

            let create = execute_archive_request(&ArchiveRequest::Create {
                format: CreateFormat::Zip,
                source_dir: source.clone(),
                archive_path: new_archive.clone(),
                read_only: true,
            });
            let message = create.result.expect_err("read-only creation");
            assert!(message.contains("read-only"), "{message}");
            assert!(
                message.contains(&new_archive.display().to_string()),
                "{message}"
            );

            let add = execute_archive_request(&ArchiveRequest::Add {
                archive_path: archive.clone(),
                sources: vec![extra.clone()],
                read_only: true,
            });
            let message = add.result.expect_err("read-only add");
            assert!(message.contains("read-only"), "{message}");
            assert!(
                message.contains(&archive.display().to_string()),
                "{message}"
            );

            let tested = execute_archive_request(&ArchiveRequest::Test {
                archive_path: archive.clone(),
            });
            assert!(tested.result.is_ok(), "{:?}", tested.result);

            let broken = temp.path().join("broken.zip");
            fs::write(&broken, b"not an archive").expect("broken archive");
            let failed = execute_archive_request(&ArchiveRequest::Test {
                archive_path: broken.clone(),
            });
            let message = failed.result.expect_err("broken archive fails");
            assert!(message.contains(&broken.display().to_string()), "{message}");
        });

        assert!(!target.exists());
        assert!(!new_archive.exists());
        assert_eq!(
            fs::read(&archive).expect("unchanged archive"),
            original_archive
        );

        let logged =
            String::from_utf8(buffer.0.lock().expect("log lock").clone()).expect("utf8 log");
        for operation in ["archive_extract", "archive_create", "archive_add"] {
            assert!(
                logged.contains(&format!("operation=\"{operation}\"")),
                "missing {operation} in log: {logged}"
            );
        }
        assert_eq!(
            logged.matches("status=\"refused\"").count(),
            3,
            "read-only archive writes must log as refused: {logged}"
        );
        assert_eq!(
            logged.matches("status=\"succeeded\"").count(),
            1,
            "successful integrity test must log as succeeded: {logged}"
        );
        assert_eq!(
            logged.matches("status=\"failed\"").count(),
            1,
            "failed integrity test must log as failed: {logged}"
        );
        assert_eq!(
            logged.matches("operation=\"archive_test\"").count(),
            2,
            "both integrity tests must be logged: {logged}"
        );
        assert!(
            logged.contains(&archive.display().to_string()),
            "archive path missing from log: {logged}"
        );
        assert!(
            logged.contains(&new_archive.display().to_string()),
            "create path missing from log: {logged}"
        );
        for secret in ["TOP_SECRET_BODY", "EXTRA_SECRET_BODY"] {
            assert!(!logged.contains(secret), "log leaked {secret}: {logged}");
        }
    }

    #[test]
    fn integrity_failure_reports_the_archive_path() {
        let temp = TempDir::new().expect("tempdir");
        let archive = temp.path().join("broken.zip");
        fs::write(&archive, b"not an archive").expect("broken file");
        let outcome = execute_archive_request(&ArchiveRequest::Test {
            archive_path: archive.clone(),
        });
        let message = outcome.result.expect_err("broken archive must fail");
        assert!(
            message.contains(&archive.display().to_string()),
            "{message}"
        );
    }

    #[test]
    fn create_add_and_integrity_round_trip_in_background() {
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("source");
        fs::create_dir_all(&source).expect("source dir");
        fs::write(source.join("one.txt"), b"one").expect("one");
        let archive = temp.path().join("out.zip");

        let created = execute_archive_request(&ArchiveRequest::Create {
            format: CreateFormat::Zip,
            source_dir: source,
            archive_path: archive.clone(),
            read_only: false,
        });
        assert!(created.result.is_ok(), "{:?}", created.result);

        let extra = temp.path().join("extra.txt");
        fs::write(&extra, b"extra").expect("extra");
        let added = execute_archive_request(&ArchiveRequest::Add {
            archive_path: archive.clone(),
            sources: vec![extra],
            read_only: false,
        });
        assert!(added.result.is_ok(), "{:?}", added.result);
        let entries = archive_entries(
            &archive,
            rcommander_archive::ArchiveFormat::Zip,
            &ArchiveLimits::default(),
        )
        .expect("entries");
        assert!(
            entries
                .iter()
                .any(|entry| entry.relative_path == Path::new("extra.txt"))
        );

        let tested = execute_archive_request(&ArchiveRequest::Test {
            archive_path: archive.clone(),
        });
        let message = tested.result.expect("valid archive");
        assert!(message.contains("Archive OK"), "{message}");
    }
}
