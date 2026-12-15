//! Panel columns, size and timestamp formatting (feature 008).
//!
//! Column widths are derived from the panel interior instead of being fixed in
//! the configuration: a 40-column panel cannot show a name, a size and a full
//! timestamp at once, so optional columns are dropped from the end until the
//! name keeps a usable width. The name column always absorbs the remaining
//! space. Formatting is pure and tested without a terminal.

use std::time::{SystemTime, UNIX_EPOCH};

use rcommander_config::Column;

/// Width reserved for the size column.
pub const SIZE_WIDTH: u16 = 10;
/// Width reserved for a `YYYY-MM-DD HH:MM` timestamp.
pub const DATE_WIDTH: u16 = 16;
/// Smallest name width that still shows a few characters plus an ellipsis.
pub const MIN_NAME_WIDTH: u16 = 6;

/// Last second that a four-digit year can represent.
const MAX_TIMESTAMP_SECONDS: u64 = 253_402_300_799;

/// One column and its resolved width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnSlot {
    /// Column to render.
    pub column: Column,
    /// Width in terminal cells.
    pub width: u16,
}

/// Resolves the columns that fit into the available content width.
///
/// Metadata columns are placed with one separating space. When space is tight,
/// optional columns are dropped from the end of their configured order; the
/// name column keeps whatever remains.
#[must_use]
pub fn layout(content_width: u16, columns: &[Column]) -> Vec<ColumnSlot> {
    if content_width == 0 {
        return Vec::new();
    }

    let has_name = columns.contains(&Column::Name);
    let mut optional: Vec<Column> = columns
        .iter()
        .copied()
        .filter(|column| *column != Column::Name)
        .collect();

    loop {
        let cost: u16 = optional
            .iter()
            .map(|column| width_of(*column).saturating_add(1))
            .sum();
        let minimum = if has_name { MIN_NAME_WIDTH } else { 0 };

        if optional.is_empty() || cost.saturating_add(minimum) <= content_width {
            break;
        }

        optional.pop();
    }

    let cost: u16 = optional
        .iter()
        .map(|column| width_of(*column).saturating_add(1))
        .sum();
    let name_width = if has_name {
        content_width.saturating_sub(cost)
    } else {
        0
    };

    let mut slots = Vec::new();
    for column in columns {
        match column {
            Column::Name => slots.push(ColumnSlot {
                column: *column,
                width: name_width,
            }),
            other if optional.contains(other) => slots.push(ColumnSlot {
                column: *other,
                width: width_of(*other),
            }),
            _ => {}
        }
    }

    slots.retain(|slot| slot.width > 0);
    slots
}

/// Human readable size using binary units.
#[must_use]
pub fn size_label(size: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

    if size < 1024 {
        return format!("{size} B");
    }

    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// UTC timestamp in `YYYY-MM-DD HH:MM` form.
///
/// Timestamps before the Unix epoch or beyond four-digit years are rendered as
/// `-`, which is honest and keeps the column width stable. Local time zones
/// are a stage 2 concern; this stage has no filesystem metadata source.
#[must_use]
pub fn date_label(modified: SystemTime) -> String {
    let Ok(duration) = modified.duration_since(UNIX_EPOCH) else {
        return "-".to_owned();
    };
    if duration.as_secs() > MAX_TIMESTAMP_SECONDS {
        return "-".to_owned();
    }

    let seconds = duration.as_secs();
    let days = seconds / 86_400;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);

    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        within_day / 3_600,
        (within_day % 3_600) / 60
    )
}

/// Shortens text to the available width, marking truncation with an ellipsis.
#[must_use]
pub fn fit(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if text.chars().count() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    if width == 1 {
        return "…".to_owned();
    }

    let mut shortened: String = text.chars().take(width - 1).collect();
    shortened.push('…');
    shortened
}

fn width_of(column: Column) -> u16 {
    match column {
        Column::Name => MIN_NAME_WIDTH,
        Column::Size => SIZE_WIDTH,
        Column::Date => DATE_WIDTH,
    }
}

/// Converts days since 1970-01-01 to a proleptic Gregorian date.
///
/// Algorithm from Howard Hinnant's `civil_from_days`, valid for the whole
/// four-digit year range accepted by [`date_label`].
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let days = i64::try_from(days).unwrap_or(i64::MAX);
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    if month <= 2 {
        year += 1;
    }

    (year as u64, month, day)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn columns(columns: &[Column]) -> Vec<ColumnSlot> {
        layout(36, columns)
    }

    #[test]
    fn name_alone_uses_the_whole_width() {
        let slots = columns(&[Column::Name]);

        assert_eq!(
            slots,
            vec![ColumnSlot {
                column: Column::Name,
                width: 36,
            }]
        );
    }

    #[test]
    fn size_and_date_take_their_reserved_widths() {
        let slots = columns(&[Column::Name, Column::Size, Column::Date]);

        assert_eq!(slots[0].width, 36 - 11 - 17);
        assert_eq!(slots[1].width, SIZE_WIDTH);
        assert_eq!(slots[2].width, DATE_WIDTH);
        assert_eq!(
            slots.iter().map(|slot| u32::from(slot.width)).sum::<u32>(),
            u32::from(36u16 - 2),
            "two separator spaces are part of the layout"
        );
    }

    #[test]
    fn narrow_panels_drop_optional_columns_from_the_end() {
        let slots = layout(20, &[Column::Name, Column::Size, Column::Date]);

        assert_eq!(
            slots,
            vec![
                ColumnSlot {
                    column: Column::Name,
                    width: 9,
                },
                ColumnSlot {
                    column: Column::Size,
                    width: SIZE_WIDTH,
                },
            ]
        );

        let slots = layout(10, &[Column::Name, Column::Size, Column::Date]);
        assert_eq!(
            slots,
            vec![ColumnSlot {
                column: Column::Name,
                width: 10,
            }]
        );
    }

    #[test]
    fn configured_order_is_preserved() {
        let slots = columns(&[Column::Size, Column::Name, Column::Date]);

        assert_eq!(slots[0].column, Column::Size);
        assert_eq!(slots[1].column, Column::Name);
        assert_eq!(slots[2].column, Column::Date);
        assert_eq!(slots[1].width, 36 - 11 - 17);
    }

    #[test]
    fn zero_width_has_no_columns() {
        assert!(layout(0, &[Column::Name, Column::Size]).is_empty());
    }

    #[test]
    fn sizes_use_binary_units() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(1023), "1023 B");
        assert_eq!(size_label(1024), "1.0 KiB");
        assert_eq!(size_label(1536), "1.5 KiB");
        assert_eq!(size_label(10 * 1024), "10 KiB");
        assert_eq!(size_label(1024 * 1024), "1.0 MiB");
        assert_eq!(size_label(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn timestamps_are_rendered_in_utc() {
        assert_eq!(date_label(UNIX_EPOCH), "1970-01-01 00:00");
        assert_eq!(
            date_label(UNIX_EPOCH + Duration::from_secs(946_684_800)),
            "2000-01-01 00:00"
        );
        assert_eq!(
            date_label(UNIX_EPOCH + Duration::from_secs(1_709_210_040)),
            "2024-02-29 12:34"
        );
        assert_eq!(
            date_label(UNIX_EPOCH + Duration::from_secs(1_719_878_400)),
            "2024-07-02 00:00"
        );
    }

    #[test]
    fn pre_epoch_and_out_of_range_timestamps_are_honest() {
        assert_eq!(date_label(UNIX_EPOCH - Duration::from_secs(1)), "-");
        assert_eq!(
            date_label(UNIX_EPOCH + Duration::from_secs(MAX_TIMESTAMP_SECONDS + 1)),
            "-"
        );
    }

    #[test]
    fn fitting_marks_truncation_with_an_ellipsis() {
        assert_eq!(fit("short", 10), "short");
        assert_eq!(fit("exactly-10", 10), "exactly-10");
        assert_eq!(fit("longer-name", 6), "longe…");
        assert_eq!(fit("longer-name", 1), "…");
        assert_eq!(fit("longer-name", 0), "");
    }

    #[test]
    fn fitting_counts_characters_not_bytes() {
        assert_eq!(fit("příliš-žluťoučký", 7), "příliš…");
    }
}
