use serde::Serialize;

use crate::{Bar, Market};

/// Entries with a smaller distance to the stop than this share of the price are skipped.
/// They would be stopped out by ordinary noise.
const SMALLEST_RISK: f64 = 0.0005;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Buy,
    Short,
}

impl Side {
    /// 1 if a rising price is good for this side, otherwise -1.
    pub fn sign(self) -> f64 {
        match self {
            Self::Buy => 1.0,
            Self::Short => -1.0,
        }
    }
}

/// A moment when a method's entry rule was met, at the close of `bar`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub bar: usize,
    pub side: Side,
    pub stop: f64,
    /// Without a target, the method's own exit rule decides.
    pub target: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Open,
    Target,
    Stop,
    /// The method's exit rule was met.
    Rule,
    /// Closed because the trading day ended.
    DayEnd,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub time: i64,
    pub side: Side,
    pub entry: f64,
    pub stop: f64,
    pub target: Option<f64>,
    /// What the entry was based on, in a few words.
    pub reason: String,
    pub outcome: Outcome,
    /// When the position was closed, or the newest bar while it is open.
    pub until: i64,
    /// The price at which the position was closed, or the last close while it is open.
    pub exit: f64,
    /// While open: the price beyond which the method's exit rule closes it, if that is a price.
    pub leave_at: Option<f64>,
    /// Profit or loss as a multiple of the risk. While open, measured at the last close.
    pub result: f64,
}

/// What following every closed setup would have brought, before costs.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Summary {
    pub closed: usize,
    pub won: usize,
    /// Average profit or loss per setup, as a multiple of the risk.
    pub average: f64,
}

impl Summary {
    pub fn of(setups: &[Setup]) -> Self {
        let results: Vec<_> =
            setups.iter().filter(|s| s.outcome != Outcome::Open).map(|s| s.result).collect();
        if results.is_empty() {
            return Self::default();
        }
        Self {
            closed: results.len(),
            won: results.iter().filter(|r| **r > 0.0).count(),
            average: results.iter().sum::<f64>() / results.len() as f64,
        }
    }
}

/// Follows each entry until it is closed. Only one position is held at a time. Day trades
/// are closed when the trading day ends, for which `day_trading` gives the current time.
///
/// When a bar reaches both the stop and the target, the stop counts, because the bar does not
/// show which came first. When the price jumps past the stop, the worse price counts.
pub fn follow(
    market: Market,
    bars: &[Bar],
    entries: &[Entry],
    day_trading: Option<i64>,
    leave: &dyn Fn(usize, Side) -> bool,
) -> Vec<Setup> {
    let mut setups = Vec::new();
    let mut free_from = 0;
    for entry in entries {
        let start = &bars[entry.bar];
        let sign = entry.side.sign();
        let risk = (start.close - entry.stop) * sign;
        let pointless = entry.target.is_some_and(|t| (t - start.close) * sign <= 0.0);
        if entry.bar < free_from || risk < start.close * SMALLEST_RISK || pointless {
            continue;
        }
        let day = market.date_of(start.time);
        let ends_day = |i: usize| {
            day_trading.is_some_and(|now| match bars.get(i + 1) {
                Some(next) => market.date_of(next.time) != day,
                None => now >= market.close_of(day),
            })
        };
        if ends_day(entry.bar) {
            continue;
        }

        let last = bars.len() - 1;
        let mut end = (last, bars[last].close, Outcome::Open);
        for (i, bar) in bars.iter().enumerate().skip(entry.bar + 1) {
            let (worst, best) = match entry.side {
                Side::Buy => (bar.low, bar.high),
                Side::Short => (bar.high, bar.low),
            };
            if (worst - entry.stop) * sign <= 0.0 {
                let jumped = (bar.open - entry.stop) * sign < 0.0;
                end = (i, if jumped { bar.open } else { entry.stop }, Outcome::Stop);
            } else if let Some(target) = entry.target.filter(|t| (best - t) * sign >= 0.0) {
                end = (i, target, Outcome::Target);
            } else if leave(i, entry.side) {
                end = (i, bar.close, Outcome::Rule);
            } else if ends_day(i) {
                end = (i, bar.close, Outcome::DayEnd);
            } else {
                continue;
            }
            break;
        }
        let (bar, price, outcome) = end;
        free_from = if outcome == Outcome::Open { usize::MAX } else { bar };
        setups.push(Setup {
            time: start.time,
            side: entry.side,
            entry: start.close,
            stop: entry.stop,
            target: entry.target,
            reason: String::new(),
            outcome,
            until: bars[bar].time,
            exit: price,
            leave_at: None,
            result: (price - start.close) * sign / risk,
        });
    }
    setups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Market::NewYork;
    use chrono::NaiveDate;

    fn open(day: u32) -> i64 {
        NewYork.open_of(NaiveDate::from_ymd_opt(2026, 12, day).unwrap())
    }

    /// Bars given as (open, high, low, close), five minutes apart.
    fn bars(day: u32, prices: &[(f64, f64, f64, f64)]) -> Vec<Bar> {
        prices
            .iter()
            .enumerate()
            .map(|(i, &(o, h, l, c))| Bar {
                time: open(day) + i as i64 * 300,
                open: o,
                high: h,
                low: l,
                close: c,
                volume: 1.0,
            })
            .collect()
    }

    const BUY: Entry = Entry { bar: 0, side: Side::Buy, stop: 98.0, target: Some(104.0) };
    const START: (f64, f64, f64, f64) = (99.0, 100.0, 99.0, 100.0);

    fn one(prices: &[(f64, f64, f64, f64)], entry: Entry) -> (Outcome, f64) {
        let setups = follow(NewYork, &bars(21, prices), &[entry], Some(open(21)), &|_, _| false);
        assert_eq!(setups.len(), 1);
        (setups[0].outcome, setups[0].result)
    }

    #[test]
    fn closes_at_the_target_or_the_stop() {
        assert_eq!(one(&[START, (100.0, 105.0, 99.0, 103.0)], BUY), (Outcome::Target, 2.0));
        assert_eq!(one(&[START, (100.0, 101.0, 97.0, 99.0)], BUY), (Outcome::Stop, -1.0));
        assert_eq!(one(&[START, (100.0, 101.0, 99.0, 101.0)], BUY), (Outcome::Open, 0.5));
    }

    #[test]
    fn assumes_the_worse_case() {
        // Both reached in one bar.
        assert_eq!(one(&[START, (100.0, 105.0, 97.0, 104.0)], BUY), (Outcome::Stop, -1.0));
        // Opens below the stop.
        assert_eq!(one(&[START, (96.0, 97.0, 95.0, 97.0)], BUY), (Outcome::Stop, -2.0));
    }

    #[test]
    fn short_is_the_mirror_image() {
        let entry = Entry { bar: 0, side: Side::Short, stop: 102.0, target: Some(96.0) };
        assert_eq!(one(&[START, (100.0, 101.0, 95.0, 97.0)], entry), (Outcome::Target, 2.0));
        assert_eq!(one(&[START, (100.0, 103.0, 99.0, 101.0)], entry), (Outcome::Stop, -1.0));
    }

    #[test]
    fn day_trades_end_with_the_day() {
        let mut two_days = bars(21, &[START, (100.0, 102.0, 99.0, 101.0)]);
        two_days.extend(bars(22, &[(101.0, 110.0, 101.0, 109.0)]));
        let day = follow(NewYork, &two_days, &[BUY], Some(open(21)), &|_, _| false);
        assert_eq!((day[0].outcome, day[0].result), (Outcome::DayEnd, 0.5));
        let swing = follow(NewYork, &two_days, &[BUY], None, &|_, _| false);
        assert_eq!(swing[0].outcome, Outcome::Target);
    }

    #[test]
    fn day_trades_end_when_the_market_closes() {
        // Nobody traded this stock in the last hours, so there is no bar right before the close.
        let outcome = |day, now| {
            let bars = bars(day, &[START, (100.0, 102.0, 99.0, 101.0)]);
            follow(NewYork, &bars, &[BUY], Some(now), &|_, _| false)[0].outcome
        };
        let hours = |day, hours: f64| open(day) + (hours * 3600.0) as i64;
        assert_eq!(outcome(21, hours(21, 6.4)), Outcome::Open);
        assert_eq!(outcome(21, hours(21, 6.5)), Outcome::DayEnd);
        // 24 December ends at 13:00.
        assert_eq!(outcome(24, hours(24, 3.4)), Outcome::Open);
        assert_eq!(outcome(24, hours(24, 3.5)), Outcome::DayEnd);
    }

    #[test]
    fn holds_one_position_at_a_time() {
        let prices = [START, START, (100.0, 105.0, 99.0, 104.0), START];
        let entries = [BUY, Entry { bar: 1, ..BUY }, Entry { bar: 3, ..BUY }];
        assert_eq!(follow(NewYork, &bars(21, &prices), &entries, Some(open(21)), &|_, _| false).len(), 2);
    }

    #[test]
    fn sums_up_closed_setups_only() {
        let setup = |outcome, result| Setup {
            time: 0,
            side: Side::Buy,
            entry: 1.0,
            stop: 0.5,
            target: None,
            reason: String::new(),
            outcome,
            until: 0,
            exit: 1.0,
            leave_at: None,
            result,
        };
        let summary = Summary::of(&[
            setup(Outcome::Target, 2.0),
            setup(Outcome::Stop, -1.0),
            setup(Outcome::Open, 9.0),
        ]);
        assert_eq!(summary, Summary { closed: 2, won: 1, average: 0.5 });
    }
}
