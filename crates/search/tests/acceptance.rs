//! End-to-end acceptance scenarios for stage 4 search and metadata features.
//!
//! All filesystem data lives in `tempfile::TempDir`; nothing touches real
//! user directories or external tools.

use std::fs;
use std::time::Duration;

use tempfile::TempDir;

use rcommander_search::{
    ExternalTools, PreviewOptions, RegexTarget, SearchOptions, SearchQuery, analyze_space,
    compare_directories, compare_files, directory_usage, disk_space, find_duplicates,
    find_empty_directories, find_largest_files, preview_path, search, spawn_directory_sizes,
};

fn workspace() -> TempDir {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path();
    fs::create_dir(root.join("sub")).expect("sub");
    fs::create_dir(root.join("empty")).expect("empty");
    fs::create_dir(root.join("sub/empty-nested")).expect("nested empty");
    fs::write(root.join("alpha.txt"), b"hello alpha\nneedle line\n").expect("alpha");
    fs::write(root.join("sub/beta.txt"), b"hello alpha\nneedle line\n").expect("beta");
    fs::write(root.join("sub/gamma.rs"), b"fn main() {}\n").expect("gamma");
    fs::write(root.join(".hidden.txt"), b"hidden").expect("hidden");
    fs::write(root.join("binary.dat"), b"\0\0binary payload").expect("binary");
    temp
}

#[test]
fn search_duplicates_empty_directories_and_largest_files_cover_the_stage() {
    let temp = workspace();
    let root = temp.path();

    let report = search(
        &SearchOptions::new(root)
            .recursive(true)
            .query(SearchQuery::new().with_content("NEEDLE")),
    )
    .expect("content search");
    assert_eq!(report.results.len(), 2);
    assert!(report.results.iter().all(|result| {
        result
            .content_match
            .as_ref()
            .is_some_and(|content| content.line == 2)
    }));

    let regex = search(
        &SearchOptions::new(root)
            .recursive(true)
            .include_hidden(true)
            .query(SearchQuery::new().with_regex(r"^\.hidden\.txt$", RegexTarget::Name)),
    )
    .expect("regex search");
    assert_eq!(regex.results.len(), 1);
    assert_eq!(regex.results[0].path, root.join(".hidden.txt"));

    let invalid = search(
        &SearchOptions::new(root).query(SearchQuery::new().with_regex("[", RegexTarget::Name)),
    )
    .expect_err("invalid regex must be rejected");
    assert!(invalid.to_string().contains("invalid pattern"));

    let limited = search(
        &SearchOptions::new(root)
            .recursive(true)
            .max_results(Some(1))
            .query(SearchQuery::new().with_extension("txt")),
    )
    .expect("limited search");
    assert_eq!(limited.results.len(), 1);
    assert!(limited.truncated);

    let duplicates = find_duplicates(root, true, false).expect("duplicates");
    assert_eq!(duplicates.groups.len(), 1);
    assert_eq!(duplicates.groups[0].files.len(), 2);

    let empty = find_empty_directories(root).expect("empty dirs");
    assert_eq!(empty.directories.len(), 2);
    assert!(empty.directories.iter().any(|path| path.ends_with("empty")));
    assert!(
        empty
            .directories
            .iter()
            .any(|path| path.ends_with("empty-nested"))
    );

    let largest = find_largest_files(root, true, false, 2).expect("largest");
    assert_eq!(largest.files.len(), 2);
    assert_eq!(largest.files[0].name, "alpha.txt");
    assert!(find_largest_files(root, true, false, 0).is_err());
}

#[test]
fn comparison_space_and_previews_report_exact_paths_and_bound_work() {
    let left = workspace();
    let right = TempDir::new().expect("right");
    for relative in [
        "alpha.txt",
        "sub/beta.txt",
        "sub/gamma.rs",
        "binary.dat",
    ] {
        let source = left.path().join(relative);
        let target = right.path().join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::copy(source, target).expect("copy");
    }
    fs::write(right.path().join("alpha.txt"), b"HELLO ALPHA\nneedle line\n")
        .expect("change");

    let comparison = compare_directories(left.path(), right.path(), true, false)
        .expect("directory comparison");
    assert!(comparison.errors.is_empty(), "{:?}", comparison.errors);
    let alpha = comparison
        .differences
        .iter()
        .find(|difference| difference.relative_path.ends_with("alpha.txt"))
        .expect("alpha differs");
    assert_eq!(alpha.detail, "content");
    assert!(!comparison.is_equal());

    let file_comparison = compare_files(
        &left.path().join("alpha.txt"),
        &right.path().join("alpha.txt"),
    )
    .expect("file comparison");
    assert!(!file_comparison.equal);
    let missing = left.path().join("missing.txt");
    let error = compare_files(&missing, &right.path().join("alpha.txt"))
        .expect_err("missing file");
    assert!(error.to_string().contains(&missing.display().to_string()));

    let usage = directory_usage(left.path()).expect("usage");
    let expected_bytes: u64 = [
        "alpha.txt",
        "sub/beta.txt",
        "sub/gamma.rs",
        ".hidden.txt",
        "binary.dat",
    ]
    .iter()
    .map(|relative| {
        fs::metadata(left.path().join(relative))
            .expect("metadata")
            .len()
    })
    .sum();
    assert_eq!(usage.total_bytes, expected_bytes);
    assert_eq!(usage.file_count, 5);
    assert_eq!(usage.directory_count, 3);

    let space = disk_space(left.path()).expect("disk space");
    assert!(space.total_bytes >= space.free_bytes);
    assert!(space.free_bytes >= space.available_bytes);

    let analysis = analyze_space(left.path(), true, false, 2).expect("space analysis");
    let hidden_bytes = fs::metadata(left.path().join(".hidden.txt"))
        .expect("hidden metadata")
        .len();
    assert_eq!(analysis.total_bytes, usage.total_bytes - hidden_bytes);
    assert_eq!(analysis.largest_files.len(), 2);
    assert!(
        analysis
            .extensions
            .iter()
            .any(|entry| entry.extension.as_deref() == Some("txt") && entry.file_count == 2)
    );

    let text = preview_path(
        &left.path().join("alpha.txt"),
        &PreviewOptions {
            max_bytes: 5,
            max_lines: 20,
        },
    )
    .expect("bounded text preview");
    assert!(text.truncated);
    assert!(text.content.contains("hello"));
    assert!(!text.content.contains("needle"));

    let binary = preview_path(
        &left.path().join("binary.dat"),
        &PreviewOptions::default(),
    )
    .expect("binary metadata");
    assert_eq!(binary.kind, rcommander_search::PreviewKind::Binary);
    assert!(binary.content.contains("Binary file"));
    assert!(!binary.content.contains("binary payload"));

    let directory = preview_path(left.path(), &PreviewOptions::default()).expect("dir preview");
    assert_eq!(directory.kind, rcommander_search::PreviewKind::Directory);
    assert!(directory.content.contains("Entries:"));

    let missing_preview = preview_path(&missing, &PreviewOptions::default())
        .expect_err("missing preview");
    assert!(
        missing_preview
            .to_string()
            .contains(&missing.display().to_string())
    );
}

#[test]
fn directory_size_worker_and_optional_tools_fail_honestly() {
    let temp = workspace();
    let receiver = spawn_directory_sizes(vec![temp.path().to_path_buf()]).expect("spawn worker");
    let expected_bytes: u64 = [
        "alpha.txt",
        "sub/beta.txt",
        "sub/gamma.rs",
        ".hidden.txt",
        "binary.dat",
    ]
    .iter()
    .map(|relative| {
        fs::metadata(temp.path().join(relative))
            .expect("metadata")
            .len()
    })
    .sum();
    let update = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("directory size update");
    let usage = update.result.expect("usage result");
    assert_eq!(usage.total_bytes, expected_bytes);

    let report = rcommander_search::search_with_tools(
        &SearchOptions::new(temp.path())
            .recursive(true)
            .query(SearchQuery::new().with_content("needle")),
        &ExternalTools::with_ripgrep("definitely-missing-ripgrep"),
    );
    // The temporary environment may not have rg; an enabled missing tool must
    // produce an explicit error rather than silently switching engines.
    let error = report.expect_err("missing configured tool must be reported");
    assert!(
        error.to_string().contains("definitely-missing-ripgrep"),
        "error: {error}"
    );
}
