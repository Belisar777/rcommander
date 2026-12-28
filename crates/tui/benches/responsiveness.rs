//! Manual 10,000-entry responsiveness benchmark for the local TUI path.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::mpsc::TryRecvError;
use std::thread;
use std::time::Instant;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use rcommander_core::FileBackend;
use rcommander_fs_local::LocalBackend;
use rcommander_search::spawn_directory_sizes;
use rcommander_tui::{App, Motion, PanelEntry, PanelId, Theme, ui};

const ENTRY_COUNT: usize = 10_000;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    fs::create_dir(&source)?;
    for index in 0..ENTRY_COUNT {
        fs::write(source.join(format!("entry-{index:05}.dat")), b"benchmark")?;
    }

    let backend = LocalBackend;
    let listing_started = Instant::now();
    let file_entries = backend.list(&source)?;
    let listing_elapsed = listing_started.elapsed();
    assert_eq!(file_entries.len(), ENTRY_COUNT);

    let app_started = Instant::now();
    let mut app = App::new();
    let app_start_elapsed = app_started.elapsed();
    let view_entries = file_entries
        .iter()
        .map(PanelEntry::from_file_entry)
        .collect();
    app.panel_mut(PanelId::Left).set_entries(view_entries);

    let size_started = Instant::now();
    let size_receiver = spawn_directory_sizes(vec![source.clone()])?;
    let copied_name = OsStr::new("copy");
    let copy_source = source.clone();
    let copy_parent = temp.path().to_path_buf();
    let copy_started = Instant::now();
    let copy_worker = thread::Builder::new()
        .name("rcommander-benchmark-copy".to_owned())
        .spawn(move || backend.copy(&copy_source, &copy_parent, copied_name, false))?;

    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;
    let render_started = Instant::now();
    let mut render_frames = 0_u64;
    let mut measured_size = None;
    while !copy_worker.is_finished() || measured_size.is_none() {
        app.panel_mut(PanelId::Left)
            .move_cursor(Motion::Down, false);
        terminal.draw(|frame| ui::render(frame, &app, Theme::new(false)))?;
        render_frames += 1;

        if measured_size.is_none() {
            match size_receiver.try_recv() {
                Ok(update) => measured_size = Some((update.result?, size_started.elapsed())),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    return Err(io::Error::other("directory-size worker disconnected").into());
                }
            }
        }
        thread::yield_now();
    }
    let render_elapsed = render_started.elapsed();
    let copy_path = copy_worker
        .join()
        .map_err(|_| io::Error::other("copy worker panicked"))??;
    let copy_elapsed = copy_started.elapsed();
    let (usage, size_elapsed) =
        measured_size.ok_or_else(|| io::Error::other("missing size result"))?;
    assert!(
        render_frames > 0,
        "the render loop made no progress during worker activity"
    );
    assert_eq!(usage.file_count as usize, ENTRY_COUNT);
    assert_eq!(fs::read_dir(&copy_path)?.count(), ENTRY_COUNT);

    println!("entries={ENTRY_COUNT}");
    println!("listing_ms={:.3}", listing_elapsed.as_secs_f64() * 1_000.0);
    println!(
        "app_construct_ms={:.3}",
        app_start_elapsed.as_secs_f64() * 1_000.0
    );
    println!("copy_10k_ms={:.3}", copy_elapsed.as_secs_f64() * 1_000.0);
    println!(
        "directory_size_ms={:.3}",
        size_elapsed.as_secs_f64() * 1_000.0
    );
    println!(
        "render_loop_ms={:.3}",
        render_elapsed.as_secs_f64() * 1_000.0
    );
    println!("render_frames_during_workers={render_frames}");
    println!("peak_rss_kib={}", peak_rss_kib().unwrap_or(0));
    Ok(())
}

fn peak_rss_kib() -> Option<u64> {
    let status = fs::read_to_string(Path::new("/proc/self/status")).ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}
