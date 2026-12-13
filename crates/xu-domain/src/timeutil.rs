//! Date/time helpers. Money timestamps are stored as UTC; `occurred_date` keeps
//! the local calendar date for statements/imports that only carry a date.

use time::format_description::FormatItem;
use time::macros::format_description;
use time::{Date, OffsetDateTime, PrimitiveDateTime, UtcOffset};

use crate::{Error, Result};

const UTC_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:6]Z");

/// `2026-12-12T08:30:00.000000Z`
pub fn format_utc(dt: OffsetDateTime) -> String {
    dt.to_offset(UtcOffset::UTC)
        .format(UTC_FORMAT)
        .unwrap_or_default()
}

pub fn now_utc() -> String {
    format_utc(OffsetDateTime::now_utc())
}

pub fn now_local_date_string() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    format!(
        "{:04}-{:02}-{:02}",
        now.year(),
        u8::from(now.month()),
        now.day()
    )
}

pub fn parse_date(input: &str) -> Result<Date> {
    let trimmed = input.trim();
    let formats = [
        format_description!("[year]-[month]-[day]"),
        format_description!("[day]/[month]/[year]"),
        format_description!("[day padding:none]/[month padding:none]/[year]"),
        format_description!("[day]-[month]-[year]"),
        format_description!("[day].[month].[year]"),
        format_description!("[year]/[month]/[day]"),
    ];
    for fmt in formats {
        if let Ok(date) = Date::parse(trimmed, fmt) {
            return Ok(date);
        }
    }
    Err(Error::InvalidDateTime(input.to_string()))
}

/// Parse a timestamp from a statement/email. Naive timestamps are interpreted as
/// UTC; the local calendar date is kept separately in `occurred_date`.
pub fn parse_datetime(input: &str) -> Result<OffsetDateTime> {
    let trimmed = input.trim();

    if let Ok(dt) = OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc3339) {
        return Ok(dt);
    }

    let formats = [
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
        format_description!("[year]-[month]-[day] [hour]:[minute]"),
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]"),
        format_description!("[year]-[month]-[day]T[hour]:[minute]"),
        format_description!("[day]/[month]/[year] [hour]:[minute]:[second]"),
        format_description!("[day]/[month]/[year] [hour]:[minute]"),
    ];
    for fmt in formats {
        if let Ok(naive) = PrimitiveDateTime::parse(trimmed, fmt) {
            return Ok(naive.assume_utc());
        }
    }

    if let Ok(date) = parse_date(trimmed) {
        return Ok(date.midnight().assume_utc());
    }

    Err(Error::InvalidDateTime(input.to_string()))
}

pub fn date_to_string(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vietnamese_statement_dates() {
        assert_eq!(
            parse_date("01/12/2026").unwrap(),
            time::macros::date!(2026 - 12 - 01)
        );
        assert_eq!(
            parse_date("1/12/2026").unwrap(),
            time::macros::date!(2026 - 12 - 01)
        );
        assert_eq!(
            parse_date("2026-12-01").unwrap(),
            time::macros::date!(2026 - 12 - 01)
        );
        assert!(parse_date("31/02/2026").is_err());
    }

    #[test]
    fn parses_datetimes() {
        let dt = parse_datetime("01/12/2026 08:30").unwrap();
        assert_eq!(dt.year(), 2026);
        assert_eq!(u8::from(dt.month()), 12);
        assert_eq!(dt.day(), 1);
        assert_eq!(dt.hour(), 8);
        assert_eq!(dt.minute(), 30);
    }

    #[test]
    fn utc_format_is_stable() {
        let dt = time::macros::datetime!(2026-12-01 08:30:00 UTC);
        assert_eq!(format_utc(dt), "2026-12-01T08:30:00.000000Z");
    }
}
