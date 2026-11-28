//! Number, date, and size formatting, matching the web app's helpers
//! (`date-format.ts`, `number-format.ts`, `storage-format.ts`,
//! `media-time.ts`) and `Intl`'s English and German output.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::i18n::{Locale, locale};

pub fn parse_date(value: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value, &Rfc3339).ok()
}

/// "now", "5 min. ago", "yesterday", "3 days ago", then "Nov 27".
pub fn relative_time(value: &str) -> String {
    let Some(date) = parse_date(value) else {
        return String::new();
    };
    relative_time_from(date, OffsetDateTime::now_utc())
}

pub fn relative_time_from(date: OffsetDateTime, now: OffsetDateTime) -> String {
    let delta = (date - now).whole_milliseconds() as i64;
    let absolute = delta.abs();
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let unit = |size: i64| {
        if delta < 0 {
            -((-delta) / size)
        } else {
            delta / size
        }
    };
    let german = locale() == Locale::De;
    if absolute < MINUTE {
        return if german { "jetzt" } else { "now" }.into();
    }
    let (amount, unit_en_one, unit_en, unit_de) = if absolute < HOUR {
        (unit(MINUTE), "min.", "min.", "Min.")
    } else if absolute < DAY {
        (unit(HOUR), "hr.", "hr.", "Std.")
    } else if absolute < 7 * DAY {
        let days = unit(DAY);
        match (days, german) {
            (-1, false) => return "yesterday".into(),
            (-1, true) => return "gestern".into(),
            (1, false) => return "tomorrow".into(),
            (1, true) => return "morgen".into(),
            (-2, true) => return "vorgestern".into(),
            (2, true) => return "übermorgen".into(),
            _ => {}
        }
        let count = days.abs();
        return match (german, delta < 0) {
            (false, true) => format!("{count} days ago"),
            (false, false) => format!("in {count} days"),
            (true, true) => format!("vor {count} Tagen"),
            (true, false) => format!("in {count} Tagen"),
        };
    } else {
        return short_date(date);
    };
    let count = amount.abs();
    match (german, delta < 0) {
        (false, true) => format!(
            "{count} {} ago",
            if count == 1 { unit_en_one } else { unit_en }
        ),
        (false, false) => format!("in {count} {unit_en}"),
        (true, true) => format!("vor {count} {unit_de}"),
        (true, false) => format!("in {count} {unit_de}"),
    }
}

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_DE: [&str; 12] = [
    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez.",
];

/// `date` in the system time zone, at the offset in effect on that day, as
/// `Intl` shows it. Today's offset would put a summer date near midnight on
/// the day before.
fn local(date: OffsetDateTime) -> OffsetDateTime {
    match time::UtcOffset::local_offset_at(date) {
        Ok(offset) => date.to_offset(offset),
        Err(_) => date,
    }
}

/// "Nov 27" / "27. Nov."
pub fn short_date(date: OffsetDateTime) -> String {
    let date = local(date);
    let month = date.month() as usize - 1;
    match locale() {
        Locale::De => format!("{}. {}", date.day(), MONTHS_DE[month]),
        Locale::En => format!("{} {}", MONTHS_EN[month], date.day()),
    }
}

/// 842 / 1.3k / 12.4k, truncated so counts never round up.
pub fn count(value: u64) -> String {
    const UNITS: [&str; 4] = ["k", "m", "b", "t"];
    if value < 1_000 {
        return value.to_string();
    }
    let mut divisor = 1_000u64;
    let mut unit = 0;
    while unit < UNITS.len() - 1 && value >= divisor * 1_000 {
        divisor *= 1_000;
        unit += 1;
    }
    let tenths = value * 10 / divisor;
    let formatted = if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        let separator = if locale() == Locale::De { ',' } else { '.' };
        format!("{}{separator}{}", tenths / 10, tenths % 10)
    };
    format!("{formatted}{}", UNITS[unit])
}

/// "0 B", "512 KiB", "1.4 GiB".
pub fn bytes(value: u64) -> String {
    if value == 0 {
        return "0 B".into();
    }
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut scaled = value as f64;
    let mut unit = 0;
    while scaled >= 1024. && unit < UNITS.len() - 1 {
        scaled /= 1024.;
        unit += 1;
    }
    let text = if scaled >= 10. || unit == 0 {
        format!("{scaled:.0}")
    } else {
        format!("{scaled:.1}")
    };
    let text = if locale() == Locale::De {
        text.replace('.', ",")
    } else {
        text
    };
    format!("{text} {}", UNITS[unit])
}

/// "0:08", "1:03:20".
pub fn duration_ms(value: u64) -> String {
    let total = (value as f64 / 1000.).round() as u64;
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// "1:03.4", sub-second edit points.
pub fn trim_ms(value: u64) -> String {
    let tenths = (value as f64 / 100.).round() as u64;
    let total = tenths / 10;
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{}", tenths % 10)
    } else {
        format!("{minutes}:{seconds:02}.{}", tenths % 10)
    }
}

/// The hue `stableHue` derives from a seed, as the web's avatars use.
pub fn stable_hue(seed: &str) -> u32 {
    let mut hash: u32 = 0;
    // JavaScript hashes UTF-16 code units.
    for unit in seed.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as u32);
    }
    hash % 360
}
