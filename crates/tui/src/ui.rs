//! Rendering of the two-panel shell (features 001, 010, 022).
//!
//! Rendering is a pure function of [`App`] and [`Theme`], which makes it
//! testable with `ratatui::backend::TestBackend` and keeps I/O out of the
//! layout code.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};

use crate::app::App;
use crate::panel::{Panel, PanelId};
use crate::theme::Theme;

/// Draws the whole interface into the frame.
pub fn render(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let areas = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(frame.area());

    for (index, id) in PanelId::ALL.iter().enumerate() {
        if let Some(area) = areas.get(index) {
            render_panel(
                frame,
                *area,
                *id,
                app.panel(*id),
                *id == app.active_panel(),
                theme,
            );
        }
    }
}

fn render_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    id: PanelId,
    panel: &Panel,
    active: bool,
    theme: Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", id.title()))
        .border_style(theme.panel_border_style(active))
        .title_style(theme.panel_title_style(active));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if panel.is_empty() {
        frame.render_widget(placeholder(theme), inner);
        return;
    }

    let items: Vec<ListItem<'_>> = panel
        .entries()
        .iter()
        .map(|entry| {
            ListItem::new(Span::styled(
                entry.name.as_str(),
                theme.entry_style(entry.kind),
            ))
        })
        .collect();

    frame.render_widget(List::new(items), inner);
}

fn placeholder(theme: Theme) -> Paragraph<'static> {
    let lines = vec![
        Line::from("No directory listing yet."),
        Line::from("Directory loading arrives in stage 2."),
        Line::from("Tab switches panels; Esc quits."),
    ];

    Paragraph::new(lines)
        .style(theme.panel_title_style(false))
        .wrap(Wrap { trim: true })
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Modifier};

    use super::*;
    use crate::panel::PanelEntry;
    use crate::theme::EntryKind;

    const WIDTH: u16 = 80;
    const HEIGHT: u16 = 24;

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

    fn position_of(buffer: &Buffer, needle: &str) -> (u16, u16) {
        for y in 0..buffer.area.height {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            if let Some(column) = row.find(needle) {
                return (u16::try_from(column).expect("column fits"), y);
            }
        }

        panic!("text {needle:?} not found in buffer:\n{}", text(buffer));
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
}
