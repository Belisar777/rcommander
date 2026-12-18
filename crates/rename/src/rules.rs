//! Individual batch-rename rules and their ordered pipeline (features 053–065,
//! 070).
//!
//! Every rule is pure: it transforms a file name string and returns a new
//! one (or a typed error). Rules never touch the filesystem; the caller
//! supplies the modification time for the date rule. The pipeline applies
//! rules in exactly the order chosen by the user, so changing the order
//! changes the result.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Largest zero-padding width accepted for the numbering rule.
pub const MAX_NUMBER_WIDTH: usize = 64;

/// One batch-rename rule (features 053–065, 070).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// Prepend text to the stem (before the extension, feature 054).
    Prefix(String),
    /// Append text to the stem (before the extension, feature 055).
    Suffix(String),
    /// Replace the stem with a zero-padded number and advance by one per entry
    /// (feature 053).
    Number {
        /// Number used for the first selected entry.
        start: u64,
        /// Minimum number of digits; longer numbers are never truncated.
        width: usize,
    },
    /// Replace every non-overlapping occurrence of `from` with `to`
    /// (feature 056). An empty `from` is an error.
    Replace {
        /// Substring to find.
        from: String,
        /// Replacement text.
        to: String,
    },
    /// Remove every occurrence of a substring (feature 057). An empty
    /// substring is an error.
    Remove(String),
    /// Convert the whole name to lowercase (feature 059).
    Lowercase,
    /// Convert the whole name to uppercase (feature 060).
    Uppercase,
    /// Remove diacritics from the whole name (feature 061).
    StripDiacritics,
    /// Replace every ASCII space with a hyphen (feature 062).
    SpacesToHyphens,
    /// Remove control characters and characters unsafe in portable names
    /// (feature 063): `/`, `\`, `:`, `*`, `?`, `"`, `<`, `>`, `|`.
    RemoveUndesirable,
    /// Replace the extension with the given text (feature 064). A leading dot
    /// is ignored; an empty value removes the extension.
    ChangeExtension(String),
    /// Prepend the modification time formatted with the explicit `strftime`-like
    /// format to the stem (feature 065). Supported tokens are `%Y`, `%m`, `%d`,
    /// `%H`, `%M`, `%S` and `%%`; time is UTC.
    Date {
        /// Explicit format string, for example `%Y-%m-%d-`.
        format: String,
    },
}

impl Rule {
    /// Short kind name used by the dialog and documentation.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Prefix(_) => "prefix",
            Self::Suffix(_) => "suffix",
            Self::Number { .. } => "number",
            Self::Replace { .. } => "replace",
            Self::Remove(_) => "remove",
            Self::Lowercase => "lowercase",
            Self::Uppercase => "uppercase",
            Self::StripDiacritics => "strip diacritics",
            Self::SpacesToHyphens => "spaces to hyphens",
            Self::RemoveUndesirable => "remove undesirable",
            Self::ChangeExtension(_) => "change extension",
            Self::Date { .. } => "date",
        }
    }

    /// Validates parameters that can be checked without an entry.
    pub fn validate(&self) -> Result<(), RuleError> {
        match self {
            Self::Replace { from, .. } if from.is_empty() => {
                Err(RuleError::EmptySubstring { rule: "replace" })
            }
            Self::Remove(text) if text.is_empty() => {
                Err(RuleError::EmptySubstring { rule: "remove" })
            }
            Self::Number { width, .. } if *width > MAX_NUMBER_WIDTH => {
                Err(RuleError::NumberWidthTooLarge { width: *width })
            }
            Self::ChangeExtension(extension) => {
                let extension = extension.trim_start_matches('.');
                if extension.contains('/') || extension.contains('\0') || extension.contains('\\') {
                    Err(RuleError::InvalidExtension {
                        extension: extension.to_owned(),
                    })
                } else {
                    Ok(())
                }
            }
            Self::Date { format } => validate_date_format(format),
            _ => Ok(()),
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prefix(text) => write!(formatter, "prefix \"{text}\""),
            Self::Suffix(text) => write!(formatter, "suffix \"{text}\""),
            Self::Number { start, width } => {
                write!(formatter, "number start {start} width {width}")
            }
            Self::Replace { from, to } => write!(formatter, "replace \"{from}\" -> \"{to}\""),
            Self::Remove(text) => write!(formatter, "remove \"{text}\""),
            Self::Lowercase => formatter.write_str("lowercase"),
            Self::Uppercase => formatter.write_str("uppercase"),
            Self::StripDiacritics => formatter.write_str("strip diacritics"),
            Self::SpacesToHyphens => formatter.write_str("spaces to hyphens"),
            Self::RemoveUndesirable => formatter.write_str("remove undesirable"),
            Self::ChangeExtension(extension) => write!(formatter, "extension \"{extension}\""),
            Self::Date { format } => write!(formatter, "date \"{format}\""),
        }
    }
}

/// Failure while applying a batch-rename rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// A substring parameter is empty.
    EmptySubstring {
        /// Rule that was rejected.
        rule: &'static str,
    },
    /// Numbering width exceeds [`MAX_NUMBER_WIDTH`].
    NumberWidthTooLarge {
        /// Rejected width.
        width: usize,
    },
    /// The numbering value would overflow `u64`.
    NumberOverflow {
        /// Starting value and index that overflowed.
        start: u64,
        /// Index of the entry in the batch.
        index: usize,
    },
    /// The extension would contain a path separator or NUL.
    InvalidExtension {
        /// Rejected extension text.
        extension: String,
    },
    /// The date format contains a trailing `%` with no token.
    TrailingPercent,
    /// The date format uses an unsupported token.
    UnsupportedFormatToken {
        /// Unsupported letter after `%`.
        token: char,
    },
    /// The date rule was used for an entry without a modification time.
    MissingModified,
    /// The modification time is before the Unix epoch or outside four-digit
    /// years.
    UnsupportedTimestamp,
}

impl fmt::Display for RuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySubstring { rule } => {
                write!(formatter, "the {rule} rule requires a non-empty substring")
            }
            Self::NumberWidthTooLarge { width } => write!(
                formatter,
                "numbering width {width} exceeds the maximum {MAX_NUMBER_WIDTH}"
            ),
            Self::NumberOverflow { start, index } => write!(
                formatter,
                "numbering overflows: starting at {start} for entry {}",
                index.saturating_add(1)
            ),
            Self::InvalidExtension { extension } => write!(
                formatter,
                "invalid extension \"{extension}\": path separators and NUL are not allowed"
            ),
            Self::TrailingPercent => formatter.write_str("date format ends with a lone '%'"),
            Self::UnsupportedFormatToken { token } => write!(
                formatter,
                "unsupported date format token '%{token}'; use %Y %m %d %H %M %S or %%"
            ),
            Self::MissingModified => {
                formatter.write_str("the modification time is unavailable for the date rule")
            }
            Self::UnsupportedTimestamp => {
                formatter.write_str("the modification time is before 1970 or outside years 0–9999")
            }
        }
    }
}

impl std::error::Error for RuleError {}

/// Checks that a date format uses only supported tokens (feature 065).
pub fn validate_date_format(format: &str) -> Result<(), RuleError> {
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            continue;
        }
        let Some(token) = characters.next() else {
            return Err(RuleError::TrailingPercent);
        };
        if !matches!(token, 'Y' | 'm' | 'd' | 'H' | 'M' | 'S' | '%') {
            return Err(RuleError::UnsupportedFormatToken { token });
        }
    }
    Ok(())
}

/// Applies `rules` in order to `name`.
///
/// `index` is the zero-based position of the entry in the batch; it advances
/// the numbering rule. `modified` supplies the timestamp for the date rule and
/// may be `None` when no date rule is used.
pub fn apply_rules(
    name: &str,
    modified: Option<SystemTime>,
    index: usize,
    rules: &[Rule],
) -> Result<String, RuleError> {
    let mut current = name.to_owned();

    for rule in rules {
        rule.validate()?;
        current = match rule {
            Rule::Prefix(text) => {
                let (stem, extension) = split_extension(&current);
                join_extension(&format!("{text}{stem}"), extension)
            }
            Rule::Suffix(text) => {
                let (stem, extension) = split_extension(&current);
                join_extension(&format!("{stem}{text}"), extension)
            }
            Rule::Number { start, width } => {
                let offset = u64::try_from(index).map_err(|_| RuleError::NumberOverflow {
                    start: *start,
                    index,
                })?;
                let number = start.checked_add(offset).ok_or(RuleError::NumberOverflow {
                    start: *start,
                    index,
                })?;
                let stem = format!("{number:0width$}", width = *width);
                let (_, extension) = split_extension(&current);
                join_extension(&stem, extension)
            }
            Rule::Replace { from, to } => current.replace(from, to),
            Rule::Remove(text) => current.replace(text, ""),
            Rule::Lowercase => current.to_lowercase(),
            Rule::Uppercase => current.to_uppercase(),
            Rule::StripDiacritics => strip_diacritics(&current),
            Rule::SpacesToHyphens => current.replace(' ', "-"),
            Rule::RemoveUndesirable => current
                .chars()
                .filter(|character| !is_undesirable(*character))
                .collect(),
            Rule::ChangeExtension(extension) => {
                let new_extension = extension.trim_start_matches('.');
                let (stem, extension) = split_extension(&current);
                if extension.is_some() || !new_extension.is_empty() {
                    if new_extension.is_empty() {
                        stem.to_owned()
                    } else {
                        format!("{stem}.{new_extension}")
                    }
                } else {
                    current
                }
            }
            Rule::Date { format } => {
                let modified = modified.ok_or(RuleError::MissingModified)?;
                let formatted = format_timestamp(modified, format)?;
                let (stem, extension) = split_extension(&current);
                join_extension(&format!("{formatted}{stem}"), extension)
            }
        };
    }

    Ok(current)
}

/// Removes diacritics by decomposing characters and dropping combining marks
/// (feature 061).
///
/// Characters that do not decompose into a base letter plus a combining mark
/// (`ł`, `đ`, `ø`, `æ`, `œ`, `ß`, `þ`, `ð` and their uppercase forms) are
/// mapped explicitly so common European names keep a readable ASCII base.
#[must_use]
pub fn strip_diacritics(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.nfd() {
        if is_combining_mark(character) {
            continue;
        }
        if let Some(replacement) = special_letter(character) {
            result.push_str(replacement);
        } else {
            result.push(character);
        }
    }
    result
}

fn special_letter(character: char) -> Option<&'static str> {
    match character {
        'ł' => Some("l"),
        'Ł' => Some("L"),
        'đ' | 'ð' => Some("d"),
        'Đ' | 'Ð' => Some("D"),
        'ø' => Some("o"),
        'Ø' => Some("O"),
        'æ' => Some("ae"),
        'Æ' => Some("AE"),
        'œ' => Some("oe"),
        'Œ' => Some("OE"),
        'ß' => Some("ss"),
        'þ' => Some("th"),
        'Þ' => Some("Th"),
        _ => None,
    }
}

fn is_undesirable(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
        )
}

/// Splits a file name into stem and extension the same way as the panel view:
/// a leading dot does not start an extension, a trailing dot yields an empty
/// extension that [`Rule::ChangeExtension`] can replace or remove.
fn split_extension(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name, None),
    }
}

fn join_extension(stem: &str, extension: Option<&str>) -> String {
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem.to_owned(),
    }
}

/// Formats `modified` in UTC with the explicit format (feature 065).
pub fn format_timestamp(modified: SystemTime, format: &str) -> Result<String, RuleError> {
    validate_date_format(format)?;
    let duration = modified
        .duration_since(UNIX_EPOCH)
        .map_err(|_| RuleError::UnsupportedTimestamp)?;
    let seconds = duration.as_secs();
    // 9999-12-31 23:59:59 UTC
    if seconds >= 253_402_300_800 {
        return Err(RuleError::UnsupportedTimestamp);
    }

    let days = seconds / 86_400;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = within_day / 3_600;
    let minute = (within_day % 3_600) / 60;
    let second = within_day % 60;

    let mut output = String::with_capacity(format.len() + 8);
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        match characters.next() {
            Some('Y') => output.push_str(&format!("{year:04}")),
            Some('m') => output.push_str(&format!("{month:02}")),
            Some('d') => output.push_str(&format!("{day:02}")),
            Some('H') => output.push_str(&format!("{hour:02}")),
            Some('M') => output.push_str(&format!("{minute:02}")),
            Some('S') => output.push_str(&format!("{second:02}")),
            Some('%') => output.push('%'),
            Some(token) => return Err(RuleError::UnsupportedFormatToken { token }),
            None => return Err(RuleError::TrailingPercent),
        }
    }
    Ok(output)
}

/// Converts days since 1970-01-01 to a proleptic Gregorian date.
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let days = days as i64;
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

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn prefix_and_suffix_keep_the_extension() {
        assert_eq!(
            apply_rules("photo.jpg", None, 0, &[Rule::Prefix("IMG_".to_owned())]).expect("prefix"),
            "IMG_photo.jpg"
        );
        assert_eq!(
            apply_rules("photo.jpg", None, 0, &[Rule::Suffix("_v2".to_owned())]).expect("suffix"),
            "photo_v2.jpg"
        );
    }

    #[test]
    fn numbering_uses_start_and_width_and_preserves_extension() {
        let rules = [Rule::Number { start: 7, width: 3 }];
        assert_eq!(
            apply_rules("a.txt", None, 0, &rules).expect("n0"),
            "007.txt"
        );
        assert_eq!(
            apply_rules("b.jpg", None, 1, &rules).expect("n1"),
            "008.jpg"
        );
        assert_eq!(apply_rules("c", None, 1000, &rules).expect("wide"), "1007");
    }

    #[test]
    fn replace_and_remove_substrings() {
        let rules = [
            Rule::Replace {
                from: "ab".to_owned(),
                to: "X".to_owned(),
            },
            Rule::Remove("X".to_owned()),
        ];
        assert_eq!(
            apply_rules("abab.txt", None, 0, &rules).expect("chain"),
            ".txt"
        );
        assert_eq!(
            apply_rules(
                "abab.txt",
                None,
                0,
                &[Rule::Replace {
                    from: "ab".to_owned(),
                    to: "X".to_owned()
                }]
            )
            .expect("replace"),
            "XX.txt"
        );
    }

    #[test]
    fn case_diacritics_spaces_and_undesirable_characters() {
        assert_eq!(
            apply_rules("Žlutá Fotka.JPG", None, 0, &[Rule::Lowercase]).expect("lower"),
            "žlutá fotka.jpg"
        );
        assert_eq!(
            apply_rules("žlutá fotka.jpg", None, 0, &[Rule::Uppercase]).expect("upper"),
            "ŽLUTÁ FOTKA.JPG"
        );
        assert_eq!(
            apply_rules("Žlutá fotka 1.jpg", None, 0, &[Rule::StripDiacritics])
                .expect("diacritics"),
            "Zluta fotka 1.jpg"
        );
        assert_eq!(
            apply_rules("Zluta fotka 1.jpg", None, 0, &[Rule::SpacesToHyphens]).expect("spaces"),
            "Zluta-fotka-1.jpg"
        );
        assert_eq!(
            apply_rules(
                "a:b*c?d<e>f|g\"h\\i.txt",
                None,
                0,
                &[Rule::RemoveUndesirable]
            )
            .expect("undesirable"),
            "abcdefghi.txt"
        );
        assert_eq!(strip_diacritics("Łódź Æther Straße"), "Lodz AEther Strasse");
    }

    #[test]
    fn rules_chain_in_the_given_order() {
        let rules = [
            Rule::StripDiacritics,
            Rule::SpacesToHyphens,
            Rule::Prefix("x_".to_owned()),
        ];
        assert_eq!(
            apply_rules("Žlutá fotka 1.jpg", None, 0, &rules).expect("scenario"),
            "x_Zluta-fotka-1.jpg"
        );

        let reversed = [
            Rule::Prefix("x_".to_owned()),
            Rule::SpacesToHyphens,
            Rule::StripDiacritics,
        ];
        assert_eq!(
            apply_rules("Žlutá fotka 1.jpg", None, 0, &reversed).expect("reversed"),
            "x_Zluta-fotka-1.jpg"
        );

        let ordered_pair = [
            Rule::Prefix("a_".to_owned()),
            Rule::Replace {
                from: "a_".to_owned(),
                to: "b_".to_owned(),
            },
        ];
        let reversed_pair = [
            Rule::Replace {
                from: "a_".to_owned(),
                to: "b_".to_owned(),
            },
            Rule::Prefix("a_".to_owned()),
        ];
        assert_eq!(
            apply_rules("file.txt", None, 0, &ordered_pair).expect("pair"),
            "b_file.txt"
        );
        assert_eq!(
            apply_rules("file.txt", None, 0, &reversed_pair).expect("reverse pair"),
            "a_file.txt"
        );
    }

    #[test]
    fn extension_change_handles_presence_absence_and_removal() {
        assert_eq!(
            apply_rules(
                "photo.jpg",
                None,
                0,
                &[Rule::ChangeExtension("png".to_owned())]
            )
            .expect("change"),
            "photo.png"
        );
        assert_eq!(
            apply_rules(
                "photo.jpg",
                None,
                0,
                &[Rule::ChangeExtension(".tar.gz".to_owned())]
            )
            .expect("dotted"),
            "photo.tar.gz"
        );
        assert_eq!(
            apply_rules(
                "photo.jpg",
                None,
                0,
                &[Rule::ChangeExtension(String::new())]
            )
            .expect("remove"),
            "photo"
        );
        assert_eq!(
            apply_rules("photo", None, 0, &[Rule::ChangeExtension("png".to_owned())]).expect("add"),
            "photo.png"
        );
        assert_eq!(
            apply_rules(
                ".profile",
                None,
                0,
                &[Rule::ChangeExtension("txt".to_owned())]
            )
            .expect("dotfile"),
            ".profile.txt"
        );
    }

    #[test]
    fn date_rule_uses_modification_time_and_explicit_format() {
        // 2024-02-29 12:34:05 UTC
        let modified = at(1_709_210_045);
        assert_eq!(
            apply_rules(
                "report.txt",
                Some(modified),
                0,
                &[Rule::Date {
                    format: "%Y-%m-%d_%H%M%S-".to_owned()
                }]
            )
            .expect("date"),
            "2024-02-29_123405-report.txt"
        );
        assert_eq!(
            apply_rules(
                "report.txt",
                Some(modified),
                0,
                &[Rule::Date {
                    format: "%Y%%".to_owned()
                }]
            )
            .expect("percent"),
            "2024%report.txt"
        );
    }

    #[test]
    fn date_rule_reports_bad_format_and_missing_or_negative_time() {
        assert_eq!(
            apply_rules(
                "a.txt",
                Some(at(0)),
                0,
                &[Rule::Date {
                    format: "%Y-%".to_owned()
                }]
            ),
            Err(RuleError::TrailingPercent)
        );
        assert_eq!(
            apply_rules(
                "a.txt",
                Some(at(0)),
                0,
                &[Rule::Date {
                    format: "%Q".to_owned()
                }]
            ),
            Err(RuleError::UnsupportedFormatToken { token: 'Q' })
        );
        assert_eq!(
            apply_rules(
                "a.txt",
                None,
                0,
                &[Rule::Date {
                    format: "%Y".to_owned()
                }]
            ),
            Err(RuleError::MissingModified)
        );
        assert_eq!(
            format_timestamp(UNIX_EPOCH - Duration::from_secs(1), "%Y"),
            Err(RuleError::UnsupportedTimestamp)
        );
    }

    #[test]
    fn rule_validation_rejects_empty_substrings_bad_width_and_extension() {
        assert!(matches!(
            Rule::Replace {
                from: String::new(),
                to: "x".to_owned()
            }
            .validate(),
            Err(RuleError::EmptySubstring { rule: "replace" })
        ));
        assert!(matches!(
            Rule::Remove(String::new()).validate(),
            Err(RuleError::EmptySubstring { rule: "remove" })
        ));
        assert!(matches!(
            Rule::Number {
                start: 1,
                width: MAX_NUMBER_WIDTH + 1
            }
            .validate(),
            Err(RuleError::NumberWidthTooLarge { .. })
        ));
        assert!(matches!(
            Rule::ChangeExtension("a/b".to_owned()).validate(),
            Err(RuleError::InvalidExtension { .. })
        ));
    }

    #[test]
    fn numbering_overflow_is_reported() {
        let error = apply_rules(
            "a.txt",
            None,
            1,
            &[Rule::Number {
                start: u64::MAX,
                width: 2,
            }],
        )
        .expect_err("overflow");
        assert!(matches!(error, RuleError::NumberOverflow { .. }));
    }

    #[test]
    fn rule_display_is_human_readable() {
        assert_eq!(
            Rule::Prefix("IMG_".to_owned()).to_string(),
            "prefix \"IMG_\""
        );
        assert_eq!(
            Rule::Number { start: 1, width: 3 }.to_string(),
            "number start 1 width 3"
        );
        assert_eq!(
            Rule::Replace {
                from: "a".to_owned(),
                to: "b".to_owned()
            }
            .to_string(),
            "replace \"a\" -> \"b\""
        );
        assert_eq!(Rule::StripDiacritics.to_string(), "strip diacritics");
        assert_eq!(
            Rule::ChangeExtension("png".to_owned()).to_string(),
            "extension \"png\""
        );
        assert_eq!(
            Rule::Date {
                format: "%Y".to_owned()
            }
            .to_string(),
            "date \"%Y\""
        );
    }
}
