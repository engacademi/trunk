//! The few date formats Trunk prints, stores and shows, without a calendar library.
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

struct Civil {
    year: i64,
    month: usize,
    day: i64,
    weekday: usize,
    clock: (i64, i64, i64),
}

/// The proleptic Gregorian date of a moment, `offset` minutes east of UTC.
fn civil(seconds: i64, offset: i32) -> Civil {
    let local = seconds + i64::from(offset) * 60;
    let days = local.div_euclid(86_400);
    let second = local.rem_euclid(86_400);
    // Years that start in March put the leap day last, which makes every month length regular.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let month = (march_month + 2) % 12 + 1;
    Civil {
        year: year_of_era + era * 400 + i64::from(month <= 2),
        month: month as usize,
        day: day_of_year - (153 * march_month + 2) / 5 + 1,
        weekday: (days + 4).rem_euclid(7) as usize,
        clock: (second / 3_600, second / 60 % 60, second % 60),
    }
}

/// `2026-12-26`, as the author's own calendar showed it.
pub(crate) fn date(seconds: i64, offset: i32) -> String {
    let c = civil(seconds, offset);
    format!("{:04}-{:02}-{:02}", c.year, c.month, c.day)
}

/// `2026-12-26T13:20:00Z`, the form the website's API uses.
pub(crate) fn iso(seconds: i64) -> String {
    let (hour, minute, second) = civil(seconds, 0).clock;
    format!("{}T{hour:02}:{minute:02}:{second:02}Z", date(seconds, 0))
}

/// The moment that `iso` wrote.
pub fn from_iso(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    // The inverse of `civil`: years start in March.
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some(days * 86_400 + number(11..13)? * 3_600 + number(14..16)? * 60 + number(17..19)?)
}

/// The moment in the `Date` header of an answer: `Sat, 26 Dec 2026 18:20:00 GMT`.
pub(crate) fn from_http(text: &str) -> Option<i64> {
    let month = MONTHS
        .iter()
        .position(|name| text.get(8..11) == Some(name))?
        + 1;
    from_iso(&format!(
        "{}-{month:02}-{}T{}",
        text.get(12..16)?,
        text.get(5..7)?,
        text.get(17..25)?
    ))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Sat Dec 26 13:20:00 2026 -0500`, as Git prints it.
pub(crate) fn full(seconds: i64, offset: i32) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let c = civil(seconds, offset);
    let (hour, minute, second) = c.clock;
    let sign = if offset < 0 { '-' } else { '+' };
    let (oh, om) = (offset.abs() / 60, offset.abs() % 60);
    format!(
        "{} {} {} {hour:02}:{minute:02}:{second:02} {} {sign}{oh:02}{om:02}",
        DAYS[c.weekday],
        MONTHS[c.month - 1],
        c.day,
        c.year
    )
}

/// "5 minutes ago". A moment in the future means the clock was changed, so say the date instead of a negative time.
pub fn ago(then: i64, now: i64) -> String {
    match now - then {
        ..-60 => format!("on {}", date(then, 0)),
        -60..60 => "just now".into(),
        s => format!("{} ago", span(s)),
    }
}

/// "5 minutes", for a minute or more.
pub(crate) fn span(seconds: i64) -> String {
    let count = |n: i64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match seconds {
        ..3_600 => count(seconds / 60, "minute"),
        3_600..86_400 => count(seconds / 3_600, "hour"),
        _ => count(seconds / 86_400, "day"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_match_git() {
        assert_eq!(full(0, 0), "Thu Jan 1 00:00:00 1970 +0000");
        assert_eq!(full(1_798_290_000, -300), "Sat Dec 26 08:00:00 2026 -0500");
        assert_eq!(full(951_782_400, 330), "Tue Feb 29 05:30:00 2000 +0530");
        assert_eq!(date(1_798_290_000, 840), "2026-12-27");
        assert_eq!(date(-1, 0), "1969-12-31");
        assert_eq!(iso(1_798_290_000), "2026-12-26T13:00:00Z");
        for moment in [0, 951_782_399, 951_868_800, 1_798_290_061, 4_102_444_799] {
            assert_eq!(from_iso(&iso(moment)), Some(moment));
        }
        assert_eq!(
            from_http("Sat, 26 Dec 2026 13:00:00 GMT"),
            Some(1_798_290_000)
        );
        assert_eq!(from_http("soon"), None);
    }

    #[test]
    fn elapsed_time_is_said_plainly() {
        for (seconds, words) in [
            (0, "just now"),
            (59, "just now"),
            (60, "1 minute ago"),
            (300, "5 minutes ago"),
            (7_200, "2 hours ago"),
            (86_400, "1 day ago"),
            (40 * 86_400, "40 days ago"),
        ] {
            assert_eq!(ago(1_000_000, 1_000_000 + seconds), words);
        }
        assert_eq!(ago(1_798_290_000, 1_798_290_000 - 172_800), "on 2026-12-26");
    }
}
