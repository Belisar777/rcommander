//! Background search, analysis and comparison execution (features 073–084,
//! 086–089, 140, 180–181, 192–194).
//!
//! Requests are plain data built by the dialog and run in a worker thread, so
//! the terminal event loop keeps handling input while a large tree is being
//! scanned. Results are delivered through a standard channel and rendered in
//! the virtual panel.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use rcommander_search::{
    ExternalTools, SearchError, SearchOptions, analyze_space, compare_directories, compare_files,
    directory_usage, disk_space, find_duplicates, find_empty_directories, find_largest_files,
    format_bytes, search_with_tools,
};

use crate::virtual_panel::ResultEntry;

/// Request for one background metadata or search task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchRequest {
    /// Name, mask, content, regex, size, date or extension search.
    Search {
        /// Dialog mode label used as the result title.
        title: String,
        /// Validated internal query options.
        options: Box<SearchOptions>,
        /// Optional external tools selected by configuration.
        tools: ExternalTools,
    },
    /// Duplicate regular files by exact content.
    Duplicates {
        /// Root directory.
        root: PathBuf,
        /// Whether subdirectories are scanned.
        recursive: bool,
        /// Whether hidden entries are included.
        include_hidden: bool,
    },
    /// Empty directories.
    EmptyDirectories {
        /// Root directory.
        root: PathBuf,
    },
    /// Largest regular files.
    LargestFiles {
        /// Root directory.
        root: PathBuf,
        /// Whether subdirectories are scanned.
        recursive: bool,
        /// Whether hidden entries are included.
        include_hidden: bool,
        /// Number of rows returned.
        limit: usize,
    },
    /// Recursive disk usage of a path.
    DiskUsage {
        /// Directory to measure.
        path: PathBuf,
    },
    /// Filesystem capacity and free space.
    FreeSpace {
        /// Path on the filesystem.
        path: PathBuf,
    },
    /// Space analysis by extension and largest files.
    SpaceAnalysis {
        /// Root directory.
        root: PathBuf,
        /// Whether subdirectories are scanned.
        recursive: bool,
        /// Whether hidden entries are included.
        include_hidden: bool,
        /// Number of largest files returned.
        limit: usize,
    },
    /// Comparison of two directories.
    CompareDirectories {
        /// Left root.
        left: PathBuf,
        /// Right root.
        right: PathBuf,
        /// Whether subdirectories are compared.
        recursive: bool,
        /// Whether hidden entries are included.
        include_hidden: bool,
    },
    /// Comparison of two regular files.
    CompareFiles {
        /// Left file.
        left: PathBuf,
        /// Right file.
        right: PathBuf,
    },
}

/// Completed background task delivered to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOutcome {
    /// Title shown in the virtual panel.
    pub title: String,
    /// Result rows.
    pub entries: Vec<ResultEntry>,
    /// Human-readable summary shown in the header.
    pub summary: String,
    /// Errors for entries or paths that could not be inspected.
    pub errors: Vec<String>,
}

impl SearchOutcome {
    fn failure(title: impl Into<String>, error: &SearchError) -> Self {
        Self {
            title: title.into(),
            entries: Vec::new(),
            summary: "Task failed.".to_owned(),
            errors: vec![error.to_string()],
        }
    }
}

/// Runs a request in a dedicated worker thread and returns the result channel.
///
/// Dropping the receiver lets the worker finish its current call and then
/// stop quietly at the next send.
pub fn spawn_search(request: SearchRequest) -> io::Result<Receiver<SearchOutcome>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("rcommander-search".to_owned())
        .spawn(move || {
            let outcome = execute_search(&request);
            let _ = sender.send(outcome);
        })?;
    Ok(receiver)
}

/// Executes a request synchronously (used by the worker and direct tests).
#[must_use]
pub fn execute_search(request: &SearchRequest) -> SearchOutcome {
    match request {
        SearchRequest::Search {
            title,
            options,
            tools,
        } => run_search(title, options, tools),
        SearchRequest::Duplicates {
            root,
            recursive,
            include_hidden,
        } => match find_duplicates(root, *recursive, *include_hidden) {
            Ok(report) => {
                let mut entries = Vec::new();
                for (group_index, group) in report.groups.iter().enumerate() {
                    for file in &group.files {
                        entries.push(ResultEntry::new(
                            file.clone(),
                            file.display().to_string(),
                            format!(
                                "duplicate group {} · {}",
                                group_index + 1,
                                format_bytes(group.size)
                            ),
                        ));
                    }
                }
                SearchOutcome {
                    title: "Duplicates".to_owned(),
                    entries,
                    summary: format!(
                        "{} duplicate file(s) in {} group(s)",
                        report.duplicate_file_count(),
                        report.groups.len()
                    ),
                    errors: report.errors.iter().map(ToString::to_string).collect(),
                }
            }
            Err(error) => SearchOutcome::failure("Duplicates", &error),
        },
        SearchRequest::EmptyDirectories { root } => match find_empty_directories(root) {
            Ok(report) => SearchOutcome {
                title: "Empty directories".to_owned(),
                entries: report
                    .directories
                    .iter()
                    .map(|directory| {
                        ResultEntry::new(
                            directory.clone(),
                            directory.display().to_string(),
                            "empty directory",
                        )
                        .with_directory(true)
                    })
                    .collect(),
                summary: format!("{} empty director(ies)", report.directories.len()),
                errors: report.errors.iter().map(ToString::to_string).collect(),
            },
            Err(error) => SearchOutcome::failure("Empty directories", &error),
        },
        SearchRequest::LargestFiles {
            root,
            recursive,
            include_hidden,
            limit,
        } => match find_largest_files(root, *recursive, *include_hidden, *limit) {
            Ok(report) => SearchOutcome {
                title: "Largest files".to_owned(),
                entries: report
                    .files
                    .iter()
                    .map(|file| {
                        ResultEntry::new(
                            file.path.clone(),
                            file.path.display().to_string(),
                            format_bytes(file.metadata.size),
                        )
                    })
                    .collect(),
                summary: format!(
                    "{} file(s){}",
                    report.files.len(),
                    if report.truncated { " (truncated)" } else { "" }
                ),
                errors: report.errors.iter().map(ToString::to_string).collect(),
            },
            Err(error) => SearchOutcome::failure("Largest files", &error),
        },
        SearchRequest::DiskUsage { path } => match directory_usage(path) {
            Ok(usage) => SearchOutcome {
                title: "Disk usage".to_owned(),
                entries: vec![
                    ResultEntry::new(
                        path.clone(),
                        path.display().to_string(),
                        format!(
                            "{} · {} file(s) · {} director(ies)",
                            format_bytes(usage.total_bytes),
                            usage.file_count,
                            usage.directory_count
                        ),
                    )
                    .with_directory(true),
                ],
                summary: format!("Total {}", format_bytes(usage.total_bytes)),
                errors: usage.errors.iter().map(ToString::to_string).collect(),
            },
            Err(error) => SearchOutcome::failure("Disk usage", &error),
        },
        SearchRequest::FreeSpace { path } => match disk_space(path) {
            Ok(space) => {
                let detail = format!(
                    "free {} · available {} · total {}",
                    format_bytes(space.free_bytes),
                    format_bytes(space.available_bytes),
                    format_bytes(space.total_bytes)
                );
                SearchOutcome {
                    title: "Free space".to_owned(),
                    entries: vec![ResultEntry::new(
                        path.clone(),
                        path.display().to_string(),
                        detail.clone(),
                    )],
                    summary: detail,
                    errors: Vec::new(),
                }
            }
            Err(error) => SearchOutcome::failure("Free space", &error),
        },
        SearchRequest::SpaceAnalysis {
            root,
            recursive,
            include_hidden,
            limit,
        } => match analyze_space(root, *recursive, *include_hidden, *limit) {
            Ok(analysis) => {
                let mut detail = format!(
                    "{} across {} file(s) in {} director(ies)",
                    format_bytes(analysis.total_bytes),
                    analysis.file_count,
                    analysis.directory_count
                );
                if let Some(top) = analysis.extensions.first() {
                    let label = top.extension.as_deref().unwrap_or("(none)");
                    detail.push_str(&format!(
                        " · top .{} {}",
                        label,
                        format_bytes(top.total_bytes)
                    ));
                }
                SearchOutcome {
                    title: "Space analysis".to_owned(),
                    entries: analysis
                        .largest_files
                        .iter()
                        .map(|file| {
                            ResultEntry::new(
                                file.path.clone(),
                                file.path.display().to_string(),
                                format_bytes(file.metadata.size),
                            )
                        })
                        .collect(),
                    summary: detail,
                    errors: analysis.errors.iter().map(ToString::to_string).collect(),
                }
            }
            Err(error) => SearchOutcome::failure("Space analysis", &error),
        },
        SearchRequest::CompareDirectories {
            left,
            right,
            recursive,
            include_hidden,
        } => match compare_directories(left, right, *recursive, *include_hidden) {
            Ok(comparison) => SearchOutcome {
                title: "Compare directories".to_owned(),
                entries: comparison
                    .differences
                    .iter()
                    .map(|difference| {
                        let path = difference
                            .left
                            .clone()
                            .or_else(|| difference.right.clone())
                            .unwrap_or_else(|| left.join(&difference.relative_path));
                        let mut detail = format!("{} ({:?})", difference.detail, difference.kind);
                        if let Some(left_path) = &difference.left {
                            detail.push_str(&format!(" · left {}", left_path.display()));
                        }
                        if let Some(right_path) = &difference.right {
                            detail.push_str(&format!(" · right {}", right_path.display()));
                        }
                        ResultEntry::new(
                            path,
                            difference.relative_path.display().to_string(),
                            detail,
                        )
                    })
                    .collect(),
                summary: format!("{} difference(s)", comparison.differences.len()),
                errors: comparison.errors.iter().map(ToString::to_string).collect(),
            },
            Err(error) => SearchOutcome::failure("Compare directories", &error),
        },
        SearchRequest::CompareFiles { left, right } => match compare_files(left, right) {
            Ok(comparison) => {
                if comparison.equal {
                    SearchOutcome {
                        title: "Compare files".to_owned(),
                        entries: vec![ResultEntry::new(
                            right.clone(),
                            "Files are identical".to_owned(),
                            format!("{} ↔ {}", left.display(), right.display()),
                        )],
                        summary: "Files are identical".to_owned(),
                        errors: Vec::new(),
                    }
                } else {
                    let mut entries: Vec<ResultEntry> = comparison
                        .output
                        .lines()
                        .take(500)
                        .map(|line| ResultEntry::new(right.clone(), line.to_owned(), ""))
                        .collect();
                    if entries.is_empty() {
                        entries.push(ResultEntry::new(
                            right.clone(),
                            "Files differ".to_owned(),
                            format!("{} ↔ {}", left.display(), right.display()),
                        ));
                    }
                    SearchOutcome {
                        title: "Compare files".to_owned(),
                        entries,
                        summary: "Files differ".to_owned(),
                        errors: Vec::new(),
                    }
                }
            }
            Err(error) => SearchOutcome::failure("Compare files", &error),
        },
    }
}

fn run_search(title: &str, options: &SearchOptions, tools: &ExternalTools) -> SearchOutcome {
    match search_with_tools(options, tools) {
        Ok(report) => {
            let entries: Vec<ResultEntry> = report
                .results
                .iter()
                .map(|result| {
                    let label = if result.relative_path.as_os_str().is_empty() {
                        result.path.display().to_string()
                    } else {
                        result.relative_path.display().to_string()
                    };
                    let detail = match &result.content_match {
                        Some(found) => format!("line {}: {}", found.line, found.snippet),
                        None => format!(
                            "{:?} · {}",
                            result.metadata.kind,
                            format_bytes(result.metadata.size)
                        ),
                    };
                    ResultEntry::new(result.path.clone(), label, detail).with_directory(
                        result.metadata.kind == rcommander_core::FileKind::Directory,
                    )
                })
                .collect();
            let mut summary = format!("{} result(s)", entries.len());
            if report.truncated {
                summary.push_str(" (truncated)");
            }
            if report.skipped_binary > 0 {
                summary.push_str(&format!(" · {} binary skipped", report.skipped_binary));
            }
            SearchOutcome {
                title: title.to_owned(),
                entries,
                summary,
                errors: report.errors.iter().map(ToString::to_string).collect(),
            }
        }
        Err(error) => SearchOutcome::failure(title, &error),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use rcommander_search::{RegexTarget, SearchQuery};

    fn options(root: &std::path::Path, query: SearchQuery) -> SearchOptions {
        SearchOptions::new(root).recursive(true).query(query)
    }

    #[test]
    fn worker_runs_search_through_channel_and_returns_results() {
        let temp = TempDir::new().expect("tempdir");
        let alpha = temp.path().join("alpha.txt");
        fs::write(&alpha, b"hello").expect("write");
        fs::write(temp.path().join("beta.bin"), b"other").expect("write");

        let request = SearchRequest::Search {
            title: "Name".to_owned(),
            options: Box::new(options(temp.path(), SearchQuery::new().with_name("alpha"))),
            tools: ExternalTools::default(),
        };
        let receiver = spawn_search(request).expect("spawn search");
        let outcome = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("result via channel");
        assert_eq!(outcome.title, "Name");
        assert_eq!(outcome.entries.len(), 1);
        assert_eq!(outcome.entries[0].path, alpha);
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout)
        ));
    }

    #[test]
    fn search_outcome_reports_content_matches_and_errors() {
        let temp = TempDir::new().expect("tempdir");
        let file = temp.path().join("note.txt");
        fs::write(&file, b"first\nfind me\n").expect("write");
        let outcome = execute_search(&SearchRequest::Search {
            title: "Content".to_owned(),
            options: Box::new(options(
                temp.path(),
                SearchQuery::new().with_content("FIND"),
            )),
            tools: ExternalTools::default(),
        });
        assert_eq!(outcome.entries.len(), 1);
        assert!(outcome.entries[0].detail.contains("line 2"));
        assert!(outcome.entries[0].detail.contains("find me"));

        let invalid = execute_search(&SearchRequest::Search {
            title: "Regex".to_owned(),
            options: Box::new(options(
                temp.path(),
                SearchQuery::new().with_regex("[", RegexTarget::Name),
            )),
            tools: ExternalTools::default(),
        });
        assert!(invalid.entries.is_empty());
        assert_eq!(invalid.errors.len(), 1);
        assert!(invalid.errors[0].contains("invalid pattern"));
    }

    #[test]
    fn analysis_and_comparison_requests_produce_rows() {
        let left = TempDir::new().expect("left");
        let right = TempDir::new().expect("right");
        fs::write(left.path().join("same.txt"), b"same").expect("write");
        fs::write(right.path().join("same.txt"), b"same").expect("write");
        fs::write(left.path().join("big.bin"), vec![1_u8; 100]).expect("write");
        fs::write(right.path().join("big.bin"), vec![2_u8; 100]).expect("write");
        fs::write(left.path().join("dup-a.txt"), b"duplicate").expect("write");
        fs::write(left.path().join("dup-b.txt"), b"duplicate").expect("write");
        fs::create_dir(left.path().join("empty")).expect("empty dir");

        let compare = execute_search(&SearchRequest::CompareDirectories {
            left: left.path().to_path_buf(),
            right: right.path().to_path_buf(),
            recursive: true,
            include_hidden: false,
        });
        assert_eq!(compare.entries.len(), 4);
        let big = compare
            .entries
            .iter()
            .find(|entry| entry.label == "big.bin")
            .expect("big.bin differs");
        assert!(big.detail.contains("content"));

        let duplicates = execute_search(&SearchRequest::Duplicates {
            root: left.path().to_path_buf(),
            recursive: true,
            include_hidden: false,
        });
        assert_eq!(duplicates.entries.len(), 2);
        assert!(duplicates.summary.contains("1 group"));

        let empty = execute_search(&SearchRequest::EmptyDirectories {
            root: left.path().to_path_buf(),
        });
        assert_eq!(empty.entries.len(), 1);
        assert!(empty.entries[0].label.ends_with("empty"));

        let largest = execute_search(&SearchRequest::LargestFiles {
            root: left.path().to_path_buf(),
            recursive: true,
            include_hidden: false,
            limit: 1,
        });
        assert_eq!(largest.entries.len(), 1);
        assert!(largest.entries[0].detail.contains("100 B"));

        let usage = execute_search(&SearchRequest::DiskUsage {
            path: left.path().to_path_buf(),
        });
        assert_eq!(usage.entries.len(), 1);
        assert!(usage.summary.contains("Total"));

        let free = execute_search(&SearchRequest::FreeSpace {
            path: left.path().to_path_buf(),
        });
        assert_eq!(free.entries.len(), 1);
        assert!(free.summary.contains("free"));

        let analysis = execute_search(&SearchRequest::SpaceAnalysis {
            root: left.path().to_path_buf(),
            recursive: true,
            include_hidden: false,
            limit: 2,
        });
        assert_eq!(analysis.entries.len(), 2);
        assert!(analysis.summary.contains("top"));
    }

    #[test]
    fn compare_files_returns_lines_and_reports_missing_paths() {
        let temp = TempDir::new().expect("tempdir");
        let left = temp.path().join("a.txt");
        let right = temp.path().join("b.txt");
        fs::write(&left, b"one\ntwo\n").expect("write");
        fs::write(&right, b"one\nthree\n").expect("write");

        let text = execute_search(&SearchRequest::CompareFiles {
            left: left.clone(),
            right: right.clone(),
        });
        assert_eq!(text.summary, "Files differ");
        assert!(
            text.entries
                .iter()
                .any(|entry| entry.label.contains("three"))
        );

        let same = execute_search(&SearchRequest::CompareFiles {
            left: left.clone(),
            right: left.clone(),
        });
        assert_eq!(same.entries[0].label, "Files are identical");

        let missing = temp.path().join("missing");
        let failed = execute_search(&SearchRequest::CompareFiles {
            left: missing.clone(),
            right,
        });
        assert!(failed.entries.is_empty());
        assert!(failed.errors[0].contains(&missing.display().to_string()));
    }
}
