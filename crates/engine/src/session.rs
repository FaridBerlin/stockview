//! Trading hours. US stocks trade from 9:30 to 16:00 New York time, and on a few days to 13:00.

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Weekday};
use chrono_tz::America::New_York;

use crate::Timeframe;

/// The length of a normal trading day. Use [`close_of`] to find out when a day ends.
pub const FULL_SESSION: i64 = 6 * 3600 + 1800;
const SHORT_SESSION: i64 = 3 * 3600 + 1800;

pub fn date_of(time: i64) -> NaiveDate {
    DateTime::from_timestamp(time, 0)
        .expect("timestamps are within the supported range")
        .with_timezone(&New_York)
        .date_naive()
}

/// When trading opens on `date`, in Unix seconds.
pub fn open_of(date: NaiveDate) -> i64 {
    let local = date.and_hms_opt(9, 30, 0).expect("9:30 is a valid time");
    // Clocks change at 2:00 at night, so 9:30 always exists exactly once.
    New_York.from_local_datetime(&local).single().expect("9:30 is unambiguous").timestamp()
}

/// When regular trading ends on `date`, in Unix seconds.
pub fn close_of(date: NaiveDate) -> i64 {
    open_of(date) + if closes_early(date) { SHORT_SESSION } else { FULL_SESSION }
}

/// Whether the exchanges close at 13:00: before Independence Day and Christmas, and after
/// Thanksgiving. If the holiday itself is on a weekend, there is no short day, because the
/// exchanges are closed on the weekday next to it instead.
fn closes_early(date: NaiveDate) -> bool {
    use Weekday::{Fri, Sat, Sun};
    match (date.month(), date.day(), date.weekday()) {
        (7, 3, day) | (12, 24, day) => !matches!(day, Fri | Sat | Sun),
        // The day after the fourth Thursday.
        (11, 23..=29, Fri) => true,
        _ => false,
    }
}

/// Whether `time` falls in regular trading hours. Holidays are not taken into account.
pub fn is_regular_hours(time: i64) -> bool {
    let date = date_of(time);
    (open_of(date)..close_of(date)).contains(&time)
}

/// The next weekday after `date`. Holidays are not taken into account.
pub fn next_weekday(date: NaiveDate) -> NaiveDate {
    let mut next = date + Days::new(1);
    while matches!(next.weekday(), Weekday::Sat | Weekday::Sun) {
        next = next + Days::new(1);
    }
    next
}

/// The opening time of the bar that `time` belongs to.
pub fn bar_start(timeframe: Timeframe, time: i64) -> i64 {
    match timeframe {
        Timeframe::OneMinute => time - time.rem_euclid(60),
        Timeframe::TwoMinutes => time - time.rem_euclid(120),
        Timeframe::FiveMinutes => time - time.rem_euclid(300),
        Timeframe::FifteenMinutes => time - time.rem_euclid(900),
        Timeframe::Hour => {
            // Counted from the open, so the first bar is 9:30 to 10:30.
            let open = open_of(date_of(time));
            open + (time - open).div_euclid(3600) * 3600
        }
        Timeframe::Day => open_of(date_of(time)),
        Timeframe::Week => {
            let date = date_of(time);
            open_of(date - Days::new(date.weekday().num_days_from_monday().into()))
        }
    }
}

/// When the bar that opened at `start` is finished.
pub fn bar_end(timeframe: Timeframe, start: i64) -> i64 {
    let date = date_of(start);
    let length = match timeframe {
        Timeframe::OneMinute => 60,
        Timeframe::TwoMinutes => 120,
        Timeframe::FiveMinutes => 300,
        Timeframe::FifteenMinutes => 900,
        Timeframe::Hour => 3600,
        Timeframe::Day => FULL_SESSION,
        // Weeks open on Monday and end on Friday.
        Timeframe::Week => return close_of(date + Days::new(4)),
    };
    (start + length).min(close_of(date))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        New_York.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp()
    }

    #[test]
    fn opens_at_half_past_nine_in_summer_and_winter() {
        let day = |m| NaiveDate::from_ymd_opt(2026, m, 15).unwrap();
        assert_eq!(open_of(day(1)).rem_euclid(86400), 14 * 3600 + 1800);
        assert_eq!(open_of(day(7)).rem_euclid(86400), 13 * 3600 + 1800);
    }

    #[test]
    fn finds_the_start_of_each_bar() {
        let time = at(2026, 12, 23, 11, 47); // a Wednesday
        let expect = |tf, start| assert_eq!(bar_start(tf, time), start, "{tf:?}");
        expect(Timeframe::OneMinute, time);
        expect(Timeframe::TwoMinutes, at(2026, 12, 23, 11, 46));
        expect(Timeframe::FiveMinutes, at(2026, 12, 23, 11, 45));
        expect(Timeframe::FifteenMinutes, at(2026, 12, 23, 11, 45));
        expect(Timeframe::Hour, at(2026, 12, 23, 11, 30));
        expect(Timeframe::Day, at(2026, 12, 23, 9, 30));
        expect(Timeframe::Week, at(2026, 12, 21, 9, 30));
    }

    #[test]
    fn finds_the_end_of_each_bar() {
        assert_eq!(bar_end(Timeframe::Hour, at(2026, 12, 23, 11, 30)), at(2026, 12, 23, 12, 30));
        assert_eq!(bar_end(Timeframe::Hour, at(2026, 12, 23, 15, 30)), at(2026, 12, 23, 16, 0));
        assert_eq!(bar_end(Timeframe::Day, at(2026, 12, 23, 9, 30)), at(2026, 12, 23, 16, 0));
        assert_eq!(bar_end(Timeframe::Week, at(2026, 12, 21, 9, 30)), at(2026, 12, 25, 16, 0));
    }

    /// Compared with the calendars that the New York Stock Exchange published for these years.
    #[test]
    fn knows_the_short_days() {
        let first = NaiveDate::from_ymd_opt(2020, 7, 6).unwrap();
        let short: Vec<_> = first
            .iter_days()
            .take_while(|d| d.year() < 2029)
            .filter(|d| closes_early(*d))
            .map(|d| d.to_string())
            .collect();
        let expected = [
            "2020-11-27",
            "2020-12-24",
            "2021-11-26",
            "2022-11-25",
            "2023-07-03",
            "2023-11-24",
            "2024-07-03",
            "2024-11-29",
            "2024-12-24",
            "2025-07-03",
            "2025-11-28",
            "2025-12-24",
            "2026-11-27",
            "2026-12-24",
            "2027-11-26",
            "2028-07-03",
            "2028-11-24",
        ];
        assert_eq!(short, expected);
    }

    #[test]
    fn short_days_end_at_one() {
        assert!(is_regular_hours(at(2026, 12, 24, 12, 59)));
        assert!(!is_regular_hours(at(2026, 12, 24, 13, 0)));
        assert!(is_regular_hours(at(2026, 12, 23, 13, 0)));
        assert_eq!(bar_end(Timeframe::Hour, at(2026, 12, 24, 12, 30)), at(2026, 12, 24, 13, 0));
        assert_eq!(bar_end(Timeframe::Day, at(2026, 12, 24, 9, 30)), at(2026, 12, 24, 13, 0));
        assert_eq!(bar_end(Timeframe::Week, at(2026, 11, 23, 9, 30)), at(2026, 11, 27, 13, 0));
    }

    #[test]
    fn skips_weekends() {
        let friday = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        assert_eq!(next_weekday(friday), NaiveDate::from_ymd_opt(2026, 12, 28).unwrap());
    }
}
