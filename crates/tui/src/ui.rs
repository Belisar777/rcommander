//! Rendering of the two-panel shell (features 001, 005, 006, 010, 022).
//!
//! Rendering is a pure function of [`App`] and [`Theme`], which makes it
//! testable with `ratatui::backend::TestBackend` and keeps I/O out of the
//! layout code. Geometry comes from [`crate::geometry`] so mouse hit testing
//! and drawing agree.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::App;
use crate::geometry;
use crate::panel::{Panel, PanelId};
use crate::theme::Theme;

/// Draws the whole interface into the frame.
pub fn render(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let (panels_area, status_area) = geometry::split(frame.area());
    let areas = geometry::panel_areas(panels_area);

    for (index, id) in PanelId::ALL.iter().enumerate() {
        if let Some(area) = areas.get(index) {
            render_panel(
                frame,
                *area,
                *id,
                app.panel(*id),
                *id == app.active_panel(),
                app.show_hidden(),
                theme,
            );
        }
    }

    if let Some(status) = status_area {
        frame.render_widget(status_line(app, theme), status);
    }
}

fn render_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    id: PanelId,
    panel: &Panel,
    active: bool,
    show_hidden: bool,
    theme: Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", id.title()))
        .border_style(theme.panel_border_style(active))
        .title_style(theme.panel_title_style(active));

    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    let visible = panel.visible_entries(show_hidden);

    if visible.is_empty() {
        frame.render_widget(placeholder(panel, show_hidden), inner);
        return;
    }

    let start = panel.scroll().min(visible.len());
    let end = start
        .saturating_add(usize::from(inner.height))
        .min(visible.len());

    if start >= end {
        return;
    }

    let items: Vec<ListItem<'_>> = visible[start..end]
        .iter()
        .map(|entry| {
            let mut spans = vec![if panel.is_marked(&entry.name) {
                Span::styled("* ", theme.mark_style())
            } else {
                Span::raw("  ")
            }];
            spans.push(Span::styled(
                entry.name.as_str(),
                theme.entry_style(entry.kind),
            ));
            ListItem::new(Line::from(spans))
        })
        .collect();

    let mut state = ListState::default();
    state.select(
        panel
            .cursor()
            .checked_sub(start)
            .filter(|offset| *offset < items.len()),
    );

    let list = List::new(items).highlight_style(theme.cursor_style());
    frame.render_stateful_widget(list, inner, &mut state);
}

fn placeholder(panel: &Panel, show_hidden: bool) -> Paragraph<'static> {
    let lines = if panel.entries().is_empty() {
        vec![
            Line::from("No directory listing yet."),
            Line::from("Directory loading arrives in stage 2."),
            Line::from("Tab switches panels; Esc quits."),
        ]
    } else if panel.visible_len(show_hidden) == 0 {
        vec![
            Line::from("All entries are hidden."),
            Line::from("Alt+H shows hidden files."),
            Line::from("Tab switches panels; Esc quits."),
        ]
    } else {
        Vec::new()
    };

    Paragraph::new(lines).wrap(Wrap { trim: true })
}

fn status_line(app: &App, theme: Theme) -> Paragraph<'_> {
    let id = app.active_panel();
    let panel = app.panel(id);
    let visible = panel.visible_len(app.show_hidden());
    let position = if visible == 0 {
        "0/0".to_owned()
    } else {
        format!("{}/{}", panel.cursor().saturating_add(1), visible)
    };

    let mut spans = vec![
        Span::styled(format!(" {} ", id.title()), theme.panel_title_style(true)),
        Span::raw(position),
    ];

    if panel.marked_count() > 0 {
        spans.push(Span::raw(format!(" · {} marked", panel.marked_count())));
    }

    if app.show_hidden() {
        spans.push(Span::raw(" · hidden shown"));
    }

    if let Some(notice) = app.notice() {
        spans.push(Span::styled(format!("  {notice}"), theme.notice_style()));
    } else {
        spans.push(Span::raw(
            "  Tab panel · Space mark · Alt+H hidden · Esc quit",
        ));
    }

    Paragraph::new(Line::from(spans))
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Modifier};
    use rcommander_config::Action;

    use super::*;
    use crate::panel::PanelEntry;
    use crate::theme::EntryKind;

    const WIDTH: u16 = 80;
    const HEIGHT: u16 = 24;
    const STATUS_ROW: u16 = HEIGHT - 1;

    fn draw(app: &App, theme: Theme) -> Buffer {
        let backend = TestBackend::new(WIDTH, HEIGHT);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| render(frame, app, theme))
            .expect("drawing must succeed");
        terminal.backend().buffer().clone()
    }

    fn text(buffer: &Buffer) -> String {
        buffer.content.iter().map(|cell| cell.symbol()).collect()
    }

    fn row_text(buffer: &Buffer, row: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, row)].symbol())
            .collect()
    }

    fn position_of(buffer: &Buffer, needle: &str) -> (u16, u16) {
        for y in 0..buffer.area.height {
            let row = row_text(buffer, y);
            if let Some(offset) = row.find(needle) {
                let column = row[..offset].chars().count();
                return (u16::try_from(column).expect("column fits"), y);
            }
        }

        panic!("text {needle:?} not found in buffer:\n{}", text(buffer));
    }

    fn app_with(names: &[&str]) -> App {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(
            names
                .iter()
                .map(|name| PanelEntry::new(*name, EntryKind::Regular))
                .collect(),
        );
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app
    }

    #[test]
    fn both_panels_and_titles_are_visible() {
        let buffer = draw(&App::new(), Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("Left"), "buffer: {rendered}");
        assert!(rendered.contains("Right"), "buffer: {rendered}");
        assert!(
            rendered.contains("No directory listing yet."),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn panels_are_side_by_side() {
        let buffer = draw(&App::new(), Theme::new(true));

        let (left_x, left_y) = position_of(&buffer, "Left");
        let (right_x, right_y) = position_of(&buffer, "Right");

        assert_eq!(left_y, right_y);
        assert!(left_x < WIDTH / 2);
        assert!(right_x >= WIDTH / 2);
    }

    #[test]
    fn left_panel_starts_emphasized() {
        let buffer = draw(&App::new(), Theme::new(true));

        assert!(buffer[(0, 0)].modifier.contains(Modifier::BOLD));
        assert!(!buffer[(WIDTH / 2, 0)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn switching_panel_moves_the_emphasis() {
        let mut app = App::new();
        app.switch_panel();

        let buffer = draw(&app, Theme::new(true));

        assert!(!buffer[(0, 0)].modifier.contains(Modifier::BOLD));
        assert!(buffer[(WIDTH / 2, 0)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn no_color_keeps_the_active_panel_bold_without_color() {
        let buffer = draw(&App::new(), Theme::new(false));

        assert_eq!(buffer[(0, 0)].fg, Color::Reset);
        assert!(buffer[(0, 0)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn file_types_use_terminal_colors() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("docs", EntryKind::Directory)]);

        let buffer = draw(&app, Theme::new(true));
        let (x, y) = position_of(&buffer, "docs");

        assert_eq!(buffer[(x, y)].fg, Color::Blue);
        assert!(buffer[(x, y)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn no_color_removes_entry_colors() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("docs", EntryKind::Directory)]);

        let buffer = draw(&app, Theme::new(false));
        let (x, y) = position_of(&buffer, "docs");

        assert_eq!(buffer[(x, y)].fg, Color::Reset);
    }

    #[test]
    fn entries_are_drawn_inside_the_panel() {
        let mut app = App::new();
        app.panel_mut(PanelId::Right).set_entries(vec![
            PanelEntry::new("first.txt", EntryKind::Regular),
            PanelEntry::new("second.txt", EntryKind::Regular),
        ]);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("first.txt"), "buffer: {rendered}");
        assert!(rendered.contains("second.txt"), "buffer: {rendered}");
    }

    #[test]
    fn cursor_row_uses_reverse_video() {
        let app = app_with(&["first.txt", "second.txt"]);

        let buffer = draw(&app, Theme::new(true));

        assert!(buffer[(1, 1)].modifier.contains(Modifier::REVERSED));
        assert!(!buffer[(1, 2)].modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn moving_the_cursor_moves_the_highlight() {
        let mut app = app_with(&["first.txt", "second.txt"]);
        app.handle_action(Action::MoveDown);

        let buffer = draw(&app, Theme::new(true));

        assert!(!buffer[(1, 1)].modifier.contains(Modifier::REVERSED));
        assert!(buffer[(1, 2)].modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn marked_entries_get_a_star_prefix() {
        let mut app = app_with(&["first.txt"]);
        app.handle_action(Action::ToggleSelection);

        let buffer = draw(&app, Theme::new(true));
        let (x, y) = position_of(&buffer, "first.txt");

        assert_eq!(buffer[(x - 2, y)].symbol(), "*");
        assert_eq!(buffer[(x - 1, y)].symbol(), " ");
    }

    #[test]
    fn hidden_entries_are_not_drawn() {
        let app = app_with(&["visible.txt", ".hidden"]);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("visible.txt"), "buffer: {rendered}");
        assert!(!rendered.contains(".hidden"), "buffer: {rendered}");
    }

    #[test]
    fn toggling_hidden_shows_the_entries_and_status_indicator() {
        let mut app = app_with(&["visible.txt", ".hidden"]);
        app.handle_action(Action::ToggleHidden);

        let buffer = draw(&app, Theme::new(true));

        assert!(text(&buffer).contains(".hidden"));
        assert!(row_text(&buffer, STATUS_ROW).contains("hidden shown"));
    }

    #[test]
    fn all_hidden_entries_get_an_explanation() {
        let app = app_with(&[".hidden"]);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("All entries are hidden."), "{rendered}");
        assert!(rendered.contains("Alt+H shows hidden files."), "{rendered}");
    }

    #[test]
    fn status_line_shows_position_and_mark_count() {
        let mut app = app_with(&["one", "two", "three"]);
        app.handle_action(Action::MoveDown);
        app.handle_action(Action::ToggleSelection);

        let buffer = draw(&app, Theme::new(true));
        let status = row_text(&buffer, STATUS_ROW);

        assert!(status.contains("Left"), "status: {status}");
        assert!(status.contains("2/3"), "status: {status}");
        assert!(status.contains("1 marked"), "status: {status}");
        assert!(status.contains("Alt+H hidden"), "status: {status}");
    }

    #[test]
    fn status_line_shows_the_active_panel() {
        let mut app = app_with(&["one"]);
        app.handle_action(Action::SwitchPanel);

        let buffer = draw(&app, Theme::new(true));

        assert!(row_text(&buffer, STATUS_ROW).contains("Right"));
    }

    #[test]
    fn notices_replace_the_hint_in_the_status_line() {
        let mut app = app_with(&["one"]);
        app.handle_action(Action::Open);

        let buffer = draw(&app, Theme::new(true));
        let status = row_text(&buffer, STATUS_ROW);

        assert!(status.contains("stage 2"), "status: {status}");
        assert!(!status.contains("Alt+H hidden"), "status: {status}");
    }

    #[test]
    fn long_lists_scroll_to_keep_the_cursor_visible() {
        let names: Vec<String> = (0..50).map(|index| format!("file{index:02}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut app = app_with(&refs);
        app.handle_action(Action::MoveEnd);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("file49"), "buffer: {rendered}");
        assert!(!rendered.contains("file00"), "buffer: {rendered}");
        assert!(row_text(&buffer, STATUS_ROW).contains("50/50"));
    }
}
