//! End-to-end acceptance scenarios for the TUI state and background workers.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ratatui::layout::Rect;
use rcommander_config::{Action, Config, SavedFilterMode};
use rcommander_core::{Capabilities, FileBackend, FileEntry, OperationOutcome, QueueEvent};
use rcommander_fs_local::LocalBackend;
use rcommander_fs_remote::TransferOptions;
use rcommander_search::{ExternalTools, SearchOptions, SearchQuery, spawn_directory_sizes};
use rcommander_tui::{
    App, FilterInput, PanelEntry, PanelId, SearchDialog, SearchInput, SearchMode, SearchOutcome,
    SearchRequest, ShellOptions, SyncDialogPhase, TransferOutcome, TransferQueue, TransferTask,
    VirtualPanelInput, build_sync_plan, execute_search, spawn_search, spawn_sync_apply,
    spawn_sync_plan,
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

#[test]
fn scenario_9_sync_reviews_plan_and_requires_explicit_delete_confirmation() {
    let temp = TempDir::new().expect("tempdir");
    let left = temp.path().join("left");
    let right = temp.path().join("right");
    fs::create_dir(&left).expect("left");
    fs::create_dir(&right).expect("right");
    fs::write(left.join("new.txt"), b"new content").expect("new source");
    fs::write(left.join("changed.txt"), b"fresh content").expect("changed source");
    fs::write(right.join("changed.txt"), b"old content").expect("changed target");
    fs::write(right.join("extra.txt"), b"keep until confirmed").expect("delete target");

    let mut app = App::new();
    app.panel_mut(PanelId::Left).visit_directory(&left);
    app.panel_mut(PanelId::Right).visit_directory(&right);
    let _ = app.take_listing_requests();
    app.set_viewport(Rect::new(0, 0, 120, 30));

    app.handle_action(Action::SynchronizeDirectories);
    let request = app.take_sync_plan_request().expect("sync plan request");
    let receiver = spawn_sync_plan(request).expect("plan worker");
    let plan = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("plan result")
        .expect("plan");
    assert!(plan.is_applicable());
    assert_eq!(plan.delete_count(), 1);
    app.apply_sync_plan_result(Ok(plan));

    let dialog = app.sync_dialog().expect("review dialog");
    assert_eq!(dialog.phase(), SyncDialogPhase::Review);
    assert_eq!(dialog.deletion_targets(), vec![right.join("extra.txt")]);
    assert_eq!(
        fs::read(right.join("changed.txt")).expect("old target"),
        b"old content"
    );
    assert_eq!(
        fs::read(right.join("extra.txt")).expect("delete candidate"),
        b"keep until confirmed"
    );
    assert!(!right.join("new.txt").exists());

    // The first Enter only opens the separate permanent-deletion confirmation.
    app.handle_sync_input(FilterInput::Confirm);
    assert_eq!(
        app.sync_dialog().expect("confirmation").phase(),
        SyncDialogPhase::ConfirmDelete
    );
    assert!(app.take_sync_apply_request().is_none());
    assert_eq!(
        fs::read(right.join("changed.txt")).expect("old target"),
        b"old content"
    );
    assert_eq!(
        fs::read(right.join("extra.txt")).expect("delete candidate"),
        b"keep until confirmed"
    );
    assert!(!right.join("new.txt").exists());

    // Cancelling the confirmation changes neither directory.
    app.handle_sync_input(FilterInput::Cancel);
    assert!(!app.sync_dialog_open());
    assert!(app.take_sync_apply_request().is_none());
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("no changes were made")),
        "notice: {:?}",
        app.notice()
    );
    assert_eq!(
        fs::read(right.join("changed.txt")).expect("old target"),
        b"old content"
    );
    assert_eq!(
        fs::read(right.join("extra.txt")).expect("delete candidate"),
        b"keep until confirmed"
    );

    // Review again, confirm both steps and execute on the background worker.
    app.handle_action(Action::SynchronizeDirectories);
    let plan = build_sync_plan(&app.take_sync_plan_request().expect("second plan request"))
        .expect("second plan");
    app.apply_sync_plan_result(Ok(plan));
    app.handle_sync_input(FilterInput::Confirm);
    app.handle_sync_input(FilterInput::Confirm);
    let apply = app.take_sync_apply_request().expect("confirmed apply");
    assert!(apply.confirm_deletions);
    assert_eq!(apply.backend_panel, PanelId::Left);
    let backend: Arc<dyn FileBackend> = Arc::new(LocalBackend::new());
    let receiver =
        spawn_sync_apply(backend, apply.plan, apply.confirm_deletions).expect("sync apply worker");
    let outcome = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("sync outcome");
    assert!(outcome.is_completed(), "{outcome:?}");
    app.apply_sync_outcome(outcome);

    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Synchronization complete")),
        "notice: {:?}",
        app.notice()
    );
    assert_eq!(
        fs::read(right.join("new.txt")).expect("copied target"),
        b"new content"
    );
    assert_eq!(
        fs::read(right.join("changed.txt")).expect("updated target"),
        b"fresh content"
    );
    assert!(!right.join("extra.txt").exists());
    assert_eq!(
        fs::read(left.join("new.txt")).expect("source kept"),
        b"new content"
    );
    assert_eq!(
        fs::read(left.join("changed.txt")).expect("source kept"),
        b"fresh content"
    );
    assert!(!left.join("extra.txt").exists());
}

#[derive(Clone, Debug)]
struct TransferGate {
    entered: Arc<(Mutex<bool>, Condvar)>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl TransferGate {
    fn new() -> Self {
        Self {
            entered: Arc::new((Mutex::new(false), Condvar::new())),
            release: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    fn wait_until_entered(&self) -> bool {
        let (lock, condvar) = &*self.entered;
        let entered = lock.lock().expect("entered lock");
        let (entered, _) = condvar
            .wait_timeout_while(entered, Duration::from_secs(5), |entered| !*entered)
            .expect("entered wait");
        *entered
    }

    fn release(&self) {
        let (lock, condvar) = &*self.release;
        *lock.lock().expect("release lock") = true;
        condvar.notify_all();
    }

    fn block(&self) {
        {
            let (lock, condvar) = &*self.entered;
            *lock.lock().expect("entered lock") = true;
            condvar.notify_all();
        }
        {
            let (lock, condvar) = &*self.release;
            let mut released = lock.lock().expect("release lock");
            while !*released {
                released = condvar.wait(released).expect("release wait");
            }
        }
    }
}

struct GatedBackend {
    inner: LocalBackend,
    gate: TransferGate,
}

impl std::fmt::Debug for GatedBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GatedBackend")
            .finish_non_exhaustive()
    }
}

impl FileBackend for GatedBackend {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn list(&self, directory: &Path) -> rcommander_core::Result<Vec<FileEntry>> {
        self.inner.list(directory)
    }

    fn stat(&self, path: &Path) -> rcommander_core::Result<FileEntry> {
        self.inner.stat(path)
    }

    fn create_dir(&self, parent: &Path, name: &OsStr) -> rcommander_core::Result<PathBuf> {
        self.inner.create_dir(parent, name)
    }

    fn create_file(&self, parent: &Path, name: &OsStr) -> rcommander_core::Result<PathBuf> {
        self.inner.create_file(parent, name)
    }

    fn read_file(&self, path: &Path) -> rcommander_core::Result<Vec<u8>> {
        self.gate.block();
        self.inner.read_file(path)
    }

    fn write_file(
        &self,
        parent: &Path,
        name: &OsStr,
        content: &[u8],
        replace: bool,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner.write_file(parent, name, content, replace)
    }

    fn rename(
        &self,
        source: &Path,
        new_name: &OsStr,
        replace: bool,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner.rename(source, new_name, replace)
    }

    fn copy(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
        replace: bool,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner.copy(source, parent, name, replace)
    }

    fn move_entry(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
        replace: bool,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner.move_entry(source, parent, name, replace)
    }

    fn remove_entry(&self, path: &Path, recursive: bool) -> rcommander_core::Result<()> {
        self.inner.remove_entry(path, recursive)
    }

    fn create_symlink(
        &self,
        target: &Path,
        parent: &Path,
        name: &OsStr,
        allow_dangling: bool,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner
            .create_symlink(target, parent, name, allow_dangling)
    }

    fn create_hardlink(
        &self,
        source: &Path,
        parent: &Path,
        name: &OsStr,
    ) -> rcommander_core::Result<PathBuf> {
        self.inner.create_hardlink(source, parent, name)
    }

    fn chmod(&self, path: &Path, mode: u32) -> rcommander_core::Result<()> {
        self.inner.chmod(path, mode)
    }

    fn chown(&self, path: &Path, uid: u32, gid: u32) -> rcommander_core::Result<()> {
        self.inner.chown(path, uid, gid)
    }
}

#[test]
fn interrupted_transfer_preserves_target_and_keeps_ui_responsive_with_queued_transfer() {
    let temp = TempDir::new().expect("tempdir");
    let source_dir = temp.path().join("source");
    let destination_dir = temp.path().join("destination");
    fs::create_dir(&source_dir).expect("source dir");
    fs::create_dir(&destination_dir).expect("destination dir");
    let first_source = source_dir.join("first.bin");
    let second_source = source_dir.join("second.bin");
    fs::write(&first_source, b"replacement bytes").expect("first source");
    fs::write(&second_source, b"queued bytes").expect("second source");
    let previous_target = destination_dir.join("first.bin");
    fs::write(&previous_target, b"previous target").expect("previous target");

    let gate = TransferGate::new();
    let gated: Arc<dyn FileBackend> = Arc::new(GatedBackend {
        inner: LocalBackend::new(),
        gate: gate.clone(),
    });
    let queue = TransferQueue::with_concurrency(1).expect("transfer queue");
    let mut app = App::new();
    app.set_viewport(Rect::new(0, 0, 100, 30));
    app.request_transfer(TransferTask {
        label: "blocked transfer".to_owned(),
        source_backend: Arc::clone(&gated),
        source: first_source.clone(),
        destination_backend: Arc::new(LocalBackend::new()),
        destination_parent: destination_dir.clone(),
        name: OsString::from("first.bin"),
        options: TransferOptions::copy().with_replace(true),
    });
    app.request_transfer(TransferTask {
        label: "queued transfer".to_owned(),
        source_backend: Arc::new(LocalBackend::new()),
        source: second_source.clone(),
        destination_backend: Arc::new(LocalBackend::new()),
        destination_parent: destination_dir.clone(),
        name: OsString::from("second.bin"),
        options: TransferOptions::copy(),
    });
    let first_id = queue
        .submit(app.take_transfer_task().expect("first task"))
        .expect("submit first");
    let second_id = queue
        .submit(app.take_transfer_task().expect("second task"))
        .expect("submit second");
    assert_eq!(app.pending_transfer_count(), 0);
    if !gate.wait_until_entered() {
        gate.release();
        panic!("the first transfer never reached the gated source read");
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        while let Ok(event) = queue.try_recv() {
            app.apply_transfer_queue_event(event);
        }
        if app.running_transfer_count() == 1 && app.queued_transfer_count() == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "queue did not report one running and one queued transfer"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.active_transfer_id(), Some(first_id));
    let labels: Vec<String> = app
        .queue_items()
        .map(|item| format!("{}:{:?}", item.label(), item.state()))
        .collect();
    assert!(
        labels.iter().any(|item| item == "blocked transfer:Running"),
        "queue: {labels:?}"
    );
    assert!(
        labels.iter().any(|item| item == "queued transfer:Queued"),
        "queue: {labels:?}"
    );

    // The terminal event loop can still open and cancel a dialog while the
    // first transfer is blocked in source I/O.
    app.handle_action(Action::CommandPalette);
    assert!(app.palette_open());
    app.handle_action(Action::Cancel);
    assert!(!app.palette_open());

    app.handle_action(Action::CancelTransfer);
    assert!(
        app.notice()
            .is_some_and(|notice| notice.contains("Cancelling transfer")),
        "notice: {:?}",
        app.notice()
    );
    assert!(app.take_transfer_cancel_request());
    let active = app.active_transfer_id().expect("active transfer id");
    assert_eq!(active, first_id);
    assert!(queue.cancel(active));
    gate.release();

    let mut first_cancelled = false;
    let mut second_completed = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(first_cancelled && second_completed) {
        match queue.try_recv() {
            Ok(event) => {
                match &event {
                    QueueEvent::Finished { id, outcome } if *id == first_id => {
                        assert!(
                            matches!(outcome, OperationOutcome::Cancelled),
                            "first outcome: {outcome:?}"
                        );
                        first_cancelled = true;
                    }
                    QueueEvent::Finished { id, outcome } if *id == second_id => {
                        assert!(
                            matches!(outcome, OperationOutcome::Completed(_)),
                            "second outcome: {outcome:?}"
                        );
                        second_completed = true;
                    }
                    _ => {}
                }
                app.apply_transfer_queue_event(event);
            }
            Err(TryRecvError::Empty) => {
                assert!(
                    Instant::now() < deadline,
                    "cancelled and queued transfers did not finish in time"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryRecvError::Disconnected) => panic!("transfer queue disconnected"),
        }
    }

    assert_eq!(
        fs::read(&previous_target).expect("previous target"),
        b"previous target"
    );
    assert_eq!(
        fs::read(&first_source).expect("first source kept"),
        b"replacement bytes"
    );
    assert_eq!(
        fs::read(destination_dir.join("second.bin")).expect("queued copy"),
        b"queued bytes"
    );
    assert_eq!(
        fs::read(&second_source).expect("second source kept"),
        b"queued bytes"
    );
    let mut names: Vec<String> = fs::read_dir(&destination_dir)
        .expect("destination listing")
        .map(|entry| {
            entry
                .expect("destination entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, vec!["first.bin".to_owned(), "second.bin".to_owned()]);
    assert_eq!(app.running_transfer_count(), 0);
    assert_eq!(app.queued_transfer_count(), 0);
    assert!(matches!(
        app.transfer().and_then(|display| display.outcome()),
        Some(TransferOutcome::Completed(_))
    ));
}
