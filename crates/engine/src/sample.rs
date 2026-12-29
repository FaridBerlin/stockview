use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use chrono::NaiveDate;

use crate::{
    Bar, Changes, Feed, FeedError, FeedInfo, Market, Quote, Stock, Timeframe, Trade, chart::apply_trade,
    search::search, session::next_weekday,
};

const BAR_SECONDS: i64 = 300;
/// The invented companies trade in New York.
const MARKET: Market = Market::NewYork;
const BARS_PER_DAY: usize = (MARKET.full_session() / BAR_SECONDS) as usize;
const INTRADAY_DAYS: usize = 60;
const MINUTE_DAYS: usize = 5;
const TRADES_PER_SECOND: f64 = 5.0;
/// Simulated time runs faster than real time, so new candles appear while you watch.
const SPEED: f64 = 10.0;

/// Invented companies, so made-up prices are never mistaken for a real stock's.
/// Each has a starting price, a daily drift and a typical daily move.
const STOCKS: [(&str, &str, f64, f64, f64); 8] = [
    ("NRDV", "Nordvik Shipping", 84.0, 0.0005, 0.016),
    ("HALO", "Halden Optics", 212.0, 0.0007, 0.021),
    ("KEST", "Kestrel Aerospace", 147.0, 0.0003, 0.014),
    ("BRUN", "Brunnen Water", 46.0, 0.0002, 0.009),
    ("TILT", "Tilt Robotics", 31.0, 0.0011, 0.034),
    ("MOOR", "Moorland Foods", 63.0, -0.0001, 0.008),
    ("VOLT", "Voltaire Batteries", 118.0, -0.0004, 0.027),
    ("GRAN", "Granary Bank", 95.0, 0.0003, 0.011),
];

struct Series {
    symbol: &'static str,
    name: &'static str,
    swing: f64,
    random: Random,
    /// Five-minute bars.
    bars: Vec<Bar>,
    previous_close: f64,
}

/// Simulated prices for trying the app without an account or a network connection.
pub struct SampleFeed(Mutex<Simulation>);

struct Simulation {
    series: Vec<Series>,
    day: NaiveDate,
    /// Seconds of simulated trading since `day` opened.
    elapsed: f64,
    last_poll: Instant,
}

impl SampleFeed {
    /// Creates history up to the last session that ended before `now` (Unix seconds).
    /// Live trading then continues with the session after it.
    pub fn new(now: i64) -> Self {
        let mut days = Vec::new();
        let mut day = NaiveDate::from_ymd_opt(2024, 1, 2).expect("a valid date");
        while MARKET.close_of(day) <= now {
            days.push(day);
            day = next_weekday(day);
        }
        let series = STOCKS
            .iter()
            .map(|&(symbol, name, start, drift, swing)| {
                let mut random = Random::new(symbol);
                let bars = history(&mut random, &days, start, drift, swing);
                let previous_close = bars.last().map_or(start, |b| b.close);
                Series { symbol, name, swing, random, bars, previous_close }
            })
            .collect();
        Self(Mutex::new(Simulation { series, day, elapsed: 0.0, last_poll: Instant::now() }))
    }

    fn lock(&self) -> MutexGuard<'_, Simulation> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Series {
    fn quote(&self) -> Quote {
        Quote {
            symbol: self.symbol.to_owned(),
            price: self.bars.last().map_or(self.previous_close, |b| b.close),
            previous_close: self.previous_close,
            decimals: 2,
        }
    }

    fn stock(&self) -> Stock {
        Stock::us(self.symbol, self.name)
    }
}

impl Simulation {
    fn now(&self) -> i64 {
        MARKET.open_of(self.day) + self.elapsed as i64
    }

    fn find(&self, symbol: &str) -> Result<&Series, FeedError> {
        self.series
            .iter()
            .find(|s| s.symbol == symbol)
            .ok_or_else(|| FeedError::UnknownSymbol(symbol.to_owned()))
    }

    /// Runs the simulated market for `seconds` of real time.
    fn advance(&mut self, seconds: f64) -> Vec<(String, Trade)> {
        self.elapsed += seconds * SPEED;
        if self.now() >= MARKET.close_of(self.day) {
            self.elapsed = 0.0;
            self.day = next_weekday(self.day);
            for s in &mut self.series {
                s.previous_close = s.bars.last().map_or(s.previous_close, |b| b.close);
            }
        }
        let time = self.now();
        let chance = (seconds * TRADES_PER_SECOND).min(1.0);
        // Scaled so that a full session of trades adds up to the stock's typical daily move.
        let trades_per_session = MARKET.full_session() as f64 / SPEED * TRADES_PER_SECOND;
        let mut trades = Vec::new();
        for s in &mut self.series {
            if s.random.next() >= chance {
                continue;
            }
            let last = s.bars.last().map_or(s.previous_close, |b| b.close);
            let step = s.random.normal() * s.swing / trades_per_session.sqrt();
            let trade = Trade {
                time,
                price: cents(last * step.exp()).max(0.01),
                size: (150.0 * (0.4 + s.random.next())).round(),
            };
            apply_trade(&mut s.bars, MARKET, Timeframe::FiveMinutes, &trade);
            trades.push((s.symbol.to_owned(), trade));
        }
        trades
    }
}

impl Feed for SampleFeed {
    fn info(&self) -> FeedInfo {
        FeedInfo {
            id: "sample",
            label: "Sample data",
            description: "Invented companies and prices. Time runs ten times faster than in a real market.",
            starter_symbols: &["NRDV", "HALO", "KEST", "BRUN", "TILT"],
            europe: false,
        }
    }

    fn market(&self, _symbol: &str) -> Market {
        MARKET
    }

    fn now(&self, _symbol: &str) -> i64 {
        self.lock().now()
    }

    fn search(&self, query: &str) -> Result<Vec<Stock>, FeedError> {
        let stocks: Vec<_> = self.lock().series.iter().map(Series::stock).collect();
        Ok(search(query, stocks.iter(), |_| 0.0))
    }

    fn describe(&self, symbols: &[String]) -> Vec<Stock> {
        let simulation = self.lock();
        symbols.iter().filter_map(|s| simulation.find(s).ok()).map(Series::stock).collect()
    }

    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError> {
        let simulation = self.lock();
        let bars = &simulation.find(symbol)?.bars;
        if matches!(timeframe, Timeframe::OneMinute | Timeframe::TwoMinutes) {
            let from = bars.len().saturating_sub(MINUTE_DAYS * BARS_PER_DAY);
            let now = simulation.now();
            return Ok(bars[from..].iter().flat_map(|bar| minutes(bar, now)).collect());
        }
        let from =
            if timeframe.is_intraday() { bars.len().saturating_sub(INTRADAY_DAYS * BARS_PER_DAY) } else { 0 };
        Ok(bars[from..].to_vec())
    }

    fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        let simulation = self.lock();
        Ok(symbols.iter().filter_map(|s| simulation.find(s).ok()).map(Series::quote).collect())
    }

    /// Every sample stock is always simulated, so there is nothing to choose.
    fn watch(&self, _symbols: &[String]) {}

    fn poll(&self) -> Changes {
        let mut simulation = self.lock();
        let now = Instant::now();
        let seconds = (now - simulation.last_poll).as_secs_f64().min(1.0);
        simulation.last_poll = now;
        let trades = simulation.advance(seconds);
        // At most one trade per stock happens in one step, so no quote is repeated.
        let quotes = trades.iter().filter_map(|(s, _)| simulation.find(s).ok()).map(Series::quote).collect();
        Changes { trades, quotes }
    }
}

fn history(random: &mut Random, days: &[NaiveDate], start: f64, drift: f64, swing: f64) -> Vec<Bar> {
    let step = swing / (BARS_PER_DAY as f64).sqrt();
    let mut bars = Vec::with_capacity(days.len() * BARS_PER_DAY);
    let mut price = start;
    for &day in days {
        let open = MARKET.open_of(day);
        let bars_today = ((MARKET.close_of(day) - open) / BAR_SECONDS) as usize;
        price *= (random.normal() * swing * 0.35).exp(); // overnight gap
        let trend = drift + random.normal() * swing * 0.3;
        let activity = (random.normal() * 0.35).exp();
        for i in 0..bars_today {
            let from = price;
            price *= (trend / BARS_PER_DAY as f64 + random.normal() * step).exp();
            let mut wick = || random.normal().abs() * step * 0.45;
            // Trading is busier near the open and the close.
            let edge = (i as f64 / (bars_today - 1) as f64 - 0.5).abs() * 2.0;
            bars.push(Bar {
                time: open + i as i64 * BAR_SECONDS,
                open: cents(from),
                high: cents(from.max(price) * (1.0 + wick())),
                low: cents(from.min(price) * (1.0 - wick())),
                close: cents(price),
                volume: (18000.0 * activity * (0.5 + 1.8 * edge * edge) * (0.6 + random.next() * 0.8))
                    .round(),
            });
        }
    }
    bars
}

/// Splits a five-minute bar into one bar for each minute up to `now`. The price runs from the open
/// to one extreme, to the other, and to the close.
fn minutes(bar: &Bar, now: i64) -> Vec<Bar> {
    let count = ((now - bar.time) / 60 + 1).clamp(1, 5) as usize;
    let (first, second) = if bar.close >= bar.open { (bar.low, bar.high) } else { (bar.high, bar.low) };
    let corners = [bar.open, first, second, bar.close];
    let price_at = |i: usize| {
        let along = 3.0 * i as f64 / count as f64;
        let corner = (along as usize).min(2);
        corners[corner] + (corners[corner + 1] - corners[corner]) * (along - corner as f64)
    };
    (0..count)
        .map(|i| {
            let (open, close) = (cents(price_at(i)), cents(price_at(i + 1)));
            // Wicks of varying length, but never beyond the bar itself.
            let wick = |share: f64| (bar.high - bar.low) * share;
            Bar {
                time: bar.time + i as i64 * 60,
                open,
                high: cents(open.max(close) + wick([0.05, 0.12, 0.03, 0.1, 0.07][i])).min(bar.high),
                low: cents(open.min(close) - wick([0.09, 0.04, 0.12, 0.05, 0.1][i])).max(bar.low),
                close,
                volume: (bar.volume / count as f64).round(),
            }
        })
        .collect()
}

fn cents(price: f64) -> f64 {
    (price * 100.0).round() / 100.0
}

/// SplitMix64: a small repeatable generator, so sample history is the same on every start.
struct Random(u64);

impl Random {
    fn new(seed: &str) -> Self {
        Self(
            seed.bytes()
                .fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)),
        )
    }

    /// A number from 0 up to, but not including, 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A normally distributed number with mean 0 and standard deviation 1.
    fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.next()).ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Chart;

    const SUNDAY: i64 = 1_798_372_800; // 27 December 2026, 12:00 UTC

    fn quote(feed: &SampleFeed, symbol: &str) -> Quote {
        feed.quotes(&[symbol.to_owned()]).unwrap().remove(0)
    }

    #[test]
    fn history_is_ordered_sensible_and_repeatable() {
        let feed = SampleFeed::new(SUNDAY);
        let price = quote(&feed, "NRDV").price;
        for timeframe in Timeframe::ALL {
            let chart = Chart::new(MARKET, timeframe, &feed.history("NRDV", timeframe).unwrap());
            let bars = chart.bars();
            assert!(bars.len() > 100);
            assert_eq!(bars.last().unwrap().close, price);
            assert!(bars.windows(2).all(|w| w[0].time < w[1].time));
            assert!(
                bars.iter()
                    .all(|b| b.low > 0.0 && b.low <= b.open.min(b.close) && b.high >= b.open.max(b.close))
            );
        }
        let again = SampleFeed::new(SUNDAY);
        assert_eq!(
            again.history("NRDV", Timeframe::Day).unwrap(),
            feed.history("NRDV", Timeframe::Day).unwrap()
        );
    }

    #[test]
    fn live_trades_continue_on_the_next_weekday_and_move_the_quote() {
        let feed = SampleFeed::new(SUNDAY);
        let monday = MARKET.open_of(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap());
        let close = quote(&feed, "NRDV").price;
        let mut last = None;
        for _ in 0..200 {
            for (symbol, trade) in feed.lock().advance(0.05) {
                assert!(trade.time >= monday && trade.time < monday + MARKET.full_session());
                if symbol == "NRDV" {
                    last = Some(trade.price);
                }
            }
        }
        let quote = quote(&feed, "NRDV");
        assert_eq!(Some(quote.price), last);
        assert_eq!(quote.previous_close, close);
    }

    #[test]
    fn starts_a_new_day_when_a_session_ends() {
        let feed = SampleFeed::new(SUNDAY);
        for _ in 0..(MARKET.full_session() as f64 / SPEED) as usize + 1 {
            feed.lock().advance(1.0);
        }
        assert_eq!(feed.lock().day, NaiveDate::from_ymd_opt(2026, 12, 29).unwrap());
    }

    #[test]
    fn minutes_add_up_to_the_same_day_and_never_run_ahead() {
        let bar = Bar { time: 0, open: 10.0, high: 13.0, low: 9.0, close: 12.0, volume: 100.0 };
        let all = minutes(&bar, 10_000);
        assert_eq!((all.len(), all[0].open, all[4].close, all[4].time), (5, 10.0, 12.0, 240));
        assert!(all.iter().all(|m| m.low >= bar.low && m.high <= bar.high));
        let started = minutes(&bar, 70);
        assert_eq!((started.len(), started[1].close, started[1].time), (2, 12.0, 60));
    }

    #[test]
    fn short_days_have_fewer_bars() {
        let feed = SampleFeed::new(SUNDAY);
        let bars = feed.history("NRDV", Timeframe::FiveMinutes).unwrap();
        let on = |day| {
            let open = MARKET.open_of(NaiveDate::from_ymd_opt(2026, 12, day).unwrap());
            bars.iter().filter(|b| (open..open + 86_400).contains(&b.time)).count()
        };
        assert_eq!((on(23), on(24)), (78, 42));
    }

    #[test]
    fn searches_by_symbol_and_name() {
        let feed = SampleFeed::new(SUNDAY);
        assert_eq!(feed.search("volt").unwrap()[0].symbol, "VOLT");
        assert_eq!(feed.search("  shipping ").unwrap()[0].symbol, "NRDV");
        assert!(feed.search("zzz").unwrap().is_empty());
        assert!(feed.quotes(&["NOPE".into()]).unwrap().is_empty());
        assert!(feed.history("NOPE", Timeframe::Day).is_err());
    }
}
