//! Geometry shared by rendering and mouse hit testing.
//!
//! Keeping the layout in one place guarantees that a click lands on the row
//! the user actually sees, even after scrolling or resizing. See ADR-017.

use ratatui::layout::Rect;

use crate::panel::PanelId;

/// Splits the viewport into the two-panel area and an optional status line.
///
/// The status line takes the bottom row when the terminal has at least two
/// rows; in a one-row terminal the panels keep the whole height because a
/// borderless status line alone would hide the panels entirely.
#[must_use]
pub fn split(area: Rect) -> (Rect, Option<Rect>) {
    if area.height <= 1 {
        return (area, None);
    }

    let panels = Rect::new(area.x, area.y, area.width, area.height - 1);
    let status = Rect::new(area.x, area.y + area.height - 1, area.width, 1);

    (panels, Some(status))
}

/// Splits the panel area into left and right halves.
#[must_use]
pub fn panel_areas(area: Rect) -> [Rect; 2] {
    let left_width = area.width / 2;
    let right_width = area.width - left_width;

    [
        Rect::new(area.x, area.y, left_width, area.height),
        Rect::new(area.x + left_width, area.y, right_width, area.height),
    ]
}

/// Inner area of a panel with a one-cell border on every side.
#[must_use]
pub fn inner(area: Rect) -> Rect {
    Rect::new(
        area.x.saturating_add(1),
        area.y.saturating_add(1),
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    )
}

/// Centers a dialog of the preferred size inside `area`.
///
/// The result is clamped to the available space, so small terminals never get
/// a rectangle extending outside the frame.
#[must_use]
pub fn dialog_area(area: Rect, preferred_width: u16, preferred_height: u16) -> Rect {
    if area.width == 0 || area.height == 0 {
        return Rect::new(area.x, area.y, 0, 0);
    }

    let width = preferred_width.min(area.width);
    let height = preferred_height.min(area.height);

    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// Places a context menu at a mouse position and clamps it to `area`.
///
/// The menu keeps its preferred size unless the terminal is smaller. Its top
/// left corner starts at the requested cell, shifted left/up only as much as
/// needed to keep the whole menu inside the viewport.
#[must_use]
pub fn context_menu_area(
    area: Rect,
    column: u16,
    row: u16,
    preferred_width: u16,
    preferred_height: u16,
) -> Rect {
    if area.width == 0 || area.height == 0 || preferred_width == 0 || preferred_height == 0 {
        return Rect::new(area.x, area.y, 0, 0);
    }

    let width = preferred_width.min(area.width);
    let height = preferred_height.min(area.height);
    let max_x = area.x.saturating_add(area.width).saturating_sub(width);
    let max_y = area.y.saturating_add(area.height).saturating_sub(height);
    let x = column.max(area.x).min(max_x);
    let y = row.max(area.y).min(max_y);

    Rect::new(x, y, width, height)
}

/// Finds the panel under a terminal cell.
#[must_use]
pub fn panel_at(area: Rect, column: u16, row: u16) -> Option<(PanelId, Rect)> {
    PanelId::ALL
        .into_iter()
        .zip(panel_areas(area))
        .find(|(_, panel)| contains(*panel, column, row))
}

/// Maps an inner-area row to an index in the visible entry list.
///
/// The caller must still check the index against the number of entries; a
/// click below the last entry yields an index past the end.
#[must_use]
pub fn entry_index(inner: Rect, scroll: usize, row: u16) -> Option<usize> {
    if inner.height == 0 || row < inner.y || row >= inner.y.saturating_add(inner.height) {
        return None;
    }

    scroll.checked_add(usize::from(row - inner.y))
}

fn contains(area: Rect, column: u16, row: u16) -> bool {
    let column = u32::from(column);
    let row = u32::from(row);

    column >= u32::from(area.x)
        && column < u32::from(area.x) + u32::from(area.width)
        && row >= u32::from(area.y)
        && row < u32::from(area.y) + u32::from(area.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Rect {
        Rect::new(0, 0, 80, 24)
    }

    #[test]
    fn status_line_takes_the_bottom_row() {
        let (panels, status) = split(viewport());

        assert_eq!(panels, Rect::new(0, 0, 80, 23));
        assert_eq!(status, Some(Rect::new(0, 23, 80, 1)));
    }

    #[test]
    fn one_row_terminal_keeps_the_panels() {
        let (panels, status) = split(Rect::new(0, 0, 80, 1));

        assert_eq!(panels.height, 1);
        assert_eq!(status, None);
    }

    #[test]
    fn panels_are_split_evenly() {
        let (panels, _) = split(viewport());
        let areas = panel_areas(panels);

        assert_eq!(areas[0].width, 40);
        assert_eq!(areas[1].width, 40);
        assert_eq!(areas[1].x, 40);
        assert_eq!(areas[0].height, panels.height);
    }

    #[test]
    fn odd_width_gives_the_extra_column_to_the_right_panel() {
        let areas = panel_areas(Rect::new(0, 0, 81, 10));

        assert_eq!(areas[0].width, 40);
        assert_eq!(areas[1].width, 41);
        assert_eq!(areas[1].x, 40);
    }

    #[test]
    fn inner_area_is_inset_by_the_border() {
        let inner = inner(Rect::new(0, 0, 40, 23));

        assert_eq!(inner, Rect::new(1, 1, 38, 21));
    }

    #[test]
    fn tiny_areas_do_not_underflow() {
        let inner = inner(Rect::new(3, 4, 1, 0));

        assert_eq!(inner.width, 0);
        assert_eq!(inner.height, 0);
        assert_eq!(inner.x, 4);
        assert_eq!(inner.y, 5);
    }

    #[test]
    fn clicks_are_mapped_to_panels() {
        let (panels, _) = split(viewport());

        assert_eq!(
            panel_at(panels, 0, 0).map(|(id, _)| id),
            Some(PanelId::Left)
        );
        assert_eq!(
            panel_at(panels, 39, 22).map(|(id, _)| id),
            Some(PanelId::Left)
        );
        assert_eq!(
            panel_at(panels, 40, 0).map(|(id, _)| id),
            Some(PanelId::Right)
        );
        assert_eq!(
            panel_at(panels, 79, 22).map(|(id, _)| id),
            Some(PanelId::Right)
        );
        assert_eq!(panel_at(panels, 0, 23), None, "status line is not a panel");
        assert_eq!(panel_at(panels, 80, 0), None);
    }

    #[test]
    fn rows_map_to_entry_indices_after_scrolling() {
        let inner = inner(Rect::new(0, 0, 40, 23));

        assert_eq!(entry_index(inner, 0, 1), Some(0));
        assert_eq!(entry_index(inner, 0, 3), Some(2));
        assert_eq!(entry_index(inner, 5, 1), Some(5));
        assert_eq!(entry_index(inner, 5, 2), Some(6));
        assert_eq!(entry_index(inner, 0, 0), None, "border row");
        assert_eq!(entry_index(inner, 0, 23), None, "below the panel");
    }

    #[test]
    fn zero_height_inner_area_has_no_entries() {
        let inner = Rect::new(0, 0, 10, 0);

        assert_eq!(entry_index(inner, 0, 0), None);
    }

    #[test]
    fn dialogs_are_centered_and_clamped_to_the_area() {
        assert_eq!(dialog_area(viewport(), 40, 10), Rect::new(20, 7, 40, 10));
        assert_eq!(
            dialog_area(Rect::new(0, 0, 20, 8), 40, 10),
            Rect::new(0, 0, 20, 8)
        );
        assert_eq!(
            dialog_area(Rect::new(0, 0, 0, 10), 40, 10),
            Rect::new(0, 0, 0, 0)
        );
    }

    #[test]
    fn context_menu_starts_at_the_click_and_clamps_to_edges() {
        assert_eq!(
            context_menu_area(viewport(), 10, 5, 30, 8),
            Rect::new(10, 5, 30, 8)
        );
        assert_eq!(
            context_menu_area(viewport(), 70, 22, 30, 8),
            Rect::new(50, 16, 30, 8)
        );
        assert_eq!(
            context_menu_area(Rect::new(0, 0, 20, 5), 10, 3, 30, 8),
            Rect::new(0, 0, 20, 5)
        );
        assert_eq!(
            context_menu_area(Rect::new(0, 0, 80, 24), 1, 1, 0, 8),
            Rect::new(0, 0, 0, 0)
        );
    }
}
