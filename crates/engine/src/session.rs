//! Trading hours of the exchanges that the app knows.

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Weekday};
use chrono_tz::{America::New_York, Europe, Tz};

use crate::Timeframe;

/// Exchanges with the same opening hours, in the same time zone.
///
/// Trading hours end when continuous trading does. The closing auction a few minutes later, which
/// most European exchanges hold, is not part of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Market {
    /// All US exchanges: 9:30 to 16:00, and on a few days to 13:00.
    NewYork,
    /// Xetra: 9:00 to 17:30, and on 30 December to 14:00.
    Frankfurt,
    /// Euronext, Milan, Madrid and Vienna: 9:00 to 17:30 in Paris, and before Christmas and New Year to
    /// 14:00. Lisbon and Dublin trade at the same moments.
    Paris,
    Stockholm,
    Copenhagen,
    Helsinki,
    Oslo,
    /// The London Stock Exchange: 8:00 to 16:30, and before Christmas and New Year to 12:30.
    London,
}

const fn clock(hours: i64, minutes: i64) -> i64 {
    hours * 3600 + minutes * 60
}

impl Market {
    fn zone(self) -> Tz {
        match self {
            Self::NewYork => New_York,
            Self::Frankfurt => Europe::Berlin,
            Self::London => Europe::London,
            Self::Paris => Europe::Paris,
            Self::Stockholm => Europe::Stockholm,
            Self::Copenhagen => Europe::Copenhagen,
            Self::Helsinki => Europe::Helsinki,
            Self::Oslo => Europe::Oslo,
        }
    }

    /// The name of the time zone, such as `Europe/Berlin`.
    pub fn zone_name(self) -> &'static str {
        self.zone().name()
    }

    /// Hour and minute of the open, in local time.
    fn opening(self) -> (u32, u32) {
        match self {
            Self::NewYork => (9, 30),
            Self::Frankfurt | Self::Paris | Self::Stockholm | Self::Copenhagen | Self::Oslo => (9, 0),
            Self::Helsinki => (10, 0),
            Self::London => (8, 0),
        }
    }

    /// The length of a normal trading day. Use [`Market::close_of`] to find out when a day ends.
    pub const fn full_session(self) -> i64 {
        match self {
            Self::NewYork => clock(6, 30),
            Self::Frankfurt | Self::London | Self::Paris | Self::Stockholm | Self::Helsinki => clock(8, 30),
            Self::Copenhagen => clock(8, 0),
            Self::Oslo => clock(7, 30),
        }
    }

    /// The length of trading on `date`.
    fn session(self, date: NaiveDate) -> i64 {
        match self {
            Self::NewYork if closes_early_in_new_york(date) => clock(3, 30),
            Self::Frankfurt if (date.month(), date.day()) == (12, 30) => clock(5, 0),
            Self::Paris if matches!((date.month(), date.day()), (12, 24 | 31)) => clock(5, 0),
            Self::London if closes_early_in_london(date) => clock(4, 30),
            _ => self.full_session(),
        }
    }

    pub fn date_of(self, time: i64) -> NaiveDate {
        DateTime::from_timestamp(time, 0)
            .expect("timestamps are within the supported range")
            .with_timezone(&self.zone())
            .date_naive()
    }

    /// When trading opens on `date`, in Unix seconds.
    pub fn open_of(self, date: NaiveDate) -> i64 {
        let (hour, minute) = self.opening();
        let local = date.and_hms_opt(hour, minute, 0).expect("the opening time is valid");
        // Clocks change at night, so the opening time always exists exactly once.
        self.zone().from_local_datetime(&local).single().expect("the opening time is unambiguous").timestamp()
    }

    /// When regular trading ends on `date`, in Unix seconds.
    pub fn close_of(self, date: NaiveDate) -> i64 {
        self.open_of(date) + self.session(date)
    }

    /// Whether `time` falls in regular trading hours. Holidays are not taken into account.
    pub fn is_regular_hours(self, time: i64) -> bool {
        let date = self.date_of(time);
        (self.open_of(date)..self.close_of(date)).contains(&time)
    }

    /// The opening time of the bar that `time` belongs to.
    pub fn bar_start(self, timeframe: Timeframe, time: i64) -> i64 {
        match timeframe {
            Timeframe::OneMinute => time - time.rem_euclid(60),
            Timeframe::TwoMinutes => time - time.rem_euclid(120),
            Timeframe::FiveMinutes => time - time.rem_euclid(300),
            Timeframe::FifteenMinutes => time - time.rem_euclid(900),
            Timeframe::Hour => {
                // Counted from the open, so the first bar in New York is 9:30 to 10:30.
                let open = self.open_of(self.date_of(time));
                open + (time - open).div_euclid(3600) * 3600
            }
            Timeframe::Day => self.open_of(self.date_of(time)),
            Timeframe::Week => {
                let date = self.date_of(time);
                self.open_of(date - Days::new(date.weekday().num_days_from_monday().into()))
            }
        }
    }

    /// When the bar that opened at `start` is finished.
    pub fn bar_end(self, timeframe: Timeframe, start: i64) -> i64 {
        let date = self.date_of(start);
        let length = match timeframe {
            Timeframe::OneMinute => 60,
            Timeframe::TwoMinutes => 120,
            Timeframe::FiveMinutes => 300,
            Timeframe::FifteenMinutes => 900,
            Timeframe::Hour => 3600,
            Timeframe::Day => self.full_session(),
            // Weeks open on Monday and end on Friday.
            Timeframe::Week => return self.close_of(date + Days::new(4)),
        };
        (start + length).min(self.close_of(date))
    }
}

/// Whether the US exchanges close at 13:00: before Independence Day and Christmas, and after
/// Thanksgiving. If the holiday itself is on a weekend, there is no short day, because the
/// exchanges are closed on the weekday next to it instead.
fn closes_early_in_new_york(date: NaiveDate) -> bool {
    use Weekday::{Fri, Sat, Sun};
    match (date.month(), date.day(), date.weekday()) {
        (7, 3, day) | (12, 24, day) => !matches!(day, Fri | Sat | Sun),
        // The day after the fourth Thursday.
        (11, 23..=29, Fri) => true,
        _ => false,
    }
}

/// Whether London closes at 12:30: on the last weekday before Christmas Day and before New Year's Day.
fn closes_early_in_london(date: NaiveDate) -> bool {
    match (date.month(), date.day()) {
        (12, 24 | 31) => true,
        // The 24th and 31st are on a weekend.
        (12, 22 | 23 | 29 | 30) => date.weekday() == Weekday::Fri,
        _ => false,
    }
}

/// The next weekday after `date`. Holidays are not taken into account.
pub fn next_weekday(date: NaiveDate) -> NaiveDate {
    let mut next = date + Days::new(1);
    while matches!(next.weekday(), Weekday::Sat | Weekday::Sun) {
        next = next + Days::new(1);
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use Market::{Frankfurt, London, NewYork};

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        New_York.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp()
    }

    #[test]
    fn opens_at_half_past_nine_in_summer_and_winter() {
        let day = |m| NaiveDate::from_ymd_opt(2026, m, 15).unwrap();
        assert_eq!(NewYork.open_of(day(1)).rem_euclid(86400), 14 * 3600 + 1800);
        assert_eq!(NewYork.open_of(day(7)).rem_euclid(86400), 13 * 3600 + 1800);
    }

    #[test]
    fn finds_the_start_of_each_bar() {
        let time = at(2026, 12, 23, 11, 47); // a Wednesday
        let expect = |tf, start| assert_eq!(NewYork.bar_start(tf, time), start, "{tf:?}");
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
        assert_eq!(NewYork.bar_end(Timeframe::Hour, at(2026, 12, 23, 11, 30)), at(2026, 12, 23, 12, 30));
        assert_eq!(NewYork.bar_end(Timeframe::Hour, at(2026, 12, 23, 15, 30)), at(2026, 12, 23, 16, 0));
        assert_eq!(NewYork.bar_end(Timeframe::Day, at(2026, 12, 23, 9, 30)), at(2026, 12, 23, 16, 0));
        assert_eq!(NewYork.bar_end(Timeframe::Week, at(2026, 12, 21, 9, 30)), at(2026, 12, 25, 16, 0));
    }

    /// Compared with the calendars that the New York Stock Exchange published for these years.
    #[test]
    fn knows_the_short_days() {
        let first = NaiveDate::from_ymd_opt(2020, 7, 6).unwrap();
        let short: Vec<_> = first
            .iter_days()
            .take_while(|d| d.year() < 2029)
            .filter(|d| closes_early_in_new_york(*d))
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
        assert!(NewYork.is_regular_hours(at(2026, 12, 24, 12, 59)));
        assert!(!NewYork.is_regular_hours(at(2026, 12, 24, 13, 0)));
        assert!(NewYork.is_regular_hours(at(2026, 12, 23, 13, 0)));
        assert_eq!(NewYork.bar_end(Timeframe::Hour, at(2026, 12, 24, 12, 30)), at(2026, 12, 24, 13, 0));
        assert_eq!(NewYork.bar_end(Timeframe::Day, at(2026, 12, 24, 9, 30)), at(2026, 12, 24, 13, 0));
        assert_eq!(NewYork.bar_end(Timeframe::Week, at(2026, 11, 23, 9, 30)), at(2026, 11, 27, 13, 0));
    }

    #[test]
    fn skips_weekends() {
        let friday = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        assert_eq!(next_weekday(friday), NaiveDate::from_ymd_opt(2026, 12, 28).unwrap());
    }

    fn local(zone: Tz, (y, m, d): (i32, u32, u32), (h, min): (u32, u32)) -> i64 {
        zone.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp()
    }

    #[test]
    fn european_markets_keep_their_own_hours() {
        let berlin = |day, time| local(Europe::Berlin, day, time);
        let london = |day, time| local(Europe::London, day, time);
        let (winter, summer) = ((2026, 12, 23), (2026, 7, 15));
        for day in [winter, summer] {
            let date = NaiveDate::from_ymd_opt(day.0, day.1, day.2).unwrap();
            assert_eq!(Frankfurt.open_of(date), berlin(day, (9, 0)));
            assert_eq!(Frankfurt.close_of(date), berlin(day, (17, 30)));
            assert_eq!(London.open_of(date), london(day, (8, 0)));
            assert_eq!(London.close_of(date), london(day, (16, 30)));
        }
        let time = berlin(winter, (17, 10));
        assert_eq!(Frankfurt.bar_start(Timeframe::Hour, time), berlin(winter, (17, 0)));
        assert_eq!(Frankfurt.bar_end(Timeframe::Hour, berlin(winter, (17, 0))), berlin(winter, (17, 30)));
        assert_eq!(Frankfurt.bar_end(Timeframe::Day, berlin(winter, (9, 0))), berlin(winter, (17, 30)));
    }

    #[test]
    fn european_markets_have_their_own_short_days() {
        let last = (2026, 12, 30);
        assert!(Frankfurt.is_regular_hours(local(Europe::Berlin, last, (13, 59))));
        assert!(!Frankfurt.is_regular_hours(local(Europe::Berlin, last, (14, 0))));
        assert!(London.is_regular_hours(local(Europe::London, last, (16, 29))));
        // As published by the London Stock Exchange for these years.
        let short: Vec<_> = NaiveDate::from_ymd_opt(2026, 1, 1)
            .unwrap()
            .iter_days()
            .take_while(|d| d.year() < 2029)
            .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && closes_early_in_london(*d))
            .map(|d| d.to_string())
            .collect();
        let expected = ["2026-12-24", "2026-12-31", "2027-12-24", "2027-12-31", "2028-12-22", "2028-12-29"];
        assert_eq!(short, expected);
    }
}
