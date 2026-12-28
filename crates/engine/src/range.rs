use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{
    Bar, Timeframe,
    session::{bar_end, close_of, date_of, open_of},
};

/// How much time a chart shows at first.
///
/// Hours count only while the market is open, so "4 hours" shows four hours of prices also at
/// night, on weekends and right after the open. It then reaches back into the day before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "4h")]
    FourHours,
    #[serde(rename = "8h")]
    EightHours,
    /// Since the same time on the trading day before. After the close, that is the whole last day.
    #[serde(rename = "1D")]
    Day,
    /// Since the same time seven days ago.
    #[serde(rename = "1W")]
    Week,
    /// Since the same date six months ago.
    #[serde(rename = "6M")]
    HalfYear,
}

impl Range {
    /// When the range starts, counted back from the end of the newest bar.
    pub fn start(self, timeframe: Timeframe, bars: &[Bar]) -> Option<i64> {
        let last = bars.last()?;
        let end = bar_end(timeframe, last.time);
        let today = date_of(last.time);
        let same_time = |date: NaiveDate| open_of(date) + (end - open_of(today));
        Some(match self {
            Self::Hour => trading_hours_before(bars, end, 1),
            Self::FourHours => trading_hours_before(bars, end, 4),
            Self::EightHours => trading_hours_before(bars, end, 8),
            Self::Day if end >= close_of(today) => open_of(today),
            Self::Day => match bars.iter().rev().map(|b| date_of(b.time)).find(|d| *d != today) {
                // If the day before was short, today may have gone on for longer already.
                Some(before) => same_time(before).min(close_of(before)),
                None => open_of(today),
            },
            Self::Week => same_time(today - Days::new(7)),
            Self::HalfYear => open_of(today - Months::new(6)),
        })
    }
}

/// Days without any bars, such as holidays, are skipped.
fn trading_hours_before(bars: &[Bar], end: i64, hours: i64) -> i64 {
    let mut missing = hours * 3600;
    let mut start = end;
    for day in bars.chunk_by(|a, b| date_of(a.time) == date_of(b.time)).rev() {
        let date = date_of(day[0].time);
        let until = close_of(date).min(end);
        start = (until - missing).max(open_of(date));
        missing -= until - start;
        if missing == 0 {
            break;
        }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use chrono_tz::America::New_York;

    fn at(month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        New_York.with_ymd_and_hms(2026, month, day, hour, minute, 0).unwrap().timestamp()
    }

    /// Five-minute bars for the given December days. The last bar opens at `last`.
    fn bars(days: &[u32], last: i64) -> Vec<Bar> {
        days.iter()
            .map(|&d| date_of(at(12, d, 12, 0)))
            .flat_map(|date| (open_of(date)..close_of(date)).step_by(300))
            .filter(|&time| time <= last)
            .map(|time| Bar { time, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 })
            .collect()
    }

    fn start(range: Range, days: &[u32], last: i64) -> i64 {
        range.start(Timeframe::FiveMinutes, &bars(days, last)).unwrap()
    }

    #[test]
    fn hours_are_counted_back_from_the_newest_price() {
        let days = [21, 22, 23];
        let now = at(12, 23, 14, 55);
        assert_eq!(start(Range::Hour, &days, now), at(12, 23, 14, 0));
        assert_eq!(start(Range::FourHours, &days, now), at(12, 23, 11, 0));
        // 5.5 hours today and 2.5 the day before.
        assert_eq!(start(Range::EightHours, &days, now), at(12, 22, 13, 30));
    }

    #[test]
    fn hours_reach_back_right_after_the_open_and_when_closed() {
        let days = [21, 22, 23];
        assert_eq!(start(Range::FourHours, &days, at(12, 23, 9, 30)), at(12, 22, 12, 5));
        assert_eq!(start(Range::FourHours, &days, at(12, 23, 15, 55)), at(12, 23, 12, 0));
    }

    #[test]
    fn hours_respect_short_days_and_holidays() {
        // The 24th ended at 13:00, the 25th was a holiday, and Monday the 28th has just opened.
        let days = [23, 24, 28];
        assert_eq!(start(Range::FourHours, &days, at(12, 28, 9, 55)), at(12, 24, 9, 30));
        assert_eq!(start(Range::EightHours, &days, at(12, 28, 9, 55)), at(12, 23, 12, 0));
        assert_eq!(start(Range::EightHours, &[28], at(12, 28, 9, 55)), at(12, 28, 9, 30));
    }

    #[test]
    fn a_day_is_the_whole_last_day_or_since_the_same_time() {
        assert_eq!(start(Range::Day, &[22, 23], at(12, 23, 15, 55)), at(12, 23, 9, 30));
        assert_eq!(start(Range::Day, &[22, 23], at(12, 23, 10, 55)), at(12, 22, 11, 0));
        assert_eq!(start(Range::Day, &[23, 24], at(12, 24, 12, 55)), at(12, 24, 9, 30));
        assert_eq!(start(Range::Day, &[24, 28], at(12, 28, 14, 55)), at(12, 24, 13, 0));
    }

    #[test]
    fn longer_ranges_go_by_the_calendar() {
        assert_eq!(start(Range::Week, &[23], at(12, 23, 10, 55)), at(12, 16, 11, 0));
        assert_eq!(start(Range::Week, &[23], at(12, 23, 15, 55)), at(12, 16, 16, 0));
        // Half a year back, the clocks were set to summer time.
        assert_eq!(start(Range::HalfYear, &[23], at(12, 23, 10, 55)), at(6, 23, 9, 30));
        assert_eq!(Range::Week.start(Timeframe::Day, &[]), None);
    }
}
