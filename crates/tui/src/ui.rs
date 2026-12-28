//! Rendering of the two-panel shell (features 001, 003, 005, 006, 010, 020,
//! 022, 164).
//!
//! Rendering is a pure function of [`App`] and [`Theme`], which makes it
//! testable with `ratatui::backend::TestBackend` and keeps I/O out of the
//! layout code. Geometry comes from [`crate::geometry`] so mouse hit testing
//! and drawing agree.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use rcommander_config::Column;
use rcommander_search::SyncChangeKind;

use crate::app::{App, QuickPreview, READ_ONLY_WARNING, connection_label};
use crate::archive_panel::ArchivePanel;
use crate::batch_rename_dialog::{BatchRenameDialog, RuleKind};
use crate::columns::{self, ColumnSlot};
use crate::config_dialog::ConfigDialog;
use crate::confirm_dialog::ConfirmDialog;
use crate::copy_dialog::CopyDialog;
use crate::create_dialog::CreateDialog;
use crate::delete_dialog::DeleteDialog;
use crate::geometry;
use crate::git_status_worker::GitStatusState;
use crate::link_dialog::{LinkDialog, LinkField, LinkKind};
use crate::palette::{CommandPalette, ContextMenu};
use crate::panel::{Panel, PanelEntry, PanelId};
use crate::permission_dialog::{OwnerField, PermissionDialog, PermissionKind, mode_label};
use crate::rename_dialog::RenameDialog;
use crate::search_dialog::{SearchDialog, SearchField};
use crate::selection::SelectionDialog;
use crate::sync_dialog::{SyncDialog, SyncDialogPhase};
use crate::theme::Theme;
use crate::virtual_panel::VirtualPanel;

const PALETTE_WIDTH: u16 = 60;
const PALETTE_HEIGHT: u16 = 16;
const FAVORITES_WIDTH: u16 = 56;
const FAVORITES_HEIGHT: u16 = 10;
const CONNECTIONS_WIDTH: u16 = 72;
const CONNECTIONS_HEIGHT: u16 = 12;
const INFO_WIDTH: u16 = 48;
const INFO_HEIGHT: u16 = 9;
const CONFIG_WIDTH: u16 = 58;
const CONFIG_HEIGHT: u16 = 12;
const SELECTION_WIDTH: u16 = 64;
const SELECTION_HEIGHT: u16 = 8;
const CREATE_WIDTH: u16 = 64;
const CREATE_HEIGHT: u16 = 8;
const TEXT_DIALOG_WIDTH: u16 = 64;
const TEXT_DIALOG_HEIGHT: u16 = 8;
const LINK_DIALOG_WIDTH: u16 = 64;
const LINK_DIALOG_HEIGHT: u16 = 10;
const PERMISSION_DIALOG_WIDTH: u16 = 68;
const PERMISSION_DIALOG_HEIGHT: u16 = 12;
const CONFIRM_WIDTH: u16 = 68;
const CONFIRM_HEIGHT: u16 = 10;
const DELETE_WIDTH: u16 = 72;
const BATCH_RENAME_WIDTH: u16 = 76;
const BATCH_RENAME_HEIGHT: u16 = 20;
const CONTEXT_MENU_WIDTH: u16 = 38;
const SEARCH_DIALOG_WIDTH: u16 = 76;
const SEARCH_DIALOG_HEIGHT: u16 = 16;
const SYNC_DIALOG_WIDTH: u16 = 100;
const SYNC_DIALOG_HEIGHT: u16 = 22;
const VIRTUAL_PANEL_WIDTH: u16 = 76;
const VIRTUAL_PANEL_HEIGHT: u16 = 20;
const HELP_WIDTH: u16 = 72;
const HELP_HEIGHT: u16 = 24;

/// Draws the whole interface into the frame.
pub fn render(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let (panels_area, status_area) = geometry::split(frame.area());
    let areas = geometry::panel_areas(panels_area);

    for (index, id) in PanelId::ALL.iter().enumerate() {
        if let Some(area) = areas.get(index) {
            render_panel(frame, *area, *id, app, theme);
        }
    }

    if let Some(status) = status_area {
        frame.render_widget(status_line(app, theme), status);
    }

    if app.help_open() {
        render_keyboard_help(frame, app, theme);
    } else if let Some(palette) = app.palette() {
        render_palette_dialog(frame, palette, theme);
    } else if let Some(dialog) = app.search_dialog() {
        render_search_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.sync_dialog() {
        render_sync_dialog(frame, dialog, theme);
    } else if let Some(panel) = app.virtual_panel() {
        render_virtual_panel(frame, panel, theme);
    } else if let Some(panel) = app.archive_panel() {
        render_archive_panel(frame, panel, theme);
    } else if let Some(dialog) = app.config_dialog() {
        render_config_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.selection_dialog() {
        render_selection_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.create_dialog() {
        render_create_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.delete_dialog() {
        render_delete_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app
        .rename_confirm()
        .or_else(|| app.copy_confirm())
        .or_else(|| app.move_confirm())
        .or_else(|| app.link_confirm())
        .or_else(|| app.run_confirm())
        .or_else(|| app.privilege_confirm())
    {
        render_confirm_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.rename_dialog() {
        render_rename_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.copy_dialog() {
        render_copy_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.link_dialog() {
        render_link_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.permission_dialog() {
        render_permission_dialog(frame, dialog, theme);
    } else if let Some(dialog) = app.batch_rename_dialog() {
        render_batch_rename_dialog(frame, dialog, theme);
    } else if app.connections_open() {
        render_connections_dialog(frame, app, theme);
    } else if app.favorites_open() {
        render_favorites_dialog(frame, app, theme);
    } else if app.info_open() {
        render_info_dialog(frame, app, theme);
    } else if let Some(menu) = app.context_menu() {
        render_context_menu(frame, menu, theme);
    }
}

fn render_keyboard_help(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), HELP_WIDTH, HELP_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Keyboard shortcuts (Up/Down scroll, Esc close) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let bindings = app.keymap().bindings();
    let rows = usize::from(inner.height);
    let start = app.help_scroll().min(bindings.len().saturating_sub(rows));
    let end = start.saturating_add(rows).min(bindings.len());
    let items: Vec<ListItem<'_>> = bindings[start..end]
        .iter()
        .map(|binding| ListItem::new(format!("{:<28} {}", binding.chord, binding.action)))
        .collect();

    let list = List::new(items);
    frame.render_widget(list, inner);
}

fn render_palette_dialog(frame: &mut Frame<'_>, palette: &CommandPalette, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), PALETTE_WIDTH, PALETTE_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Command palette (Enter run, Esc close) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let query = format!("> {}_", palette.query());
    let query_area = Rect::new(inner.x, inner.y, inner.width, 1);
    frame.render_widget(
        Paragraph::new(columns::fit(&query, inner.width)),
        query_area,
    );

    if inner.height < 2 {
        return;
    }

    let list_area = Rect::new(
        inner.x,
        inner.y.saturating_add(1),
        inner.width,
        inner.height.saturating_sub(1),
    );
    let visible = palette.visible();
    if visible.is_empty() {
        frame.render_widget(
            Paragraph::new("No matching commands.").wrap(Wrap { trim: true }),
            list_area,
        );
        return;
    }

    let rows = usize::from(list_area.height);
    let cursor = palette.cursor().min(visible.len().saturating_sub(1));
    let start = cursor.saturating_add(1).saturating_sub(rows).min(cursor);
    let end = start.saturating_add(rows).min(visible.len());

    let items: Vec<ListItem<'_>> = visible[start..end]
        .iter()
        .map(|item| ListItem::new(columns::fit(&item.display_line(), list_area.width)))
        .collect();

    let mut state = ListState::default();
    state.select(Some(cursor.saturating_sub(start)));
    let list = List::new(items).highlight_style(theme.cursor_style());
    frame.render_stateful_widget(list, list_area, &mut state);
}

fn render_search_dialog(frame: &mut Frame<'_>, dialog: &SearchDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), SEARCH_DIALOG_WIDTH, SEARCH_DIALOG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " Search - {} (Enter run, Esc cancel) ",
            dialog.mode().label()
        ))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let marker = |field: SearchField| {
        if dialog.field() == field { ">" } else { " " }
    };
    let mut lines: Vec<Line<'_>> = vec![
        Line::from(columns::fit(
            &format!(
                "Mode: {}  (Up/Down or Left/Right switch modes)",
                dialog.mode().label()
            ),
            inner.width,
        )),
        Line::from(format!(
            "{} {}: {}_",
            marker(SearchField::Query),
            dialog.mode().prompt().trim_end_matches(':'),
            dialog.input()
        )),
    ];
    if dialog.mode().uses_second() {
        let prompt = dialog
            .mode()
            .second_prompt()
            .unwrap_or("Second path:")
            .trim_end_matches(':');
        lines.push(Line::from(format!(
            "{} {prompt}: {}_",
            marker(SearchField::Second),
            dialog.second_input()
        )));
    }
    lines.push(Line::from(format!(
        "{} [{}] Recursive",
        marker(SearchField::Recursive),
        if dialog.recursive() { "x" } else { " " }
    )));
    lines.push(Line::from(format!(
        "{} [{}] Include hidden",
        marker(SearchField::Hidden),
        if dialog.include_hidden() { "x" } else { " " }
    )));
    lines.push(Line::from(format!(
        "{} Save filter name: {}_  (Ctrl+S saves)",
        marker(SearchField::SaveName),
        dialog.save_name()
    )));
    lines.push(Line::from(columns::fit(
        "Tab switches fields; Enter runs the current mode.",
        inner.width,
    )));

    if let Some(error) = dialog.error() {
        lines.push(Line::styled(
            columns::fit(&format!("Error: {error}"), inner.width),
            theme.danger_style(),
        ));
    }

    let paragraph = Paragraph::new(lines);
    frame.render_widget(paragraph, inner);
}

fn render_virtual_panel(frame: &mut Frame<'_>, panel: &VirtualPanel, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), VIRTUAL_PANEL_WIDTH, VIRTUAL_PANEL_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " Results: {} (Enter open location, Esc close) ",
            panel.title()
        ))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let summary = Paragraph::new(Line::from(columns::fit(panel.summary(), inner.width)));
    frame.render_widget(summary, Rect::new(inner.x, inner.y, inner.width, 1));

    let rows_height = inner.height.saturating_sub(2);
    let rows_area = Rect::new(inner.x, inner.y.saturating_add(1), inner.width, rows_height);

    if panel.is_empty() {
        let mut messages = vec![Line::from("No results.")];
        for error in panel.errors() {
            messages.push(Line::styled(
                columns::fit(&format!("Error: {error}"), inner.width),
                theme.danger_style(),
            ));
        }
        let paragraph = Paragraph::new(messages);
        frame.render_widget(
            paragraph,
            Rect::new(
                inner.x,
                inner.y.saturating_add(1),
                inner.width,
                inner.height.saturating_sub(1),
            ),
        );
    } else if rows_height > 0 {
        let entries = panel.entries();
        let start = panel.scroll().min(entries.len());
        let capacity = usize::from(rows_height);
        let end = start.saturating_add(capacity).min(entries.len());
        let half = inner.width / 2;
        let items: Vec<ListItem<'_>> = entries[start..end]
            .iter()
            .map(|entry| {
                let label = columns::fit(&entry.label, half);
                let detail_width = inner.width.saturating_sub(half + 1);
                let detail = columns::fit(&entry.detail, detail_width);
                ListItem::new(Line::from(format!("{label} {detail}")))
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
        frame.render_stateful_widget(list, rows_area, &mut state);
    }

    let footer_area = Rect::new(
        inner.x,
        inner.y.saturating_add(inner.height.saturating_sub(1)),
        inner.width,
        1,
    );
    let footer = if let Some(error) = panel.errors().first() {
        Line::styled(
            columns::fit(&format!("Error: {error}"), inner.width),
            theme.danger_style(),
        )
    } else {
        Line::from(columns::fit(
            "Up/Down/PageUp/PageDown/Home/End navigate; Enter reveals location; Esc closes.",
            inner.width,
        ))
    };
    frame.render_widget(Paragraph::new(footer), footer_area);
}

fn render_archive_panel(frame: &mut Frame<'_>, panel: &ArchivePanel, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), VIRTUAL_PANEL_WIDTH, VIRTUAL_PANEL_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " Archive: {} (Enter open, Esc close) ",
            panel.title()
        ))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let summary = Paragraph::new(Line::from(columns::fit(&panel.summary(), inner.width)));
    frame.render_widget(summary, Rect::new(inner.x, inner.y, inner.width, 1));

    let rows_height = inner.height.saturating_sub(2);
    let rows_area = Rect::new(inner.x, inner.y.saturating_add(1), inner.width, rows_height);

    if panel.rows().is_empty() {
        frame.render_widget(
            Paragraph::new("Archive is empty."),
            Rect::new(
                inner.x,
                inner.y.saturating_add(1),
                inner.width,
                inner.height.saturating_sub(1),
            ),
        );
    } else if rows_height > 0 {
        let entries = panel.rows();
        let start = panel.scroll().min(entries.len());
        let capacity = usize::from(rows_height);
        let end = start.saturating_add(capacity).min(entries.len());
        let half = inner.width / 2;
        let items: Vec<ListItem<'_>> = entries[start..end]
            .iter()
            .map(|row| {
                let marker = if panel.is_marked(&row.relative_path) {
                    "*"
                } else {
                    " "
                };
                let label = columns::fit(&format!("{marker} {}", row.name), half);
                let detail_width = inner.width.saturating_sub(half + 1);
                let detail = columns::fit(&row.detail, detail_width);
                ListItem::new(Line::from(format!("{label} {detail}")))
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
        frame.render_stateful_widget(list, rows_area, &mut state);
    }

    let footer_area = Rect::new(
        inner.x,
        inner.y.saturating_add(inner.height.saturating_sub(1)),
        inner.width,
        1,
    );
    let footer = if let Some(error) = panel.error() {
        Line::styled(
            columns::fit(&format!("Error: {error}"), inner.width),
            theme.danger_style(),
        )
    } else {
        Line::from(columns::fit(
            "Up/Down navigate · Enter open dir · Space mark · Backspace parent · Esc close",
            inner.width,
        ))
    };
    frame.render_widget(Paragraph::new(footer), footer_area);
}

fn render_config_dialog(frame: &mut Frame<'_>, dialog: &ConfigDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), CONFIG_WIDTH, CONFIG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Configuration (Enter apply, Esc cancel) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let footer_height = inner.height.min(2);
    let list_height = inner.height.saturating_sub(footer_height);
    if list_height > 0 {
        let rows = dialog.rows();
        let label_width = rows
            .iter()
            .map(|row| row.label.chars().count())
            .max()
            .unwrap_or(0);
        let cursor = dialog.cursor().min(rows.len().saturating_sub(1));
        let visible_rows = usize::from(list_height);
        let start = cursor
            .saturating_add(1)
            .saturating_sub(visible_rows)
            .min(cursor);
        let end = start.saturating_add(visible_rows).min(rows.len());

        let list_area = Rect::new(inner.x, inner.y, inner.width, list_height);
        let items: Vec<ListItem<'_>> = rows[start..end]
            .iter()
            .map(|row| {
                let line = format!("{:label_width$}: {}", row.label, row.value);
                ListItem::new(columns::fit(&line, list_area.width))
            })
            .collect();

        let mut state = ListState::default();
        state.select(Some(cursor.saturating_sub(start)));
        let list = List::new(items).highlight_style(theme.cursor_style());
        frame.render_stateful_widget(list, list_area, &mut state);
    }

    if footer_height == 0 {
        return;
    }
    let footer_area = Rect::new(
        inner.x,
        inner.y.saturating_add(list_height),
        inner.width,
        footer_height,
    );
    if let Some(error) = dialog.error() {
        frame.render_widget(
            Paragraph::new(error)
                .wrap(Wrap { trim: true })
                .style(theme.notice_style()),
            footer_area,
        );
    } else if footer_height >= 2 {
        frame.render_widget(
            Paragraph::new(
                "Left/Right or Space changes a value.\nSession only; config.toml is not modified.",
            ),
            footer_area,
        );
    } else {
        frame.render_widget(
            Paragraph::new(columns::fit(
                "Left/Right or Space changes a value.",
                footer_area.width,
            )),
            footer_area,
        );
    }
}

fn render_selection_dialog(frame: &mut Frame<'_>, dialog: &SelectionDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), SELECTION_WIDTH, SELECTION_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(dialog.mode().title())
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let footer = match dialog.error() {
        Some(error) => Line::styled(columns::fit(error, inner.width), theme.notice_style()),
        None => Line::from("Visible entries only; marks elsewhere stay unchanged."),
    };
    let lines = vec![
        Line::from(dialog.mode().prompt()),
        Line::from(columns::fit(&format!("> {}_", dialog.input()), inner.width)),
        footer,
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_create_dialog(frame: &mut Frame<'_>, dialog: &CreateDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), CREATE_WIDTH, CREATE_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(dialog.kind().title())
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let footer = match dialog.error() {
        Some(error) => Line::styled(error.to_owned(), theme.notice_style()),
        None => Line::from("The new entry appears in the active panel."),
    };
    let lines = vec![
        Line::from(dialog.kind().prompt()),
        Line::from(columns::fit(&format!("> {}_", dialog.input()), inner.width)),
        footer,
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_confirm_dialog(frame: &mut Frame<'_>, dialog: &ConfirmDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), CONFIRM_WIDTH, CONFIRM_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} (Enter confirm, Esc cancel) ", dialog.title()))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let lines = vec![
        Line::from(dialog.message()),
        Line::from("Enter confirms; Esc changes nothing."),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_sync_dialog(frame: &mut Frame<'_>, dialog: &SyncDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), SYNC_DIALOG_WIDTH, SYNC_DIALOG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let title = match dialog.phase() {
        SyncDialogPhase::Review => format!(
            " Synchronize directories — {} (review plan) ",
            dialog.plan().direction.label()
        ),
        SyncDialogPhase::ConfirmDelete => format!(
            " Confirm permanent deletion — {} ",
            dialog.plan().direction.label()
        ),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(if dialog.is_confirming_delete() {
            theme.danger_style()
        } else {
            theme.panel_border_style(true)
        })
        .title_style(if dialog.is_confirming_delete() {
            theme.danger_style()
        } else {
            theme.panel_title_style(true)
        });
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let plan = dialog.plan();
    let copy_count = plan
        .actions
        .iter()
        .filter(|action| action.kind == SyncChangeKind::Copy)
        .count();
    let update_count = plan
        .actions
        .iter()
        .filter(|action| action.kind == SyncChangeKind::Update)
        .count();
    let delete_count = plan.delete_count();
    let mut body: Vec<Line<'static>> = vec![
        Line::from(format!(
            "Direction: {} (one-way; bidirectional sync is unavailable)",
            plan.direction.label()
        )),
        Line::from(format!("Source: {}", plan.source_root.display())),
        Line::from(format!("Target: {}", plan.target_root.display())),
        Line::from(format!(
            "Plan: {copy_count} copy, {update_count} update, {delete_count} delete; {} conflict(s), {} error(s)",
            plan.conflicts.len(),
            plan.errors.len()
        )),
    ];

    for action in &plan.actions {
        let text = match action.kind {
            SyncChangeKind::Copy | SyncChangeKind::Update => format!(
                "  [{}] {} -> {} ({})",
                action.kind.label(),
                action.source.as_deref().map_or_else(
                    || "<missing source>".to_owned(),
                    |path| path.display().to_string()
                ),
                action.target.display(),
                action.detail
            ),
            SyncChangeKind::Delete => format!(
                "  [delete] {} ({}; permanent)",
                action.target.display(),
                action.detail
            ),
        };
        if action.is_delete() {
            body.push(Line::styled(text, theme.danger_style()));
        } else {
            body.push(Line::from(text));
        }
    }
    for conflict in &plan.conflicts {
        body.push(Line::styled(
            format!(
                "  CONFLICT {}: {} ({} <-> {})",
                conflict.relative_path.display(),
                conflict.detail,
                conflict.left.display(),
                conflict.right.display()
            ),
            theme.danger_style(),
        ));
    }
    for error in &plan.errors {
        body.push(Line::styled(
            format!("  ERROR: {error}"),
            theme.notice_style(),
        ));
    }
    if let Some(error) = dialog.error() {
        body.push(Line::styled(
            format!("  Error: {error}"),
            theme.notice_style(),
        ));
    }

    let mut footer: Vec<Line<'static>> = Vec::new();
    match dialog.phase() {
        SyncDialogPhase::ConfirmDelete => {
            footer.push(Line::from(format!(
                "{delete_count} permanent deletion(s) target the exact path(s) listed above."
            )));
            footer.push(Line::styled(
                "Enter explicitly confirms permanent deletion and applies the plan; Esc refuses and changes nothing."
                    .to_owned(),
                theme.danger_style(),
            ));
        }
        SyncDialogPhase::Review if !plan.is_applicable() => {
            footer.push(Line::styled(
                "Plan cannot be applied: resolve conflicts and errors first. Esc closes without changes."
                    .to_owned(),
                theme.danger_style(),
            ));
        }
        SyncDialogPhase::Review if plan.has_deletions() => {
            footer.push(Line::styled(
                "Permanent deletions are planned. Enter opens the explicit deletion confirmation; Esc cancels without changes."
                    .to_owned(),
                theme.danger_style(),
            ));
        }
        SyncDialogPhase::Review => {
            footer.push(Line::styled(
                "Enter applies this plan; Esc cancels without changes.".to_owned(),
                theme.notice_style(),
            ));
        }
    }

    let height = usize::from(inner.height);
    if footer.len() > height {
        let skip = footer.len() - height;
        footer.drain(..skip);
    }
    let available_body = height.saturating_sub(footer.len());
    if body.len() > available_body {
        if available_body == 0 {
            body.clear();
        } else {
            let shown = available_body.saturating_sub(1);
            let omitted = body.len().saturating_sub(shown);
            body.truncate(shown);
            body.push(Line::styled(
                format!("  ... {omitted} more plan line(s) not shown"),
                theme.notice_style(),
            ));
        }
    }
    body.extend(footer);
    frame.render_widget(Paragraph::new(body).wrap(Wrap { trim: false }), inner);
}

fn render_delete_dialog(frame: &mut Frame<'_>, dialog: &DeleteDialog, theme: Theme) {
    let preferred_height = dialog
        .count()
        .saturating_mul(2)
        .saturating_add(if dialog.recursive() { 11 } else { 9 });
    let height = u16::try_from(preferred_height).unwrap_or(u16::MAX);
    let area = geometry::dialog_area(frame.area(), DELETE_WIDTH, height);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} (Enter confirm, Esc cancel) ", dialog.title()))
        .border_style(theme.danger_style())
        .title_style(theme.danger_style());
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let noun = if dialog.count() == 1 { "item" } else { "items" };
    let mut lines = vec![
        Line::from(format!(
            "{} {noun} will be permanently deleted.",
            dialog.count()
        )),
        Line::from("No trash and no Undo are available."),
        Line::from("Exact target(s):"),
    ];
    for target in dialog.targets() {
        let suffix = if target.recursive {
            " (recursive directory)"
        } else {
            ""
        };
        lines.push(Line::from(format!("  {}{suffix}", target.path.display())));
    }
    if dialog.recursive() {
        lines.push(Line::styled(
            "RECURSIVE DELETE: directories and all their contents will be removed.".to_owned(),
            theme.danger_style(),
        ));
    }
    lines.push(Line::from(
        "Enter confirms permanent deletion; Esc cancels.",
    ));

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_rename_dialog(frame: &mut Frame<'_>, dialog: &RenameDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), TEXT_DIALOG_WIDTH, TEXT_DIALOG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Rename entry ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let footer = match dialog.error() {
        Some(error) => Line::styled(error.to_owned(), theme.notice_style()),
        None => Line::from("Enter renames within the source directory; Esc cancels."),
    };
    let lines = vec![
        Line::from(format!("Source: {}", dialog.source().display())),
        Line::from(format!("New name for {}:", dialog.original_name())),
        Line::from(columns::fit(&format!("> {}_", dialog.input()), inner.width)),
        footer,
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_copy_dialog(frame: &mut Frame<'_>, dialog: &CopyDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), TEXT_DIALOG_WIDTH, TEXT_DIALOG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Copy entry ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let footer = match dialog.error() {
        Some(error) => Line::styled(error.to_owned(), theme.notice_style()),
        None => Line::from("Enter copies next to the source; Esc cancels."),
    };
    let lines = vec![
        Line::from(format!("Source: {}", dialog.source().display())),
        Line::from(format!("Copy {} to name:", dialog.original_name())),
        Line::from(columns::fit(&format!("> {}_", dialog.input()), inner.width)),
        footer,
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_link_dialog(frame: &mut Frame<'_>, dialog: &LinkDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), LINK_DIALOG_WIDTH, LINK_DIALOG_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", dialog.kind().title()))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines = Vec::new();
    match dialog.kind() {
        LinkKind::Symbolic => {
            let target_marker = if dialog.field() == LinkField::Target {
                ">"
            } else {
                " "
            };
            let name_marker = if dialog.field() == LinkField::Name {
                ">"
            } else {
                " "
            };
            lines.push(Line::from(columns::fit(
                &format!("{target_marker} Target: {}_", dialog.target_input()),
                inner.width,
            )));
            lines.push(Line::from(columns::fit(
                &format!("{name_marker} Name:   {}_", dialog.name_input()),
                inner.width,
            )));
            lines.push(Line::from(
                "Tab switches fields; relative or absolute path allowed.",
            ));
        }
        LinkKind::Hard => {
            lines.push(Line::from(format!("Source: {}", dialog.source_name())));
            lines.push(Line::from(columns::fit(
                &format!("> New name: {}_", dialog.name_input()),
                inner.width,
            )));
            lines.push(Line::from(
                "A hard link shares the file data; directories are refused.",
            ));
        }
    }
    match dialog.error() {
        Some(error) => lines.push(Line::styled(error.to_owned(), theme.notice_style())),
        None => lines.push(Line::from(
            "Enter creates the link in the active panel; Esc cancels.",
        )),
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_permission_dialog(frame: &mut Frame<'_>, dialog: &PermissionDialog, theme: Theme) {
    let area = geometry::dialog_area(
        frame.area(),
        PERMISSION_DIALOG_WIDTH,
        PERMISSION_DIALOG_HEIGHT,
    );
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " {} (Enter apply, Esc cancel) ",
            dialog.kind().title()
        ))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines = vec![
        Line::from(columns::fit(
            &format!("Target: {}", dialog.target().display()),
            inner.width,
        )),
        Line::from(columns::fit(
            &format!("Selected: {}", dialog.target_name()),
            inner.width,
        )),
    ];

    match dialog.kind() {
        PermissionKind::Mode => {
            let current = dialog
                .current_permissions()
                .map_or_else(|| "unknown".to_owned(), mode_label);
            lines.push(Line::from(columns::fit(
                &format!("Current permissions: {current}"),
                inner.width,
            )));
            lines.push(Line::from(columns::fit(
                &format!("> Octal mode (0..7777): {}_", dialog.mode_input()),
                inner.width,
            )));
            let preview = dialog.mode_preview().map_or_else(
                || "Enter the new octal mode, e.g. 0644 or 4755.".to_owned(),
                |label| format!("New permissions: {label}"),
            );
            lines.push(Line::from(columns::fit(&preview, inner.width)));
        }
        PermissionKind::Owner => {
            let current = match (dialog.current_uid(), dialog.current_gid()) {
                (Some(uid), Some(gid)) => format!("{uid}:{gid}"),
                _ => "-".to_owned(),
            };
            lines.push(Line::from(columns::fit(
                &format!("Current owner: {current}"),
                inner.width,
            )));
            let uid_marker = if dialog.field() == OwnerField::Uid {
                ">"
            } else {
                " "
            };
            let gid_marker = if dialog.field() == OwnerField::Gid {
                ">"
            } else {
                " "
            };
            lines.push(Line::from(columns::fit(
                &format!("{uid_marker} UID: {}_", dialog.uid_input()),
                inner.width,
            )));
            lines.push(Line::from(columns::fit(
                &format!("{gid_marker} GID: {}_", dialog.gid_input()),
                inner.width,
            )));
            if let Some(preview) = dialog.owner_preview() {
                lines.push(Line::from(columns::fit(
                    &format!("New owner: {preview}"),
                    inner.width,
                )));
            }
            lines.push(Line::from("Tab switches fields; decimal ids only."));
        }
    }
    lines.push(Line::from(
        "A final symlink changes its target, not the link.",
    ));

    match dialog.error() {
        Some(error) => lines.push(Line::styled(
            columns::fit(error, inner.width),
            theme.notice_style(),
        )),
        None => lines.push(Line::from("Enter applies the change; Esc changes nothing.")),
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn render_batch_rename_dialog(frame: &mut Frame<'_>, dialog: &BatchRenameDialog, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), BATCH_RENAME_WIDTH, BATCH_RENAME_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Batch rename (Enter apply, Esc cancel) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines = vec![Line::from(columns::fit(
        &format!(
            "Directory: {} ({} entries)",
            dialog.directory().display(),
            dialog.candidate_count()
        ),
        inner.width,
    ))];

    if dialog.menu_open() {
        lines.push(Line::from("Add rule:"));
        let rules = RuleKind::ALL;
        let rows = usize::from(inner.height).saturating_sub(lines.len() + 2);
        let cursor = dialog.menu_cursor().min(rules.len().saturating_sub(1));
        let start = cursor
            .saturating_add(1)
            .saturating_sub(rows.max(1))
            .min(cursor);
        let end = start.saturating_add(rows.max(1)).min(rules.len());
        for (index, kind) in rules.iter().enumerate().take(end).skip(start) {
            let marker = if index == cursor { ">" } else { " " };
            lines.push(Line::from(columns::fit(
                &format!("{marker} {}", kind.label()),
                inner.width,
            )));
        }
        lines.push(Line::from(
            "Up/Down select; Enter adds the rule; Esc closes the menu.",
        ));
    } else {
        if dialog.rules().is_empty() {
            lines.push(Line::from("Rules: none. Press 'a' to add a rule."));
        } else {
            lines.push(Line::from("Rules (in order):"));
            let rows = usize::from(inner.height).saturating_sub(5);
            let selected = dialog.selected().min(dialog.rules().len() - 1);
            let start = selected
                .saturating_add(1)
                .saturating_sub(rows.max(1))
                .min(selected);
            let end = start.saturating_add(rows.max(1)).min(dialog.rules().len());
            for (index, rule) in dialog.rules().iter().enumerate().take(end).skip(start) {
                let marker = if index == selected { ">" } else { " " };
                lines.push(Line::from(columns::fit(
                    &format!("{marker} {}. {rule}", index + 1),
                    inner.width,
                )));
            }
        }

        if let Some(prompt) = dialog.prompt() {
            lines.push(Line::styled(
                columns::fit(prompt, inner.width),
                theme.notice_style(),
            ));
            lines.push(Line::from(columns::fit(
                &format!("> {}_", dialog.input().unwrap_or("")),
                inner.width,
            )));
        }

        lines.push(Line::from("Preview (old -> new):"));
        match dialog.preview() {
            Ok(plan) => {
                if plan.entries.is_empty() {
                    lines.push(Line::from("  (no candidates)"));
                }
                for entry in &plan.entries {
                    let line = if entry.changed {
                        format!("  {} -> {}", entry.original, entry.target)
                    } else {
                        format!("  {} -> {} (unchanged)", entry.original, entry.target)
                    };
                    lines.push(Line::from(columns::fit(&line, inner.width)));
                }
            }
            Err(error) => {
                lines.push(Line::styled(
                    columns::fit(&error.to_string(), inner.width),
                    theme.notice_style(),
                ));
            }
        }

        match dialog.error() {
            Some(error) => lines.push(Line::styled(
                columns::fit(error, inner.width),
                theme.notice_style(),
            )),
            None => lines.push(Line::from(
                "a add | e edit | d remove | u/j move | Enter apply | Esc cancel",
            )),
        }
    }

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_context_menu(frame: &mut Frame<'_>, menu: &ContextMenu, theme: Theme) {
    let height = u16::try_from(menu.items().len().saturating_add(2)).unwrap_or(u16::MAX);
    let area = geometry::context_menu_area(
        frame.area(),
        menu.anchor_column(),
        menu.anchor_row(),
        CONTEXT_MENU_WIDTH,
        height,
    );
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Actions ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 || menu.items().is_empty() {
        return;
    }

    let rows = usize::from(inner.height);
    let cursor = menu.cursor().min(menu.items().len().saturating_sub(1));
    let start = cursor.saturating_add(1).saturating_sub(rows).min(cursor);
    let end = start.saturating_add(rows).min(menu.items().len());

    let items: Vec<ListItem<'_>> = menu.items()[start..end]
        .iter()
        .map(|item| ListItem::new(columns::fit(&item.display_line(), inner.width)))
        .collect();

    let mut state = ListState::default();
    state.select(Some(cursor.saturating_sub(start)));
    let list = List::new(items).highlight_style(theme.cursor_style());
    frame.render_stateful_widget(list, inner, &mut state);
}

fn render_connections_dialog(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), CONNECTIONS_WIDTH, CONNECTIONS_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Remote connections (Enter connect, Esc close) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let profiles = &app.config().connections.profiles;
    if profiles.is_empty() {
        frame.render_widget(Paragraph::new("No connection profiles configured."), inner);
        return;
    }

    let rows = usize::from(inner.height);
    let cursor = app.connections_cursor().min(profiles.len() - 1);
    let start = if cursor >= rows {
        cursor.saturating_add(1).saturating_sub(rows)
    } else {
        0
    };
    let end = start.saturating_add(rows).min(profiles.len());

    let items: Vec<ListItem<'_>> = profiles[start..end]
        .iter()
        .map(|profile| {
            let line = format!("{}  {}", profile.name, connection_label(profile));
            ListItem::new(columns::fit(&line, inner.width))
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(cursor.saturating_sub(start)));
    let list = List::new(items).highlight_style(theme.cursor_style());
    frame.render_stateful_widget(list, inner, &mut state);
}

fn render_favorites_dialog(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), FAVORITES_WIDTH, FAVORITES_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Favorites (Enter open, Esc close) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let favorites = app.favorites();
    if favorites.is_empty() {
        frame.render_widget(Paragraph::new("No favorite directories configured."), inner);
        return;
    }

    let rows = usize::from(inner.height);
    let cursor = app.favorites_cursor().min(favorites.len() - 1);
    let start = if cursor >= rows {
        cursor.saturating_add(1).saturating_sub(rows)
    } else {
        0
    };
    let end = start.saturating_add(rows).min(favorites.len());

    let items: Vec<ListItem<'_>> = favorites[start..end]
        .iter()
        .map(|favorite| {
            let line = format!("{}  {}", favorite.name, display_path(&favorite.path));
            ListItem::new(columns::fit(&line, inner.width))
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(cursor.saturating_sub(start)));
    let list = List::new(items).highlight_style(theme.cursor_style());
    frame.render_stateful_widget(list, inner, &mut state);
}

fn render_info_dialog(frame: &mut Frame<'_>, app: &App, theme: Theme) {
    let area = geometry::dialog_area(frame.area(), INFO_WIDTH, INFO_HEIGHT);
    if area.width == 0 || area.height == 0 {
        return;
    }

    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" File info (Esc close) ")
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let Some(info) = app.file_info() else {
        frame.render_widget(Paragraph::new("No entry selected."), inner);
        return;
    };

    let label_width = 10usize;
    let value_width = inner
        .width
        .saturating_sub(u16::try_from(label_width + 1).unwrap_or(u16::MAX));
    let lines: Vec<Line<'_>> = info
        .details()
        .into_iter()
        .map(|(label, value)| {
            Line::from(vec![
                Span::styled(
                    format!("{label:<label_width$} "),
                    theme.panel_title_style(true),
                ),
                Span::raw(columns::fit(&value, value_width)),
            ])
        })
        .collect();

    frame.render_widget(Paragraph::new(lines), inner);
}

fn display_path(path: &Path) -> String {
    path.display()
        .to_string()
        .chars()
        .map(|character| {
            if character.is_control() {
                '?'
            } else {
                character
            }
        })
        .collect()
}

fn render_panel(frame: &mut Frame<'_>, area: Rect, id: PanelId, app: &App, theme: Theme) {
    if let Some(preview) = app
        .quick_preview()
        .filter(|preview| preview.target_panel == id)
    {
        render_quick_preview_panel(frame, area, preview, theme);
        return;
    }

    let panel = app.panel(id);
    let active = id == app.active_panel();
    let show_hidden = app.show_hidden();
    let title = match app.panel_connection(id) {
        Some(connection) => format!(" {} [{}] ", id.title(), connection.profile_name),
        None => format!(" {} ", id.title()),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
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

    let slots = columns::layout(inner.width.saturating_sub(2), app.columns());
    let items: Vec<ListItem<'_>> = visible[start..end]
        .iter()
        .map(|entry| {
            ListItem::new(entry_line(
                entry,
                panel.is_marked(&entry.path),
                &slots,
                theme,
            ))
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

fn render_quick_preview_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    preview: &QuickPreview,
    theme: Theme,
) {
    let name = preview.path.file_name().map_or_else(
        || preview.path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" Quick preview: {name} "))
        .border_style(theme.panel_border_style(true))
        .title_style(theme.panel_title_style(true));
    frame.render_widget(block, area);

    let inner = geometry::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let mut lines: Vec<Line<'_>> = Vec::new();
    match &preview.preview {
        Ok(data) => {
            lines.push(Line::from(columns::fit(
                &format!("Path: {}", data.path.display()),
                inner.width,
            )));
            let encoding = data
                .encoding
                .map_or("-", rcommander_search::TextEncoding::label);
            lines.push(Line::from(columns::fit(
                &format!(
                    "Kind: {}  Encoding: {encoding}  Truncated: {}",
                    preview.kind_label(),
                    if data.truncated { "yes" } else { "no" }
                ),
                inner.width,
            )));
            lines.push(Line::from("Esc or the preview shortcut closes this panel."));
            lines.push(Line::from(""));
            for line in data.content.lines() {
                let mut sanitized = String::with_capacity(line.len());
                for character in line.chars() {
                    if character == '\t' {
                        sanitized.push_str("    ");
                    } else if !character.is_control() {
                        sanitized.push(character);
                    }
                }
                lines.push(Line::from(columns::fit(&sanitized, inner.width)));
            }
        }
        Err(error) => {
            lines.push(Line::styled(error.as_str(), theme.danger_style()));
            lines.push(Line::from("Esc or the preview shortcut closes this panel."));
        }
    }

    lines.truncate(usize::from(inner.height));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn entry_line(
    entry: &PanelEntry,
    marked: bool,
    slots: &[ColumnSlot],
    theme: Theme,
) -> Line<'static> {
    let mut spans = vec![if marked {
        Span::styled("* ", theme.mark_style())
    } else {
        Span::raw("  ")
    }];

    let last = slots.len().saturating_sub(1);
    for (index, slot) in slots.iter().enumerate() {
        match slot.column {
            Column::Name => spans.push(Span::styled(
                columns::fit(&entry.name, slot.width),
                theme.entry_style(entry.kind),
            )),
            Column::Size => {
                let label = entry
                    .size
                    .map_or_else(|| "-".to_owned(), columns::size_label);
                spans.push(Span::raw(format!(
                    "{label:>width$}",
                    width = usize::from(slot.width)
                )));
            }
            Column::Date => {
                let label = entry
                    .modified
                    .map_or_else(|| "-".to_owned(), columns::date_label);
                spans.push(Span::raw(format!(
                    "{label:<width$}",
                    width = usize::from(slot.width)
                )));
            }
        }

        if index != last {
            spans.push(Span::raw(" "));
        }
    }

    Line::from(spans)
}

fn placeholder(panel: &Panel, show_hidden: bool) -> Paragraph<'static> {
    let lines = if panel.entries().is_empty() {
        vec![
            Line::from("No directory listing yet."),
            Line::from("Directory loading arrives in stage 2."),
            Line::from("Tab switches panels; Esc quits."),
        ]
    } else if !show_hidden && panel.entries().iter().all(|entry| entry.is_hidden()) {
        vec![
            Line::from("All entries are hidden."),
            Line::from("Alt+H shows hidden files."),
            Line::from("Tab switches panels; Esc quits."),
        ]
    } else {
        vec![
            Line::from("No entries match the filter."),
            Line::from("Ctrl+F edits it; Esc in the prompt cancels."),
            Line::from("Tab switches panels; Esc quits."),
        ]
    };

    Paragraph::new(lines).wrap(Wrap { trim: true })
}

fn status_line(app: &App, theme: Theme) -> Paragraph<'_> {
    let id = app.active_panel();
    let panel = app.panel(id);

    if let Some(line) = app.command_line() {
        let trimmed = line
            .bytes()
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace());
        let label = if trimmed == Some(b'!') {
            " Shell (explicit): "
        } else if app.command_line_with_selection() {
            " Command + files: "
        } else {
            " Command: "
        };
        let mut spans = vec![
            Span::styled(format!(" {} ", id.title()), theme.panel_title_style(true)),
            Span::styled(label, theme.panel_title_style(true)),
            Span::raw(line.display_before_cursor()),
            Span::raw("_"),
            Span::raw(line.display_after_cursor()),
            Span::raw("  Enter run · Tab complete · Esc/Ctrl+C cancel"),
        ];
        if app.is_read_only() {
            spans.push(Span::styled(
                format!(" · {READ_ONLY_WARNING}"),
                theme.notice_style(),
            ));
        }
        return Paragraph::new(Line::from(spans));
    }

    if app.filter_editing() {
        let spans = vec![
            Span::styled(format!(" {} ", id.title()), theme.panel_title_style(true)),
            Span::styled(" Filter: ", theme.panel_title_style(true)),
            Span::raw(panel.filter().to_owned()),
            Span::raw("_"),
            Span::raw(format!(
                "  {} match · Enter apply · Esc cancel",
                panel.visible_len(app.show_hidden())
            )),
        ];

        return Paragraph::new(Line::from(spans));
    }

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

    if app.is_read_only() {
        spans.push(Span::styled(
            format!(" · {READ_ONLY_WARNING}"),
            theme.notice_style(),
        ));
    }

    if app.running_as_root() {
        spans.push(Span::styled(" · ROOT", theme.notice_style()));
    }

    if panel.marked_count() > 0 {
        spans.push(Span::raw(format!(" · {} marked", panel.marked_count())));
    }

    if let Some(connection) = app.panel_connection(id) {
        spans.push(Span::raw(format!(" · remote {}", connection.profile_name)));
    }

    if let Some(transfer) = app.transfer() {
        spans.push(Span::styled(
            format!(" · {}", transfer.summary()),
            if transfer.error().is_some() {
                theme.notice_style()
            } else {
                theme.panel_title_style(true)
            },
        ));
    }

    let paused = app.paused_transfer_count();
    let queued = app.queued_transfer_count();
    if paused > 0 || queued > 0 {
        let mut parts = Vec::new();
        if paused > 0 {
            parts.push(format!("{paused} paused"));
        }
        if queued > 0 {
            parts.push(format!("{queued} queued"));
        }
        spans.push(Span::raw(format!(" · queue: {}", parts.join(", "))));
    }

    if let Some(notice) = app.notice() {
        // Keep notices visible on narrow terminals. Read-only and transfer
        // state above remain visible; optional directory metadata can wait.
        spans.push(Span::styled(format!("  {notice}"), theme.notice_style()));
    } else {
        if app.git_status_directory().is_some() {
            let label = app
                .git_status()
                .map(GitStatusState::label)
                .unwrap_or("git checking");
            spans.push(Span::raw(format!(" · {label}")));
        }

        if app.show_hidden() {
            spans.push(Span::raw(" · hidden shown"));
        }

        spans.push(Span::raw(format!(" · sort {}", panel.sort_key().label())));

        if !panel.filter().is_empty() {
            spans.push(Span::raw(format!(" · filter \"{}\"", panel.filter())));
        }

        if let Some(path) = panel.current_directory() {
            spans.push(Span::raw(format!(" · {}", display_path(path))));
        }

        spans.push(Span::raw("  Space mark · Alt+S sort · Ctrl+F filter"));
    }

    Paragraph::new(Line::from(spans))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::{Color, Modifier};
    use rcommander_config::{Action, Config, KeyProfile};
    use rcommander_core::CoreError;

    use super::*;
    use crate::app::{FavoriteDirectory, ShellOptions};
    use crate::git_status_worker::GitStatusOutcome;
    use crate::input::{
        CommandLineInput, ConfigDialogInput, FilterInput, PaletteInput, PointerEvent, PointerKind,
        SearchInput, VirtualPanelInput,
    };
    use crate::panel::PanelEntry;
    use crate::theme::EntryKind;
    use rcommander_archive::{CreationOptions, create_zip_archive};
    use tempfile::TempDir;

    const WIDTH: u16 = 80;
    const HEIGHT: u16 = 24;
    const STATUS_ROW: u16 = HEIGHT - 1;

    fn draw(app: &App, theme: Theme) -> Buffer {
        draw_sized(app, theme, WIDTH, HEIGHT)
    }

    fn draw_sized(app: &App, theme: Theme, width: u16, height: u16) -> Buffer {
        let backend = TestBackend::new(width, height);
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
        assert!(status.contains("sort name"), "status: {status}");
        assert!(status.contains("Ctrl+F filter"), "status: {status}");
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
        app.handle_action(Action::Run);

        let buffer = draw(&app, Theme::new(true));
        let status = row_text(&buffer, STATUS_ROW);

        assert!(status.contains("executable"), "status: {status}");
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

    #[test]
    fn entries_render_in_sorted_order_with_directories_first() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("beta.txt", EntryKind::Regular),
            PanelEntry::new("zdir", EntryKind::Directory),
            PanelEntry::new("Alpha.txt", EntryKind::Regular),
        ]);

        let buffer = draw(&app, Theme::new(true));

        let (_, dir_y) = position_of(&buffer, "zdir");
        let (_, alpha_y) = position_of(&buffer, "Alpha.txt");
        let (_, beta_y) = position_of(&buffer, "beta.txt");

        assert!(dir_y < alpha_y, "directories belong first");
        assert!(alpha_y < beta_y, "names are sorted case-insensitively");
    }

    #[test]
    fn size_and_date_columns_render_known_metadata() {
        let mut app = App::with_options(ShellOptions {
            columns: vec![Column::Name, Column::Size, Column::Date],
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("report", EntryKind::Regular)
                .with_size(1536)
                .with_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_040),
                ),
        ]);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("report"), "buffer: {rendered}");
        assert!(rendered.contains("1.5 KiB"), "buffer: {rendered}");
        assert!(rendered.contains("2024-02-29 12:34"), "buffer: {rendered}");
    }

    #[test]
    fn missing_metadata_is_rendered_as_a_dash() {
        let mut app = App::with_options(ShellOptions {
            columns: vec![Column::Name, Column::Size, Column::Date],
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("nodata", EntryKind::Regular)]);

        let buffer = draw(&app, Theme::new(true));
        let row = row_text(&buffer, 1);

        assert!(row.contains("nodata"), "row: {row}");
        assert!(row.matches('-').count() >= 2, "row: {row}");
    }

    #[test]
    fn configuring_name_only_hides_metadata_columns() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("report", EntryKind::Regular)
                .with_size(1536)
                .with_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_040),
                ),
        ]);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("report"), "buffer: {rendered}");
        assert!(!rendered.contains("1.5 KiB"), "buffer: {rendered}");
        assert!(!rendered.contains("2024-02-29"), "buffer: {rendered}");
    }

    #[test]
    fn narrow_panels_drop_metadata_columns_before_the_name() {
        let mut app = App::with_options(ShellOptions {
            columns: vec![Column::Name, Column::Size, Column::Date],
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("report", EntryKind::Regular).with_size(1536),
        ]);

        let buffer = draw_sized(&app, Theme::new(true), 30, 10);
        let rendered = text(&buffer);

        assert!(rendered.contains("report"), "buffer: {rendered}");
        assert!(!rendered.contains("1.5 KiB"), "buffer: {rendered}");
    }

    #[test]
    fn sort_indicator_reflects_the_cycle() {
        let mut app = app_with(&["one"]);
        app.handle_action(Action::CycleSort);

        let buffer = draw(&app, Theme::new(true));

        assert!(row_text(&buffer, STATUS_ROW).contains("sort size"));
    }

    #[test]
    fn filter_prompt_replaces_the_status_line() {
        let mut app = app_with(&["alpha", "beta"]);
        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('b'));

        let buffer = draw(&app, Theme::new(true));
        let status = row_text(&buffer, STATUS_ROW);

        assert!(status.contains("Filter:"), "status: {status}");
        assert!(status.contains("b_"), "status: {status}");
        assert!(status.contains("1 match"), "status: {status}");
        assert!(status.contains("Enter apply"), "status: {status}");
    }

    #[test]
    fn applied_filter_limits_rows_and_is_shown_in_the_status_line() {
        let mut app = app_with(&["alpha", "beta"]);
        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('b'));
        app.handle_filter_input(FilterInput::Confirm);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);
        let status = row_text(&buffer, STATUS_ROW);

        assert!(rendered.contains("beta"), "buffer: {rendered}");
        assert!(!rendered.contains("alpha"), "buffer: {rendered}");
        assert!(status.contains("filter \"b\""), "status: {status}");
    }

    #[test]
    fn filter_without_matches_explains_the_empty_panel() {
        let mut app = app_with(&["alpha", "beta"]);
        app.handle_action(Action::QuickFilter);
        app.handle_filter_input(FilterInput::Char('z'));
        app.handle_filter_input(FilterInput::Confirm);

        let buffer = draw(&app, Theme::new(true));

        assert!(
            text(&buffer).contains("No entries match the filter."),
            "buffer: {}",
            text(&buffer)
        );
    }

    #[test]
    fn status_line_shows_the_current_directory() {
        let mut app = app_with(&["one"]);
        app.panel_mut(PanelId::Left).visit_directory("/tmp/work");

        let buffer = draw(&app, Theme::new(true));

        assert!(
            row_text(&buffer, STATUS_ROW).contains("/tmp/work"),
            "status: {}",
            row_text(&buffer, STATUS_ROW)
        );
    }

    #[test]
    fn favorites_overlay_lists_labels_and_paths() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![
                FavoriteDirectory {
                    name: "Projects".to_owned(),
                    path: PathBuf::from("/tmp/projects"),
                },
                FavoriteDirectory {
                    name: "Logs".to_owned(),
                    path: PathBuf::from("/var/log"),
                },
            ],
            ..ShellOptions::default()
        });
        app.handle_action(Action::ShowFavorites);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("Favorites (Enter open, Esc close)"));
        assert!(rendered.contains("Projects"), "buffer: {rendered}");
        assert!(rendered.contains("/tmp/projects"), "buffer: {rendered}");
        assert!(rendered.contains("Logs"), "buffer: {rendered}");
    }

    #[test]
    fn favorites_overlay_moves_the_highlight_and_closes_after_choice() {
        let mut app = App::with_options(ShellOptions {
            favorites: vec![
                FavoriteDirectory {
                    name: "Projects".to_owned(),
                    path: PathBuf::from("/tmp/projects"),
                },
                FavoriteDirectory {
                    name: "Logs".to_owned(),
                    path: PathBuf::from("/var/log"),
                },
            ],
            ..ShellOptions::default()
        });
        app.handle_action(Action::ShowFavorites);
        app.handle_action(Action::MoveDown);

        let buffer = draw(&app, Theme::new(true));
        let (log_x, log_y) = position_of(&buffer, "Logs");
        assert!(
            buffer[(log_x, log_y)].modifier.contains(Modifier::REVERSED),
            "selected favorite must be highlighted"
        );

        app.handle_action(Action::Open);
        let buffer = draw(&app, Theme::new(true));

        assert!(!text(&buffer).contains("Favorites (Enter open"));
        assert!(row_text(&buffer, STATUS_ROW).contains("/var/log"));
    }

    #[test]
    fn file_info_overlay_shows_metadata_and_closes_on_cancel() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory("/tmp");
        app.panel_mut(PanelId::Left).set_entries(vec![
            PanelEntry::new("report.txt", EntryKind::Regular)
                .with_size(1536)
                .with_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_709_210_040),
                ),
        ]);
        app.handle_action(Action::FileInfo);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("File info (Esc close)"));
        assert!(rendered.contains("report.txt"), "buffer: {rendered}");
        assert!(rendered.contains("regular file"), "buffer: {rendered}");
        assert!(rendered.contains("1.5 KiB"), "buffer: {rendered}");
        assert!(rendered.contains("2024-02-29 12:34"), "buffer: {rendered}");
        assert!(rendered.contains("txt"), "buffer: {rendered}");
        assert!(rendered.contains("/tmp"), "buffer: {rendered}");

        app.handle_action(Action::Cancel);
        let buffer = draw(&app, Theme::new(true));

        assert!(!text(&buffer).contains("File info (Esc close)"));
        assert!(!app.is_quitting());
    }

    #[test]
    fn file_info_on_empty_panel_leaves_an_honest_notice() {
        let mut app = App::new();
        app.handle_action(Action::FileInfo);

        let buffer = draw(&app, Theme::new(true));

        assert!(!text(&buffer).contains("File info (Esc close)"));
        assert!(
            row_text(&buffer, STATUS_ROW).contains("No entry selected"),
            "status: {}",
            row_text(&buffer, STATUS_ROW)
        );
    }

    #[test]
    fn palette_overlay_shows_query_commands_and_shortcuts() {
        let mut app = app_with(&["alpha"]);
        app.handle_action(Action::CommandPalette);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(
            rendered.contains("Command palette (Enter run, Esc close)"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("> _"), "buffer: {rendered}");
        assert!(rendered.contains("add to archive"), "buffer: {rendered}");
        assert!(rendered.contains("Alt+Shift+A"), "buffer: {rendered}");

        app.handle_palette_input(PaletteInput::Char('s'));
        app.handle_palette_input(PaletteInput::Char('o'));
        app.handle_palette_input(PaletteInput::Char('r'));
        app.handle_palette_input(PaletteInput::Char('t'));
        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);
        assert!(rendered.contains("> sort_"), "buffer: {rendered}");
        assert!(rendered.contains("cycle sort"), "buffer: {rendered}");
    }

    #[test]
    fn palette_without_matches_explains_the_empty_list_and_closes_on_escape() {
        let mut app = app_with(&["alpha"]);
        app.handle_action(Action::CommandPalette);
        for character in "zzzz".chars() {
            app.handle_palette_input(PaletteInput::Char(character));
        }

        let buffer = draw(&app, Theme::new(true));

        assert!(
            text(&buffer).contains("No matching commands."),
            "buffer: {}",
            text(&buffer)
        );

        app.handle_palette_input(PaletteInput::Cancel);
        let buffer = draw(&app, Theme::new(true));
        assert!(!text(&buffer).contains("Command palette"));
        assert!(!app.is_quitting());
    }

    #[test]
    fn context_menu_renders_entry_actions_at_the_pointer() {
        let mut app = app_with(&["alpha", "beta"]);
        app.handle_pointer(
            PointerEvent {
                column: 6,
                row: 2,
                kind: PointerKind::ContextMenu,
            },
            Rect::new(0, 0, WIDTH, HEIGHT),
        );

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains(" Actions "), "buffer: {rendered}");
        assert!(rendered.contains("open"), "buffer: {rendered}");
        assert!(rendered.contains("toggle selection"), "buffer: {rendered}");
        assert!(rendered.contains("file info"), "buffer: {rendered}");
        assert_eq!(app.panel(PanelId::Left).cursor(), 1);
        let menu = app.context_menu().expect("menu");
        assert_eq!((menu.anchor_column(), menu.anchor_row()), (6, 2));
    }

    #[test]
    fn custom_actions_render_in_the_palette_and_context_menu() {
        let mut config = Config::default();
        config.custom_actions.entries = vec![rcommander_config::CustomAction {
            id: "inspect".to_owned(),
            label: "Inspect selected".to_owned(),
            program: "tool".to_owned(),
            args: vec!["{path}".to_owned()],
        }];
        config.context_menus.entries = vec![rcommander_config::ContextMenuItem {
            action: "inspect".to_owned(),
            context: rcommander_config::MenuContext::File,
        }];
        let config =
            Config::from_toml_str(&config.to_toml_string().expect("serializes")).expect("valid");
        let mut app = App::with_options(ShellOptions {
            config: config.clone(),
            keymap: config.keymap().expect("keymap"),
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("alpha", EntryKind::Regular)]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));

        app.handle_action(Action::CommandPalette);
        for character in "inspect".chars() {
            app.handle_palette_input(PaletteInput::Char(character));
        }
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Inspect selected"), "palette: {rendered}");
        app.handle_palette_input(PaletteInput::Cancel);

        app.handle_pointer(
            PointerEvent {
                column: 6,
                row: 1,
                kind: PointerKind::ContextMenu,
            },
            Rect::new(0, 0, WIDTH, HEIGHT),
        );
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Inspect selected"),
            "context menu: {rendered}"
        );
        assert!(
            rendered.contains("toggle selection"),
            "default entries remain: {rendered}"
        );
    }

    #[test]
    fn context_menu_near_the_edge_stays_inside_the_terminal() {
        let mut app = app_with(&["alpha", "beta"]);
        app.handle_pointer(
            PointerEvent {
                column: 10,
                row: 20,
                kind: PointerKind::ContextMenu,
            },
            Rect::new(0, 0, WIDTH, HEIGHT),
        );

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains(" Actions "), "buffer: {rendered}");
        assert!(rendered.contains("open"), "buffer: {rendered}");
    }

    #[test]
    fn palette_fits_tiny_terminals_without_panicking() {
        let mut app = App::new();
        app.handle_action(Action::CommandPalette);

        let buffer = draw_sized(&app, Theme::new(true), 12, 3);

        assert!(text(&buffer).contains("Command"));
    }
    #[test]
    fn config_dialog_overlay_shows_settings_values_and_session_scope() {
        let mut app = App::new();
        app.handle_action(Action::ConfigDialog);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(
            rendered.contains("Configuration (Enter apply, Esc cancel)"),
            "buffer: {rendered}"
        );
        for expected in [
            "Show hidden files: no",
            "Confirm delete",
            "Sort by",
            "Size column",
            "Date column",
            "Key profile",
            "default",
            "config.toml is not modified",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected:?}: {rendered}"
            );
        }
    }

    #[test]
    fn config_dialog_renders_edited_values_and_validation_errors() {
        let mut app = App::new();
        app.handle_action(Action::ConfigDialog);
        app.handle_config_dialog_input(ConfigDialogInput::ChangeForward);

        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Show hidden files: yes"),
            "buffer: {rendered}"
        );

        let mut config = Config::default();
        config.keybindings.profile = KeyProfile::Mc;
        config.keybindings.toggle_hidden = "F1".to_owned();
        let mut invalid = App::with_options(ShellOptions {
            config,
            ..ShellOptions::default()
        });
        invalid.handle_action(Action::ConfigDialog);
        invalid.handle_config_dialog_input(ConfigDialogInput::End);
        invalid.handle_config_dialog_input(ConfigDialogInput::ChangeForward);

        let rendered = text(&draw(&invalid, Theme::new(true)));
        assert!(
            rendered.contains("keybindings.toggle_hidden"),
            "buffer: {rendered}"
        );
        assert!(!rendered.contains("config.toml is not modified"));
    }

    #[test]
    fn config_dialog_fits_tiny_terminals_without_panicking() {
        let mut app = App::new();
        app.handle_action(Action::ConfigDialog);

        let buffer = draw_sized(&app, Theme::new(true), 12, 3);

        assert!(
            text(&buffer).contains("Config"),
            "buffer: {}",
            text(&buffer)
        );
    }
    #[test]
    fn selection_dialog_renders_mode_input_and_hint() {
        let mut app = app_with(&["a.txt"]);
        app.handle_action(rcommander_config::Action::SelectByMask);
        for character in "*.txt".chars() {
            app.handle_selection_input(crate::input::FilterInput::Char(character));
        }

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("Select by mask"), "buffer: {rendered}");
        assert!(rendered.contains("*.txt_"), "buffer: {rendered}");
        assert!(
            rendered.contains("Visible entries only"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn selection_dialog_renders_validation_errors() {
        let mut app = app_with(&["a.txt"]);
        app.handle_action(rcommander_config::Action::SelectByRegex);
        app.handle_selection_input(crate::input::FilterInput::Char('['));
        app.handle_selection_input(crate::input::FilterInput::Confirm);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("Select by regex"), "buffer: {rendered}");
        assert!(rendered.contains("Invalid regex"), "buffer: {rendered}");
    }

    #[test]
    fn create_dialog_renders_kind_input_and_hint() {
        let mut app = app_with(&["a.txt"]);
        app.handle_action(rcommander_config::Action::CreateDirectory);
        for character in "new dir".chars() {
            app.handle_create_input(crate::input::FilterInput::Char(character));
        }

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("New directory"), "buffer: {rendered}");
        assert!(rendered.contains("new dir_"), "buffer: {rendered}");
        assert!(
            rendered.contains("appears in the active panel"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn create_dialog_renders_validation_errors() {
        let mut app = app_with(&["a.txt"]);
        app.handle_action(rcommander_config::Action::CreateFile);
        for character in "sub/file".chars() {
            app.handle_create_input(crate::input::FilterInput::Char(character));
        }
        app.handle_create_input(crate::input::FilterInput::Confirm);

        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);

        assert!(rendered.contains("New file"), "buffer: {rendered}");
        assert!(rendered.contains("Invalid name"), "buffer: {rendered}");
    }

    fn app_with_file(directory: &str, name: &str) -> App {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory(directory);
        let mut entry = PanelEntry::new(name, EntryKind::Regular);
        entry.path = PathBuf::from(directory).join(name);
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app
    }

    #[test]
    fn rename_dialog_renders_source_input_and_hint() {
        let mut app = app_with_file("/dir", "old.txt");
        app.handle_action(Action::Rename);
        for character in "new.txt".chars() {
            app.handle_rename_input(FilterInput::Char(character));
        }

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(rendered.contains("Rename entry"), "buffer: {rendered}");
        assert!(rendered.contains("/dir/old.txt"), "buffer: {rendered}");
        assert!(rendered.contains("> new.txt_"), "buffer: {rendered}");
        assert!(
            rendered.contains("Enter renames within the source directory"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn batch_rename_dialog_renders_rules_preview_and_errors() {
        let mut app = app_with_file("/dir", "Žlutá fotka 1.jpg");
        app.handle_action(Action::BatchRename);
        // Strip diacritics (7), spaces to hyphens (8), prefix (0).
        for (down, text) in [(7, None), (8, None), (0, Some("web_"))] {
            app.handle_batch_rename_input(crate::input::BatchRenameInput::Char('a'));
            for _ in 0..down {
                app.handle_batch_rename_input(crate::input::BatchRenameInput::Down);
            }
            app.handle_batch_rename_input(crate::input::BatchRenameInput::Confirm);
            if let Some(text) = text {
                for character in text.chars() {
                    app.handle_batch_rename_input(crate::input::BatchRenameInput::Char(character));
                }
                app.handle_batch_rename_input(crate::input::BatchRenameInput::Confirm);
            }
        }

        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Batch rename"), "buffer: {rendered}");
        assert!(rendered.contains("Rules (in order)"), "buffer: {rendered}");
        assert!(
            rendered.contains("Žlutá fotka 1.jpg -> web_Zluta-fotka-1.jpg"),
            "buffer: {rendered}"
        );

        let mut collision = app_with_file("/dir", "a.txt");
        let mut other = PanelEntry::new("b.txt", EntryKind::Regular);
        other.path = PathBuf::from("/dir/b.txt");
        let mut first = PanelEntry::new("a.txt", EntryKind::Regular);
        first.path = PathBuf::from("/dir/a.txt");
        collision
            .panel_mut(PanelId::Left)
            .set_entries(vec![first, other]);
        collision.handle_action(Action::BatchRename);
        collision.handle_batch_rename_input(crate::input::BatchRenameInput::Char('a'));
        for _ in 0..3 {
            collision.handle_batch_rename_input(crate::input::BatchRenameInput::Down);
        }
        collision.handle_batch_rename_input(crate::input::BatchRenameInput::Confirm);
        for character in "a=>b".chars() {
            collision.handle_batch_rename_input(crate::input::BatchRenameInput::Char(character));
        }
        collision.handle_batch_rename_input(crate::input::BatchRenameInput::Confirm);
        let rendered = text(&draw(&collision, Theme::new(true)));
        assert!(rendered.contains("already exists"), "buffer: {rendered}");
    }

    #[test]
    fn batch_rename_dialog_fits_tiny_terminals_without_panicking() {
        let mut app = app_with_file("/dir", "a.txt");
        app.handle_action(Action::BatchRename);
        let buffer = draw_sized(&app, Theme::new(true), 20, 6);
        assert!(!text(&buffer).is_empty());
    }

    #[test]
    fn rename_dialog_renders_validation_errors() {
        let mut app = app_with_file("/dir", "old.txt");
        app.handle_action(Action::Rename);
        for character in "sub/new.txt".chars() {
            app.handle_rename_input(FilterInput::Char(character));
        }
        app.handle_rename_input(FilterInput::Confirm);

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(rendered.contains("Invalid name"), "buffer: {rendered}");
    }

    #[test]
    fn copy_dialog_renders_source_input_and_hint() {
        let mut app = app_with_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);
        for character in "copy.txt".chars() {
            app.handle_copy_input(FilterInput::Char(character));
        }

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(rendered.contains("Copy entry"), "buffer: {rendered}");
        assert!(rendered.contains("/dir/orig.txt"), "buffer: {rendered}");
        assert!(rendered.contains("> copy.txt_"), "buffer: {rendered}");
        assert!(
            rendered.contains("Enter copies next to the source"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn replacement_confirmation_renders_exact_target_and_cancel_shows_reason() {
        let mut app = app_with_file("/dir", "orig.txt");
        app.handle_action(Action::Copy);
        for character in "taken.txt".chars() {
            app.handle_copy_input(FilterInput::Char(character));
        }
        app.handle_copy_input(FilterInput::Confirm);
        let request = app.take_copy_request().expect("copy request");
        let error = CoreError::io(
            "/dir/taken.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_copy(&request, Err(error));

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Replace existing entry? (Enter confirm, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("/dir/taken.txt"), "buffer: {rendered}");
        assert!(rendered.contains("/dir/orig.txt"), "buffer: {rendered}");

        app.handle_confirm_input(FilterInput::Cancel);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Copy entry"), "buffer: {rendered}");
        assert!(
            rendered.contains("Replacement cancelled; nothing was changed."),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn move_confirmation_renders_exact_source_and_target_and_cancel_notice() {
        let mut app = App::new();
        app.start_both(Path::new("/from"));
        let _ = app.take_listing_requests();
        app.panel_mut(PanelId::Right)
            .visit_directory(Path::new("/to"));
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("orig.txt", EntryKind::Regular);
        entry.path = PathBuf::from("/from/orig.txt");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app.handle_action(Action::Move);
        let request = app.take_move_request().expect("move request");
        let error = CoreError::io(
            "/to/orig.txt",
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        );
        app.finish_move(&request, Err(error));

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Replace existing entry? (Enter confirm, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("/to/orig.txt"), "buffer: {rendered}");
        assert!(rendered.contains("/from/orig.txt"), "buffer: {rendered}");

        app.handle_confirm_input(FilterInput::Cancel);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Move cancelled; nothing was changed."),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn delete_confirmation_renders_count_target_and_permanent_warning() {
        let mut app = app_with_file("/dir", "gone.txt");
        app.handle_action(Action::Delete);

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Permanently delete 1 item? (Enter confirm, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("1 item will be permanently deleted."),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("No trash and no Undo are available."),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("/dir/gone.txt"), "buffer: {rendered}");
        assert!(
            rendered.contains("Enter confirms permanent deletion; Esc cancels."),
            "buffer: {rendered}"
        );

        app.handle_delete_input(FilterInput::Cancel);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Deletion cancelled; nothing was deleted."),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn delete_confirmation_highlights_recursive_directory_removal() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory("/dir");
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("tree", EntryKind::Directory);
        entry.path = PathBuf::from("/dir/tree");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app.handle_action(Action::Delete);

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Permanently delete 1 item? (Enter confirm, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("/dir/tree (recursive directory)"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("RECURSIVE DELETE"),
            "recursive deletion must be explicitly highlighted: {rendered}"
        );
    }

    #[test]
    fn symbol_link_dialog_renders_both_fields_and_hint() {
        let mut app = app_with_file("/dir", "ignored.txt");
        app.handle_action(Action::Symlink);
        for character in "target.txt".chars() {
            app.handle_link_input(crate::input::LinkInput::Char(character));
        }
        app.handle_link_input(crate::input::LinkInput::NextField);
        for character in "alias".chars() {
            app.handle_link_input(crate::input::LinkInput::Char(character));
        }

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Create symbolic link"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("Target: target.txt_"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("Name:   alias_"), "buffer: {rendered}");
        assert!(
            rendered.contains("Tab switches fields"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn hard_link_dialog_renders_source_and_validation_error() {
        let mut app = app_with_file("/dir", "orig.txt");
        app.handle_action(Action::Hardlink);
        app.handle_link_input(crate::input::LinkInput::Confirm);

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(rendered.contains("Create hard link"), "buffer: {rendered}");
        assert!(rendered.contains("Source: orig.txt"), "buffer: {rendered}");
        assert!(rendered.contains("Invalid name"), "buffer: {rendered}");
    }

    #[test]
    fn chmod_dialog_renders_current_and_resulting_permissions() {
        let mut app = app_with_file("/dir", "file.txt");
        let mut entry = PanelEntry::new("file.txt", EntryKind::Regular)
            .with_permissions(0o644)
            .with_owner(1000, 1000);
        entry.path = PathBuf::from("/dir/file.txt");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.handle_action(Action::Chmod);
        for character in "0640".chars() {
            app.handle_permission_input(crate::input::PermissionInput::Char(character));
        }

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Change permissions (Enter apply, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("/dir/file.txt"), "buffer: {rendered}");
        assert!(
            rendered.contains("Current permissions: 0644 (rw-r--r--)"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("> Octal mode (0..7777): 0640_"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("New permissions: 0640 (rw-r-----)"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("final symlink changes its target"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn chown_dialog_renders_current_owner_fields_and_preview() {
        let mut app = app_with_file("/dir", "file.txt");
        let mut entry = PanelEntry::new("file.txt", EntryKind::Regular)
            .with_permissions(0o600)
            .with_owner(1000, 1000);
        entry.path = PathBuf::from("/dir/file.txt");
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.handle_action(Action::Chown);
        app.handle_permission_input(crate::input::PermissionInput::Char('0'));
        app.handle_permission_input(crate::input::PermissionInput::NextField);
        for character in "1234".chars() {
            app.handle_permission_input(crate::input::PermissionInput::Char(character));
        }

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Change owner (Enter apply, Esc cancel)"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("/dir/file.txt"), "buffer: {rendered}");
        assert!(
            rendered.contains("Current owner: 1000:1000"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("UID: 0_"), "buffer: {rendered}");
        assert!(rendered.contains("> GID: 1234_"), "buffer: {rendered}");
        assert!(rendered.contains("New owner: 0:1234"), "buffer: {rendered}");
        assert!(
            rendered.contains("Tab switches fields; decimal ids only."),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn permission_dialogs_render_validation_errors() {
        let mut app = app_with_file("/dir", "file.txt");
        app.handle_action(Action::Chmod);
        for character in "888".chars() {
            app.handle_permission_input(crate::input::PermissionInput::Char(character));
        }
        app.handle_permission_input(crate::input::PermissionInput::Confirm);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Invalid mode"), "buffer: {rendered}");

        let mut app = app_with_file("/dir", "file.txt");
        app.handle_action(Action::Chown);
        app.handle_permission_input(crate::input::PermissionInput::Confirm);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Invalid UID"), "buffer: {rendered}");
    }

    #[test]
    fn broken_link_confirmation_renders_exact_paths() {
        let mut app = app_with_file("/dir", "ignored.txt");
        app.handle_action(Action::Symlink);
        for character in "missing".chars() {
            app.handle_link_input(crate::input::LinkInput::Char(character));
        }
        app.handle_link_input(crate::input::LinkInput::NextField);
        for character in "broken".chars() {
            app.handle_link_input(crate::input::LinkInput::Char(character));
        }
        app.handle_link_input(crate::input::LinkInput::Confirm);
        let request = app.take_link_request().expect("request");
        app.finish_link(
            &request,
            Err(rcommander_core::CoreError::dangling_symlink(Path::new(
                "missing",
            ))),
        );

        let rendered = text(&draw(&app, Theme::new(true)));

        assert!(
            rendered.contains("Create broken symbolic link?"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("missing"), "buffer: {rendered}");
        assert!(rendered.contains("/dir/broken"), "buffer: {rendered}");
    }

    #[test]
    fn search_dialog_renders_modes_fields_and_validation_errors() {
        let mut app = App::new();
        app.start_both(std::path::Path::new("/work"));
        let _ = app.take_listing_requests();
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app.handle_action(Action::Search);
        for character in "report".chars() {
            app.handle_search_input(SearchInput::Char(character));
        }
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Search - Name"), "buffer: {rendered}");
        assert!(rendered.contains("report_"), "buffer: {rendered}");
        assert!(rendered.contains("[x] Recursive"), "buffer: {rendered}");
        assert!(
            rendered.contains("[ ] Include hidden"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("Tab switches fields"),
            "buffer: {rendered}"
        );

        app.handle_search_input(SearchInput::NextMode);
        app.handle_search_input(SearchInput::NextMode);
        app.handle_search_input(SearchInput::NextMode);
        app.handle_search_input(SearchInput::Char('['));
        app.handle_search_input(SearchInput::Run);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Search - Regex"), "buffer: {rendered}");
        assert!(rendered.contains("Error:"), "buffer: {rendered}");
        assert!(rendered.contains("Invalid regex"), "buffer: {rendered}");
    }

    #[test]
    fn virtual_panel_renders_results_cursor_errors_and_empty_state() {
        let mut app = app_with(&["a.txt"]);
        app.apply_search_outcome(crate::SearchOutcome {
            title: "Name".to_owned(),
            entries: vec![
                crate::ResultEntry::new(PathBuf::from("/work/alpha.txt"), "alpha.txt", "12 B"),
                crate::ResultEntry::new(PathBuf::from("/work/beta.txt"), "beta.txt", "34 B"),
            ],
            summary: "2 result(s)".to_owned(),
            errors: Vec::new(),
        });
        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);
        assert!(rendered.contains("Results: Name"), "buffer: {rendered}");
        assert!(rendered.contains("2 result(s)"), "buffer: {rendered}");
        assert!(rendered.contains("alpha.txt"), "buffer: {rendered}");
        assert!(rendered.contains("beta.txt"), "buffer: {rendered}");
        let (_, row) = position_of(&buffer, "alpha.txt");
        assert!(
            buffer[(0, row)].modifier.contains(Modifier::BOLD)
                || row_text(&buffer, row).contains("alpha.txt"),
            "row: {}",
            row_text(&buffer, row)
        );

        app.handle_virtual_panel_input(VirtualPanelInput::Down);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Enter open location"),
            "buffer: {rendered}"
        );

        app.apply_search_outcome(crate::SearchOutcome {
            title: "Regex".to_owned(),
            entries: Vec::new(),
            summary: "0 result(s)".to_owned(),
            errors: vec!["invalid pattern '[' at /work".to_owned()],
        });
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("No results."), "buffer: {rendered}");
        assert!(
            rendered.contains("invalid pattern '[' at /work"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn quick_preview_renders_in_the_other_panel_and_closes_on_escape() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("note.txt");
        std::fs::write(&file, b"hello preview body\nsecond line\n").expect("write");

        let mut app = App::new();
        app.start_both(temp.path());
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("note.txt", EntryKind::Regular);
        entry.path = file;
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));

        app.handle_action(Action::QuickPreview);
        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);
        assert!(
            rendered.contains("Quick preview: note.txt"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("hello preview body"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("Kind: text"), "buffer: {rendered}");
        assert!(rendered.contains("Encoding: ASCII"), "buffer: {rendered}");
        let (preview_x, _) = position_of(&buffer, "Quick preview: note.txt");
        assert!(preview_x >= WIDTH / 2, "preview must be in the right panel");

        app.handle_action(Action::Cancel);
        assert!(!app.quick_preview_open());
        assert!(!app.is_quitting());
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(!rendered.contains("Quick preview"), "buffer: {rendered}");
    }

    #[test]
    fn quick_preview_shows_binary_metadata_and_exact_errors_without_a_viewer() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("scan.pdf");
        std::fs::write(&file, b"%PDF-1.4\0binary payload").expect("write");

        let mut app = App::new();
        app.start_both(temp.path());
        let _ = app.take_listing_requests();
        let mut entry = PanelEntry::new("scan.pdf", EntryKind::Regular);
        entry.path = file;
        app.panel_mut(PanelId::Left).set_entries(vec![entry]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));

        app.handle_action(Action::QuickPreview);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(
            rendered.contains("Kind: binary/metadata"),
            "buffer: {rendered}"
        );
        assert!(rendered.contains("Binary file"), "buffer: {rendered}");
        assert!(rendered.contains("metadata only"), "buffer: {rendered}");
        assert!(
            !rendered.contains("binary payload"),
            "binary bytes must stay as metadata only: {rendered}"
        );

        app.handle_action(Action::Cancel);
        let missing = temp.path().join("missing.pdf");
        let mut missing_entry = PanelEntry::new("missing.pdf", EntryKind::Regular);
        missing_entry.path = missing.clone();
        app.panel_mut(PanelId::Left)
            .set_entries(vec![missing_entry]);
        app.handle_action(Action::QuickPreview);
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Cannot preview"), "buffer: {rendered}");
        assert!(rendered.contains("missing.pdf"), "buffer: {rendered}");
        assert!(rendered.contains("I/O error"), "buffer: {rendered}");
    }

    #[test]
    fn background_directory_size_update_is_rendered_in_the_size_column() {
        let mut app = App::with_options(ShellOptions {
            columns: vec![Column::Name, Column::Size],
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("projects", EntryKind::Directory)]);
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));

        let before = text(&draw(&app, Theme::new(true)));
        assert!(!before.contains("1.5 KiB"), "buffer: {before}");

        assert!(app.apply_directory_size(std::path::Path::new("projects"), 1536));
        let after = text(&draw(&app, Theme::new(true)));
        assert!(after.contains("projects"), "buffer: {after}");
        assert!(after.contains("1.5 KiB"), "buffer: {after}");
    }
    fn archive_fixture() -> (TempDir, std::path::PathBuf) {
        let temp = TempDir::new().expect("tempdir");
        let source = temp.path().join("source");
        std::fs::create_dir_all(source.join("sub")).expect("source dirs");
        std::fs::write(source.join("top.txt"), b"top").expect("top");
        std::fs::write(source.join("sub/inner.txt"), b"inner").expect("inner");
        let archive = temp.path().join("archive.zip");
        create_zip_archive(&source, &archive, &CreationOptions::default()).expect("archive");
        std::fs::create_dir_all(temp.path().join("out")).expect("out dir");
        (temp, archive)
    }

    fn archive_app(temp: &TempDir, archive: &std::path::Path) -> App {
        let mut app = App::new();
        let mut archive_entry = PanelEntry::new("archive.zip", EntryKind::Archive);
        archive_entry.path = archive.to_path_buf();
        let mut other = PanelEntry::new("other.txt", EntryKind::Regular);
        other.path = temp.path().join("other.txt");
        app.panel_mut(PanelId::Left).visit_directory(temp.path());
        app.panel_mut(PanelId::Left)
            .set_entries(vec![archive_entry, other]);
        app.panel_mut(PanelId::Right)
            .visit_directory(temp.path().join("out"));
        app.panel_mut(PanelId::Right).set_entries(Vec::new());
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));
        app
    }

    #[test]
    fn testbackend_archive_enter_navigation_and_escape_preserve_panel_state() {
        let (temp, archive) = archive_fixture();
        let mut app = archive_app(&temp, &archive);
        let other_path = temp.path().join("other.txt");
        app.panel_mut(PanelId::Left).set_cursor(1, true);
        app.handle_action(Action::ToggleSelection);
        app.panel_mut(PanelId::Left).set_cursor(0, true);
        app.panel_mut(PanelId::Left).set_filter("archive", true);

        app.handle_action(Action::Open);
        assert!(app.archive_panel_open());
        assert!(!app.virtual_panel_open());
        let buffer = draw(&app, Theme::new(true));
        let rendered = text(&buffer);
        assert!(rendered.contains("Archive:"), "buffer: {rendered}");
        assert!(rendered.contains("archive.zip"), "buffer: {rendered}");
        assert!(rendered.contains("top.txt"), "buffer: {rendered}");
        assert!(rendered.contains("sub"), "buffer: {rendered}");

        app.handle_virtual_panel_input(VirtualPanelInput::Down);
        assert_eq!(app.archive_panel().map(|panel| panel.cursor()), Some(1));
        app.handle_virtual_panel_input(VirtualPanelInput::Open);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("is a file"))
        );

        app.handle_virtual_panel_input(VirtualPanelInput::Home);
        app.handle_virtual_panel_input(VirtualPanelInput::Open);
        assert_eq!(
            app.archive_panel()
                .map(|panel| panel.prefix().to_path_buf()),
            Some(std::path::PathBuf::from("sub"))
        );
        app.handle_virtual_panel_input(VirtualPanelInput::Parent);
        assert_eq!(
            app.archive_panel()
                .map(|panel| panel.prefix().to_path_buf()),
            Some(std::path::PathBuf::from(""))
        );

        app.handle_virtual_panel_input(VirtualPanelInput::Close);
        assert!(!app.archive_panel_open());
        let panel = app.panel(PanelId::Left);
        assert_eq!(panel.filter(), "archive");
        assert_eq!(panel.marked_count(), 1);
        assert!(panel.is_marked(&other_path));
        assert_eq!(panel.cursor(), 0);
    }

    #[test]
    fn testbackend_archive_extraction_from_palette_uses_background_channel() {
        let (temp, archive) = archive_fixture();
        let mut app = archive_app(&temp, &archive);
        app.handle_action(Action::Open);
        assert!(app.archive_panel_open());

        app.handle_virtual_panel_input(VirtualPanelInput::End);
        app.handle_virtual_panel_input(VirtualPanelInput::ToggleMark);
        assert_eq!(
            app.archive_panel().map(|panel| panel.marked_count()),
            Some(1)
        );

        app.handle_action(Action::CommandPalette);
        assert!(app.palette_open());
        for character in "extract archive".chars() {
            app.handle_palette_input(PaletteInput::Char(character));
        }
        app.handle_palette_input(PaletteInput::Confirm);
        assert!(!app.palette_open());

        let request = app.take_archive_request().expect("archive request");
        match &request {
            crate::ArchiveRequest::Extract {
                archive: requested_archive,
                target_dir,
                selected,
                read_only,
            } => {
                assert_eq!(requested_archive, &archive);
                assert_eq!(target_dir, &temp.path().join("out"));
                assert_eq!(selected, &vec![std::path::PathBuf::from("top.txt")]);
                assert!(!read_only);
            }
            other => panic!("unexpected request: {other:?}"),
        }

        let receiver = crate::spawn_archive_request(request).expect("worker");
        let outcome = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("archive outcome");
        app.apply_archive_outcome(outcome);

        let out = temp.path().join("out");
        assert_eq!(std::fs::read(out.join("top.txt")).expect("top"), b"top");
        assert!(!out.join("sub").exists());
        assert!(
            app.notice().is_some_and(
                |notice| notice.contains("Extracted") && notice.contains("archive.zip")
            )
        );
    }

    #[test]
    fn testbackend_archive_errors_show_exact_paths_and_small_terminal_renders() {
        let (temp, archive) = archive_fixture();
        let mut app = archive_app(&temp, &archive);
        let out = temp.path().join("out");
        std::fs::write(out.join("top.txt"), b"existing").expect("existing target");

        app.handle_action(Action::Open);
        app.handle_virtual_panel_input(VirtualPanelInput::End);
        app.handle_virtual_panel_input(VirtualPanelInput::ToggleMark);
        app.handle_action(Action::ExtractArchive);
        let request = app.take_archive_request().expect("archive request");
        let outcome = crate::execute_archive_request(&request);
        let expected_target = out.join("top.txt");
        let message = outcome.result.clone().expect_err("collision must fail");
        assert!(
            message.contains(&expected_target.display().to_string()),
            "message: {message}"
        );
        app.apply_archive_outcome(outcome);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains(&expected_target.display().to_string()))
        );
        assert!(
            app.archive_panel()
                .and_then(|panel| panel.error())
                .is_some_and(|error| error.contains(&expected_target.display().to_string()))
        );
        let buffer = draw(&app, Theme::new(true));
        assert!(
            text(&buffer).contains("Error:"),
            "buffer: {}",
            text(&buffer)
        );

        // Small terminals must clip safely without panicking.
        let small = draw_sized(&app, Theme::new(true), 20, 6);
        assert!(!text(&small).is_empty());
        let tiny = draw_sized(&app, Theme::new(true), 12, 3);
        assert!(!text(&tiny).is_empty());
    }

    #[test]
    fn testbackend_archive_key_mapping_and_invalid_archive_error() {
        let (temp, archive) = archive_fixture();
        let mut app = archive_app(&temp, &archive);
        app.handle_action(Action::Open);
        assert!(app.archive_panel_open());

        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        assert_eq!(
            crate::input::virtual_panel_input(KeyEvent::new(
                KeyCode::Char(' '),
                KeyModifiers::NONE
            )),
            Some(VirtualPanelInput::ToggleMark)
        );
        assert_eq!(
            crate::input::virtual_panel_input(KeyEvent::new(
                KeyCode::Backspace,
                KeyModifiers::NONE
            )),
            Some(VirtualPanelInput::Parent)
        );
        let keymap = rcommander_config::Config::default()
            .keymap()
            .expect("keymap");
        let extract = crate::input::chord_for(KeyEvent::new(
            KeyCode::Char('e'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("chord");
        assert_eq!(keymap.action_for(&extract), Some(Action::ExtractArchive));
        let create = crate::input::chord_for(KeyEvent::new(
            KeyCode::Char('a'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("chord");
        assert_eq!(keymap.action_for(&create), Some(Action::CreateArchive));

        app.handle_virtual_panel_input(VirtualPanelInput::Close);
        let bad = temp.path().join("bad.zip");
        std::fs::write(&bad, b"not an archive").expect("bad archive");
        let mut bad_entry = PanelEntry::new("bad.zip", EntryKind::Archive);
        bad_entry.path = bad.clone();
        app.panel_mut(PanelId::Left).set_entries(vec![bad_entry]);
        app.handle_action(Action::Open);
        assert!(!app.archive_panel_open());
        assert!(
            app.notice().is_some_and(|notice| {
                notice.contains("Cannot open archive")
                    && notice.contains(&bad.display().to_string())
            }),
            "notice: {:?}",
            app.notice()
        );
    }

    #[test]
    fn connections_overlay_and_remote_panel_markers_are_rendered() {
        let config = Config::from_toml_str(
            r#"
[connections]
profiles = [
  { name = "lab-ftp", kind = "ftp", host = "ftp.example.test", username = "alice" },
  { name = "lab-sftp", kind = "sftp", host = "sftp.example.test", username = "bob", auth = "agent" },
]
"#,
        )
        .expect("valid profiles");
        let keymap = config.keymap().expect("keymap");
        let mut app = App::with_options(ShellOptions {
            keymap,
            config,
            ..ShellOptions::default()
        });
        app.set_viewport(Rect::new(0, 0, WIDTH, HEIGHT));

        app.handle_action(Action::ShowConnections);
        assert!(app.connections_open());
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Remote connections"), "{rendered}");
        assert!(rendered.contains("lab-ftp"), "{rendered}");
        assert!(
            rendered.contains("alice@ftp.example.test:21 (ftp)"),
            "{rendered}"
        );
        assert!(rendered.contains("lab-sftp"), "{rendered}");

        app.handle_action(Action::Cancel);
        assert!(!app.connections_open());
        assert!(!app.is_quitting());

        let profile = app.config().connections.profiles[0].clone();
        app.finish_connection(
            &crate::app::ConnectionRequest {
                panel: PanelId::Left,
                profile,
            },
            Ok(()),
        );
        let rendered = text(&draw(&app, Theme::new(true)));
        assert!(rendered.contains("Left [lab-ftp]"), "{rendered}");
        assert!(rendered.contains("remote lab-ftp"), "{rendered}");
    }

    #[test]
    fn status_line_renders_transfer_progress_and_error_state() {
        let mut app = App::new();
        app.begin_transfer("copy to sftp");
        app.apply_transfer_update(crate::TransferUpdate::Progress(
            rcommander_fs_remote::TransferProgress {
                phase: rcommander_fs_remote::TransferPhase::Copying,
                total_files: 4,
                completed_files: 1,
                total_bytes: 2048,
                transferred_bytes: 512,
            },
        ));

        let rendered = text(&draw_sized(&app, Theme::new(true), 160, 24));
        assert!(
            rendered.contains("Transfer copy to sftp: copying 1/4 files, 512 B / 2.0 KiB (25%)"),
            "buffer: {rendered}"
        );

        app.apply_transfer_update(crate::TransferUpdate::Finished(
            crate::TransferOutcome::Failed(
                "I/O error at /dst/target.bin: permission denied".to_owned(),
            ),
        ));
        let rendered = text(&draw_sized(&app, Theme::new(true), 160, 24));
        assert!(
            rendered.contains("Transfer copy to sftp: failed"),
            "buffer: {rendered}"
        );
        assert!(
            rendered.contains("I/O error at /dst/target.bin: permission denied"),
            "buffer: {rendered}"
        );
        assert_eq!(
            app.transfer().and_then(|display| display.error()),
            Some("I/O error at /dst/target.bin: permission denied")
        );
    }

    #[test]
    fn status_line_renders_paused_and_queued_operations() {
        let mut app = App::new();
        app.apply_transfer_queue_event(rcommander_core::queue::QueueEvent::StateChanged {
            id: 1,
            label: "copy to sftp".to_owned(),
            state: rcommander_core::queue::OperationState::Running,
        });
        app.apply_transfer_queue_event(rcommander_core::queue::QueueEvent::StateChanged {
            id: 2,
            label: "second copy".to_owned(),
            state: rcommander_core::queue::OperationState::Queued,
        });
        app.apply_transfer_queue_event(rcommander_core::queue::QueueEvent::StateChanged {
            id: 3,
            label: "third copy".to_owned(),
            state: rcommander_core::queue::OperationState::Queued,
        });
        app.apply_transfer_queue_event(rcommander_core::queue::QueueEvent::StateChanged {
            id: 1,
            label: "copy to sftp".to_owned(),
            state: rcommander_core::queue::OperationState::Paused,
        });

        let rendered = text(&draw_sized(&app, Theme::new(true), 180, 24));
        assert!(
            rendered.contains("queue: 1 paused, 2 queued"),
            "buffer: {rendered}"
        );
    }

    #[test]
    fn sync_plan_dialog_renders_exact_paths_change_types_and_delete_confirmation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir(&left).expect("left");
        std::fs::create_dir(&right).expect("right");
        std::fs::write(left.join("new.txt"), b"new").expect("new");
        std::fs::write(left.join("changed.txt"), b"new content").expect("changed source");
        std::fs::write(right.join("changed.txt"), b"old content").expect("changed target");
        std::fs::write(right.join("old.txt"), b"old").expect("old");

        let mut app = App::new();
        app.panel_mut(PanelId::Left).visit_directory(&left);
        app.panel_mut(PanelId::Right).visit_directory(&right);
        let _ = app.take_listing_requests();
        app.set_viewport(Rect::new(0, 0, 160, 40));
        app.handle_action(Action::SynchronizeDirectories);
        let request = app.take_sync_plan_request().expect("plan request");
        let plan = crate::sync_worker::build_sync_plan(&request).expect("plan");
        app.apply_sync_plan_result(Ok(plan));

        let rendered = text(&draw_sized(&app, Theme::new(true), 160, 40));
        assert!(
            rendered.contains("one-way; bidirectional sync is unavailable"),
            "{rendered}"
        );
        assert!(rendered.contains("left -> right"), "{rendered}");
        assert!(rendered.contains("[copy]"), "{rendered}");
        assert!(rendered.contains("[update]"), "{rendered}");
        assert!(rendered.contains("[delete]"), "{rendered}");
        assert!(
            rendered.contains(&left.join("new.txt").display().to_string()),
            "{rendered}"
        );
        assert!(
            rendered.contains(&right.join("new.txt").display().to_string()),
            "{rendered}"
        );
        assert!(
            rendered.contains(&right.join("old.txt").display().to_string()),
            "{rendered}"
        );
        assert!(
            rendered.contains("Enter opens the explicit deletion confirmation"),
            "{rendered}"
        );

        app.handle_sync_input(FilterInput::Confirm);
        let rendered = text(&draw_sized(&app, Theme::new(true), 160, 40));
        assert!(
            rendered.contains("Confirm permanent deletion"),
            "{rendered}"
        );
        assert!(
            rendered.contains("Enter explicitly confirms permanent deletion"),
            "{rendered}"
        );
        assert!(
            rendered.contains(&right.join("old.txt").display().to_string()),
            "{rendered}"
        );

        // Tiny terminals clip safely without panicking.
        let tiny = draw_sized(&app, Theme::new(true), 20, 6);
        assert!(!text(&tiny).is_empty());
    }
    #[test]
    fn status_line_shows_read_only_warning_and_refusal_notice() {
        let mut app = App::with_options(ShellOptions {
            read_only: true,
            ..ShellOptions::default()
        });
        app.panel_mut(PanelId::Left)
            .set_entries(vec![PanelEntry::new("one", EntryKind::Regular)]);
        app.set_viewport(Rect::new(0, 0, 160, 24));

        let buffer = draw_sized(&app, Theme::new(true), 160, 24);
        let status = row_text(&buffer, STATUS_ROW);
        assert!(
            status.contains(READ_ONLY_WARNING),
            "read-only warning missing: {status}"
        );
        assert!(
            status.contains("READ-ONLY"),
            "read-only marker missing: {status}"
        );
        assert!(
            status.contains("external shells"),
            "external-shell limit missing: {status}"
        );

        app.handle_action(Action::CreateFile);
        let buffer = draw_sized(&app, Theme::new(true), 160, 24);
        let status = row_text(&buffer, STATUS_ROW);
        assert!(
            status.contains("Read-only mode: file creation is disabled."),
            "refusal notice missing: {status}"
        );
        assert!(
            status.contains(READ_ONLY_WARNING),
            "warning must stay visible beside a notice: {status}"
        );
        assert!(!app.create_dialog_open());
    }

    #[test]
    fn status_line_renders_command_line_cursor_shell_marker_and_read_only_warning() {
        let mut app = App::new();
        app.panel_mut(PanelId::Left)
            .visit_directory(Path::new("/tmp"));
        app.handle_action(Action::CommandLine);
        for character in "echo hi".chars() {
            app.handle_command_line_input(CommandLineInput::Char(character));
        }
        app.handle_command_line_input(CommandLineInput::Left);
        let buffer = draw_sized(&app, Theme::new(true), 160, 24);
        let status = row_text(&buffer, STATUS_ROW);
        assert!(status.contains("Command: echo h_i"), "{status}");
        assert!(status.contains("Enter run"), "{status}");
        assert!(status.contains("Esc/Ctrl+C cancel"), "{status}");

        app.handle_command_line_input(CommandLineInput::Cancel);
        app.handle_action(Action::CommandLine);
        for character in "!echo hi".chars() {
            app.handle_command_line_input(CommandLineInput::Char(character));
        }
        let buffer = draw_sized(&app, Theme::new(true), 160, 24);
        let status = row_text(&buffer, STATUS_ROW);
        assert!(status.contains("Shell (explicit): !echo hi_"), "{status}");

        app.set_read_only(true);
        let buffer = draw_sized(&app, Theme::new(true), 160, 24);
        let status = row_text(&buffer, STATUS_ROW);
        assert!(status.contains(READ_ONLY_WARNING), "{status}");
    }

    #[test]
    fn status_line_labels_commands_that_receive_selected_files() {
        let mut app = app_with(&["file.txt"]);
        app.handle_action(Action::RunCommandWithSelection);

        let status = row_text(&draw(&app, Theme::new(true)), STATUS_ROW);
        assert!(status.contains("Command + files:"), "{status}");
    }

    #[test]
    fn status_line_shows_active_directory_git_status() {
        let mut app = App::new();
        app.start_both(std::path::Path::new("/work"));
        let _requests = app.take_listing_requests();

        let checking = row_text(&draw_sized(&app, Theme::new(true), 120, HEIGHT), STATUS_ROW);
        assert!(checking.contains("git checking"), "{checking}");

        app.apply_git_status(GitStatusOutcome {
            directory: "/work".into(),
            state: GitStatusState::Changes,
        });
        let status = row_text(&draw_sized(&app, Theme::new(true), 120, HEIGHT), STATUS_ROW);
        assert!(status.contains("git changes"), "{status}");
    }
}
