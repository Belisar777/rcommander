//! End-to-end acceptance scenarios for stage 4 TUI state and workers.

use std::fs;
use std::path::Path;
use std::time::Duration;

use ratatui::layout::Rect;
use rcommander_config::{Action, Config, SavedFilterMode};
use rcommander_search::{ExternalTools, SearchOptions, SearchQuery, spawn_directory_sizes};
use rcommander_tui::{
    App, PanelEntry, PanelId, SearchDialog, SearchInput, SearchMode, SearchOutcome, SearchRequest,
    ShellOptions, VirtualPanelInput, execute_search, spawn_search,
};
use tempfile::TempDir;

fn setup_app(root: &Path) -> App {
    let mut app = App::new();
    app.start_both(root);
    let _ = app.take_listing_requests();
    app.set_viewport(Rect::new(0, 0, 100, 30));
    app
}

fn entry_for(name: &str, path: &Path) -> PanelEntry {
    let mut entry = PanelEntry::new(name, rcommander_tui::EntryKind::Regular);
    entry.path = path.to_path_buf();
    entry
}

#[test]
fn search_dialog_worker_outcome_virtual_panel_and_revelation_work_together() {
    let temp = TempDir::new().expect("tempdir");
    let alpha = temp.path().join("alpha.txt");
    let beta = temp.path().join("beta.txt");
    fs::write(&alpha, b"alpha needle").expect("alpha");
    fs::write(&beta, b"beta needle").expect("beta");
    let mut app = setup_app(temp.path());
    app.panel_mut(PanelId::Left).set_entries(vec![
        entry_for("alpha.txt", &alpha),
        entry_for("beta.txt", &beta),
    ]);

    let mut dialog = SearchDialog::new();
    for character in "alpha".chars() {
        dialog.handle_input(SearchInput::Char(character));
    }
    let tools = ExternalTools::default();
    let request = dialog
        .build_request(temp.path(), None, &tools)
        .expect("request");
    assert!(matches!(request, SearchRequest::Search { .. }));

    let receiver = spawn_search(request).expect("spawn search");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("search outcome");
    assert_eq!(outcome.entries.len(), 1);
    assert_eq!(outcome.entries[0].path, alpha);

    app.apply_search_outcome(outcome);
    assert!(app.virtual_panel_open());
    app.handle_virtual_panel_input(VirtualPanelInput::Down);
    assert_eq!(app.virtual_panel().map(|panel| panel.cursor()), Some(0));
    app.handle_virtual_panel_input(VirtualPanelInput::Open);
    assert!(!app.virtual_panel_open());
    assert_eq!(
        app.panel(PanelId::Left)
            .current_entry(true)
            .map(|entry| entry.path.clone()),
        Some(alpha)
    );
}

#[test]
fn quick_preview_and_saved_filters_keep_data_and_state_safe() {
    let temp = TempDir::new().expect("tempdir");
    let note = temp.path().join("note.txt");
    fs::write(&note, b"preview body\ntext").expect("note");
    let mut app = setup_app(temp.path());
    app.panel_mut(PanelId::Left)
        .set_entries(vec![entry_for("note.txt", &note)]);

    app.handle_action(Action::QuickPreview);
    let preview = app.quick_preview().expect("preview");
    assert_eq!(preview.target_panel, PanelId::Right);
    assert!(
        preview
            .preview
            .as_ref()
            .is_ok_and(|data| data.content.contains("preview body"))
    );
    app.handle_action(Action::Cancel);
    assert!(!app.quick_preview_open());
    assert!(!app.is_quitting());

    let mut config = Config::default();
    config.search.ripgrep = Some("rg".to_owned());
    let mut app = App::with_options(ShellOptions {
        config,
        ..ShellOptions::default()
    });
    let serialized = app.config().to_toml_string().expect("serialize config");
    let parsed = Config::from_toml_str(&serialized).expect("parse config");
    assert_eq!(parsed.search.ripgrep.as_deref(), Some("rg"));
    assert!(parsed.search.saved_filters.is_empty());

    app.handle_action(Action::Search);
    for character in "notes".chars() {
        app.handle_search_input(SearchInput::Char(character));
    }
    for _ in 0..3 {
        app.handle_search_input(SearchInput::NextField);
    }
    for character in "Docs".chars() {
        app.handle_search_input(SearchInput::Char(character));
    }
    app.handle_search_input(SearchInput::Save);
    let saved = app
        .config()
        .search
        .saved_filters
        .iter()
        .find(|filter| filter.name == "Docs")
        .expect("saved filter");
    assert_eq!(saved.mode, SavedFilterMode::Name);
    assert_eq!(saved.query, "notes");
}

#[test]
fn directory_sizes_and_search_metadata_requests_are_applied_without_blocking() {
    let temp = TempDir::new().expect("tempdir");
    let sub = temp.path().join("sub");
    fs::create_dir(&sub).expect("sub");
    fs::write(sub.join("data.bin"), vec![7_u8; 123]).expect("data");
    let mut sub_entry = PanelEntry::new("sub", rcommander_tui::EntryKind::Directory);
    sub_entry.path = sub.clone();
    let mut app = setup_app(temp.path());
    app.panel_mut(PanelId::Left).set_entries(vec![sub_entry]);

    let receiver = spawn_directory_sizes(vec![sub.clone()]).expect("size worker");
    let update = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("size update");
    assert_eq!(update.result.expect("usage").total_bytes, 123);
    assert!(app.apply_directory_size(&sub, 123));
    assert_eq!(app.panel(PanelId::Left).entries()[0].size, Some(123));

    let request = SearchRequest::Search {
        title: "Content".to_owned(),
        options: Box::new(
            SearchOptions::new(temp.path())
                .recursive(true)
                .query(SearchQuery::new().with_content("needle")),
        ),
        tools: ExternalTools::default(),
    };
    let outcome = execute_search(&request);
    assert!(outcome.entries.is_empty());
    app.apply_search_outcome(SearchOutcome {
        title: "Compare directories".to_owned(),
        entries: Vec::new(),
        summary: "0 difference(s)".to_owned(),
        errors: vec![format!("I/O error at {}", sub.display())],
    });
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains(&sub.display().to_string()))
    );
}

#[test]
fn all_dialog_modes_are_reachable_without_function_keys() {
    let mut dialog = SearchDialog::new();
    let mut seen = vec![dialog.mode()];
    for _ in 1..SearchMode::ALL.len() {
        dialog.handle_input(SearchInput::NextMode);
        seen.push(dialog.mode());
    }
    assert_eq!(seen, SearchMode::ALL);
    assert!(seen.contains(&SearchMode::CompareDirectories));
    assert!(seen.contains(&SearchMode::CompareFiles));
    assert!(seen.contains(&SearchMode::DiskUsage));
    assert!(seen.contains(&SearchMode::FreeSpace));
    assert!(seen.contains(&SearchMode::SpaceAnalysis));
}

fn archive_entry_for(name: &str, path: &Path) -> PanelEntry {
    let mut entry = PanelEntry::new(name, rcommander_tui::EntryKind::Archive);
    entry.path = path.to_path_buf();
    entry
}

fn file_entry_for(name: &str, path: &Path) -> PanelEntry {
    let mut entry = PanelEntry::new(name, rcommander_tui::EntryKind::Regular);
    entry.path = path.to_path_buf();
    entry
}

#[test]
fn archive_create_add_and_integrity_actions_use_workers_and_palette() {
    let temp = TempDir::new().expect("tempdir");
    let source = temp.path().join("work");
    let target = temp.path().join("out");
    fs::create_dir_all(&source).expect("source");
    fs::create_dir_all(&target).expect("target");
    fs::write(source.join("a.txt"), b"alpha").expect("a");
    fs::write(source.join("b.txt"), b"beta").expect("b");

    let mut app = App::new();
    app.panel_mut(PanelId::Left).visit_directory(&source);
    app.panel_mut(PanelId::Left).set_entries(vec![
        file_entry_for("a.txt", &source.join("a.txt")),
        file_entry_for("b.txt", &source.join("b.txt")),
    ]);
    app.panel_mut(PanelId::Right).visit_directory(&target);
    app.panel_mut(PanelId::Right).set_entries(Vec::new());
    app.set_viewport(Rect::new(0, 0, 100, 30));

    app.handle_action(Action::CommandPalette);
    for character in "create archive".chars() {
        app.handle_palette_input(rcommander_tui::input::PaletteInput::Char(character));
    }
    app.handle_palette_input(rcommander_tui::input::PaletteInput::Confirm);
    let request = app.take_archive_request().expect("create request");
    let expected_archive = target.join("work.zip");
    match &request {
        rcommander_tui::ArchiveRequest::Create {
            archive_path,
            source_dir,
            read_only,
            ..
        } => {
            assert_eq!(archive_path, &expected_archive);
            assert_eq!(source_dir, &source);
            assert!(!read_only);
        }
        other => panic!("unexpected request: {other:?}"),
    }
    let receiver = rcommander_tui::spawn_archive_request(request).expect("worker");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("create outcome");
    app.apply_archive_outcome(outcome);
    assert!(expected_archive.is_file());
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Created archive"))
    );

    // Put the archive next to an extra file and add the extra entry.
    let left = temp.path().join("left");
    fs::create_dir_all(&left).expect("left");
    let archive = left.join("work.zip");
    fs::copy(&expected_archive, &archive).expect("copy archive");
    let extra = left.join("extra.txt");
    fs::write(&extra, b"extra").expect("extra");

    let mut app = App::new();
    app.panel_mut(PanelId::Left).visit_directory(&left);
    app.panel_mut(PanelId::Left).set_entries(vec![
        archive_entry_for("work.zip", &archive),
        file_entry_for("extra.txt", &extra),
    ]);
    app.panel_mut(PanelId::Right).visit_directory(&target);
    app.panel_mut(PanelId::Right).set_entries(Vec::new());
    app.set_viewport(Rect::new(0, 0, 100, 30));
    // Sorted visible order is extra.txt, work.zip.
    app.panel_mut(PanelId::Left).set_cursor(0, true);
    app.handle_action(Action::ToggleSelection);
    app.panel_mut(PanelId::Left).set_cursor(1, true);

    app.handle_action(Action::CommandPalette);
    for character in "add to archive".chars() {
        app.handle_palette_input(rcommander_tui::input::PaletteInput::Char(character));
    }
    app.handle_palette_input(rcommander_tui::input::PaletteInput::Confirm);
    let request = app.take_archive_request().expect("add request");
    match &request {
        rcommander_tui::ArchiveRequest::Add {
            archive_path,
            sources,
            read_only,
        } => {
            assert_eq!(archive_path, &archive);
            assert_eq!(sources, &vec![extra.clone()]);
            assert!(!read_only);
        }
        other => panic!("unexpected request: {other:?}"),
    }
    let receiver = rcommander_tui::spawn_archive_request(request).expect("worker");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("add outcome");
    app.apply_archive_outcome(outcome);
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Added 1 entries"))
    );
    let entries = rcommander_archive::archive_entries(
        &archive,
        rcommander_archive::ArchiveFormat::Zip,
        &rcommander_archive::ArchiveLimits::default(),
    )
    .expect("entries");
    assert!(
        entries
            .iter()
            .any(|entry| entry.relative_path == Path::new("extra.txt"))
    );

    app.handle_action(Action::CommandPalette);
    for character in "test archive integrity".chars() {
        app.handle_palette_input(rcommander_tui::input::PaletteInput::Char(character));
    }
    app.handle_palette_input(rcommander_tui::input::PaletteInput::Confirm);
    let request = app.take_archive_request().expect("test request");
    assert!(matches!(
        request,
        rcommander_tui::ArchiveRequest::Test { .. }
    ));
    let receiver = rcommander_tui::spawn_archive_request(request).expect("worker");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("test outcome");
    app.apply_archive_outcome(outcome);
    assert!(app.notice().is_some_and(|notice| {
        notice.contains("Archive OK") && notice.contains(&archive.display().to_string())
    }));
}

#[test]
fn read_only_mode_blocks_archive_writes_with_clear_errors() {
    let temp = TempDir::new().expect("tempdir");
    let source = temp.path().join("work");
    let target = temp.path().join("out");
    fs::create_dir_all(&source).expect("source");
    fs::create_dir_all(&target).expect("target");
    fs::write(source.join("a.txt"), b"alpha").expect("a");
    let archive = temp.path().join("work.zip");
    rcommander_archive::create_zip_archive(
        &source,
        &archive,
        &rcommander_archive::CreationOptions::default(),
    )
    .expect("archive");

    let mut app = App::with_options(ShellOptions {
        read_only: true,
        ..ShellOptions::default()
    });
    app.panel_mut(PanelId::Left).visit_directory(&source);
    app.panel_mut(PanelId::Left)
        .set_entries(vec![file_entry_for("a.txt", &source.join("a.txt"))]);
    app.panel_mut(PanelId::Right).visit_directory(&target);
    app.panel_mut(PanelId::Right).set_entries(Vec::new());
    app.set_viewport(Rect::new(0, 0, 100, 30));

    app.handle_action(Action::CreateArchive);
    assert!(app.take_archive_request().is_none());
    assert!(
        app.notice().is_some_and(
            |notice| notice.contains("Read-only mode") && notice.contains("archive creation")
        ),
        "notice: {:?}",
        app.notice()
    );
    assert!(!target.join("work.zip").exists());

    // Opening and testing an archive is still allowed in read-only mode.
    let left = temp.path().join("left");
    fs::create_dir_all(&left).expect("left");
    let left_archive = left.join("work.zip");
    fs::copy(&archive, &left_archive).expect("copy");
    let extra = left.join("extra.txt");
    fs::write(&extra, b"extra").expect("extra");
    let mut app = App::with_options(ShellOptions {
        read_only: true,
        ..ShellOptions::default()
    });
    app.panel_mut(PanelId::Left).visit_directory(&left);
    app.panel_mut(PanelId::Left).set_entries(vec![
        archive_entry_for("work.zip", &left_archive),
        file_entry_for("extra.txt", &extra),
    ]);
    app.panel_mut(PanelId::Right).visit_directory(&target);
    app.panel_mut(PanelId::Right).set_entries(Vec::new());
    app.set_viewport(Rect::new(0, 0, 100, 30));

    app.panel_mut(PanelId::Left).set_cursor(0, true);
    app.handle_action(Action::ToggleSelection);
    app.panel_mut(PanelId::Left).set_cursor(1, true);
    app.handle_action(Action::AddToArchive);
    assert!(app.take_archive_request().is_none());
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Read-only mode") && notice.contains("adding")),
        "notice: {:?}",
        app.notice()
    );

    app.handle_action(Action::Open);
    assert!(app.archive_panel_open());
    app.handle_action(Action::ExtractArchive);
    assert!(app.take_archive_request().is_none());
    assert!(
        app.notice().is_some_and(
            |notice| notice.contains("Read-only mode") && notice.contains("extraction")
        ),
        "notice: {:?}",
        app.notice()
    );
    assert!(!target.join("a.txt").exists());

    app.handle_action(Action::TestArchive);
    let request = app.take_archive_request().expect("integrity is read-only");
    assert!(matches!(
        request,
        rcommander_tui::ArchiveRequest::Test { .. }
    ));
    let receiver = rcommander_tui::spawn_archive_request(request).expect("worker");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("test outcome");
    app.apply_archive_outcome(outcome);
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Archive OK"))
    );
}
