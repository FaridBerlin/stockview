use super::{
    Look, Method, MethodLine,
    math::{self, Line},
    trades::{Entry, Side},
};
use crate::{
    Bar, LinePoint,
    session::{date_of, open_of},
};

const OPENING_SECONDS: i64 = 15 * 60;
/// A smaller difference to yesterday's close does not count as a gap.
const SMALLEST_GAP: f64 = 0.005;

type Leave = Box<dyn Fn(usize, Side) -> bool>;

/// A method's lines and entries, and its rule for leaving before the stop or target.
pub struct Plan {
    pub lines: Vec<MethodLine>,
    pub entries: Vec<Entry>,
    pub leave: Leave,
}

pub fn plan(method: Method, bars: &[Bar]) -> Plan {
    match method {
        Method::OpeningRange => opening_range(bars),
        Method::Vwap => vwap_touch(bars),
        Method::Gap => gap(bars),
        Method::Scalping => scalping(bars),
        Method::Momentum => momentum(bars),
        Method::MeanReversion => mean_reversion(bars),
        Method::TrendPullback => trend_pullback(bars),
        Method::Breakout => breakout(bars),
        Method::AverageCross => average_cross(bars),
        Method::DipBuying => dip_buying(bars),
    }
}

impl Plan {
    fn new(lines: Vec<MethodLine>, entries: Vec<Entry>) -> Self {
        Self { lines, entries, leave: Box::new(|_, _| false) }
    }
}

/// One trading day within a list of bars.
struct Day<'a> {
    /// Position of the first bar in the whole list.
    start: usize,
    bars: &'a [Bar],
    previous_close: Option<f64>,
}

impl Day<'_> {
    /// How many bars belong to the first 15 minutes, and their high and low.
    /// Nothing if the data starts later that day.
    fn opening(&self) -> Option<(usize, f64, f64)> {
        let open = open_of(date_of(self.bars[0].time));
        if self.bars[0].time != open {
            return None;
        }
        let count = self.bars.iter().take_while(|b| b.time < open + OPENING_SECONDS).count();
        let (high, low) = extremes(&self.bars[..count])?;
        Some((count, high, low))
    }

    fn level(&self, price: f64) -> Vec<LinePoint> {
        self.bars.iter().map(|b| LinePoint { time: b.time, value: price }).collect()
    }
}

fn days(bars: &[Bar]) -> Vec<Day<'_>> {
    let mut start = 0;
    let mut previous_close = None;
    bars.chunk_by(|a, b| date_of(a.time) == date_of(b.time))
        .map(|chunk| {
            let day = Day { start, bars: chunk, previous_close };
            start += chunk.len();
            previous_close = chunk.last().map(|b| b.close);
            day
        })
        .collect()
}

fn extremes(bars: &[Bar]) -> Option<(f64, f64)> {
    bars.iter().map(|b| (b.high, b.low)).reduce(|a, b| (a.0.max(b.0), a.1.min(b.1)))
}

/// The far side of the last `count` bars up to and including `i`: where a stop would go.
fn behind(bars: &[Bar], i: usize, count: usize, side: Side) -> f64 {
    let (high, low) = extremes(&bars[(i + 1).saturating_sub(count)..=i]).expect("there is at least one bar");
    match side {
        Side::Buy => low,
        Side::Short => high,
    }
}

/// An entry whose target is `reward` times as far away as its stop.
fn entry(bars: &[Bar], bar: usize, side: Side, stop: f64, reward: f64) -> Entry {
    let close = bars[bar].close;
    Entry { bar, side, stop, target: Some(close + (close - stop) * reward) }
}

fn line(name: &'static str, look: Look, bars: &[Bar], values: &Line) -> MethodLine {
    let points = bars.iter().zip(values).filter_map(|(b, v)| Some(LinePoint { time: b.time, value: (*v)? }));
    MethodLine { name, look, pieces: vec![points.collect()] }
}

fn vwap(bars: &[Bar]) -> (Line, MethodLine) {
    let mut values = Vec::with_capacity(bars.len());
    let mut pieces = Vec::new();
    for day in days(bars) {
        let (mut value, mut volume) = (0.0, 0.0);
        let mut piece = Vec::with_capacity(day.bars.len());
        for bar in day.bars {
            let typical = (bar.high + bar.low + bar.close) / 3.0;
            value += typical * bar.volume;
            volume += bar.volume;
            let average = if volume > 0.0 { value / volume } else { typical };
            values.push(Some(average));
            piece.push(LinePoint { time: bar.time, value: average });
        }
        pieces.push(piece);
    }
    (values, MethodLine { name: "VWAP", look: Look::Fast, pieces })
}

/// `Buy` where `a` crosses above `b`, `Short` where it crosses below.
fn crossing(a: &Line, b: &Line, i: usize) -> Option<Side> {
    let before = a[i.checked_sub(1)?]? - b[i - 1]?;
    let now = a[i]? - b[i]?;
    if before <= 0.0 && now > 0.0 {
        Some(Side::Buy)
    } else if before >= 0.0 && now < 0.0 {
        Some(Side::Short)
    } else {
        None
    }
}

fn opening_range(bars: &[Bar]) -> Plan {
    let (mut highs, mut lows, mut entries) = (Vec::new(), Vec::new(), Vec::new());
    for day in days(bars) {
        let Some((count, high, low)) = day.opening() else { continue };
        highs.push(day.level(high));
        lows.push(day.level(low));
        let broke = |b: &Bar| b.close > high || b.close < low;
        if let Some(i) = day.bars[count..].iter().position(broke).map(|i| day.start + count + i) {
            let (side, stop) = if bars[i].close > high { (Side::Buy, low) } else { (Side::Short, high) };
            entries.push(entry(bars, i, side, stop, 2.0));
        }
    }
    let lines = vec![
        MethodLine { name: "Range high", look: Look::Edge, pieces: highs },
        MethodLine { name: "Range low", look: Look::Edge, pieces: lows },
    ];
    Plan::new(lines, entries)
}

fn vwap_touch(bars: &[Bar]) -> Plan {
    let (values, shown) = vwap(bars);
    let mut entries = Vec::new();
    for day in days(bars) {
        for i in day.start + 3..day.start + day.bars.len() {
            let bar = &bars[i];
            for side in [Side::Buy, Side::Short] {
                let sign = side.sign();
                let beyond =
                    |i: usize, price: f64| values[i].is_some_and(|average| (price - average) * sign > 0.0);
                let near = if side == Side::Buy { bar.low } else { bar.high };
                if (i - 3..i).all(|p| beyond(p, bars[p].close)) && !beyond(i, near) && beyond(i, bar.close) {
                    entries.push(entry(bars, i, side, behind(bars, i, 1, side), 2.0));
                }
            }
        }
    }
    Plan::new(vec![shown], entries)
}

fn gap(bars: &[Bar]) -> Plan {
    let (mut closes, mut entries) = (Vec::new(), Vec::new());
    for day in days(bars) {
        let (Some(previous), Some((count, high, low))) = (day.previous_close, day.opening()) else {
            continue;
        };
        let first = day.bars[0].open;
        if (first / previous - 1.0).abs() < SMALLEST_GAP {
            continue;
        }
        closes.push(day.level(previous));
        let broke = |b: &Bar| b.close > high || b.close < low;
        let Some(i) = day.bars[count..].iter().position(broke).map(|i| day.start + count + i) else {
            continue;
        };
        let (side, stop) = if bars[i].close > high { (Side::Buy, low) } else { (Side::Short, high) };
        let with_gap = (first - previous) * side.sign() > 0.0;
        let planned = entry(bars, i, side, stop, 2.0);
        entries.push(if with_gap { planned } else { Entry { target: Some(previous), ..planned } });
    }
    let lines = vec![MethodLine { name: "Yesterday's close", look: Look::Edge, pieces: closes }];
    Plan::new(lines, entries)
}

fn scalping(bars: &[Bar]) -> Plan {
    let (fast, slow) = (math::ema(bars, 9), math::ema(bars, 21));
    let (average, _) = vwap(bars);
    let entries = (0..bars.len())
        .filter_map(|i| {
            let side = crossing(&fast, &slow, i)?;
            ((bars[i].close - average[i]?) * side.sign() > 0.0)
                .then(|| entry(bars, i, side, behind(bars, i, 5, side), 1.0))
        })
        .collect();
    let lines =
        vec![line("9-bar average", Look::Fast, bars, &fast), line("21-bar average", Look::Slow, bars, &slow)];
    Plan::new(lines, entries)
}

fn momentum(bars: &[Bar]) -> Plan {
    let highest = math::highest_before(bars, 20);
    let entries = (20..bars.len())
        .filter(|&i| {
            let usual = bars[i - 20..i].iter().map(|b| b.volume).sum::<f64>() / 20.0;
            highest[i].is_some_and(|h| bars[i].close > h) && bars[i].volume >= 2.0 * usual
        })
        .map(|i| entry(bars, i, Side::Buy, behind(bars, i, 3, Side::Buy), 2.0))
        .collect();
    Plan::new(vec![line("20-bar high", Look::Edge, bars, &highest)], entries)
}

fn mean_reversion(bars: &[Bar]) -> Plan {
    let (middle, lower, upper) = math::bollinger(bars, 20);
    let rsi = math::rsi(bars, 14);
    let entries = (1..bars.len())
        .filter_map(|i| {
            let p = i - 1;
            let (low, high, strength) = (lower[p]?, upper[p]?, rsi[p]?);
            let side = if bars[p].close < low && strength < 30.0 && bars[i].close > lower[i]? {
                Side::Buy
            } else if bars[p].close > high && strength > 70.0 && bars[i].close < upper[i]? {
                Side::Short
            } else {
                return None;
            };
            Some(Entry { bar: i, side, stop: behind(bars, i, 3, side), target: middle[i] })
        })
        .collect();
    let lines = vec![
        line("Upper band", Look::Edge, bars, &upper),
        line("Middle", Look::Fast, bars, &middle),
        line("Lower band", Look::Edge, bars, &lower),
    ];
    Plan::new(lines, entries)
}

fn trend_pullback(bars: &[Bar]) -> Plan {
    let (fast, slow) = (math::sma(bars, 20), math::sma(bars, 50));
    let entries = (5..bars.len())
        .filter(|&i| {
            let rules = || {
                let (f, s) = (fast[i]?, slow[i]?);
                let came_from_above = bars[i - 1].close > fast[i - 1]?;
                Some(f > s && s > slow[i - 5]? && came_from_above && bars[i].low <= f && bars[i].close > f)
            };
            rules().unwrap_or(false)
        })
        .map(|i| entry(bars, i, Side::Buy, behind(bars, i, 3, Side::Buy), 2.0))
        .collect();
    let lines = vec![
        line("20-day average", Look::Fast, bars, &fast),
        line("50-day average", Look::Slow, bars, &slow),
    ];
    Plan::new(lines, entries)
}

/// Buys with a stop the given number of average ranges below the close, and no target.
fn buy_with_wide_stop(bars: &[Bar], ranges: f64, when: impl Fn(usize) -> Option<bool>) -> Vec<Entry> {
    let range = math::atr(bars, 14);
    (0..bars.len())
        .filter_map(|i| {
            let stop = bars[i].close - ranges * range[i]?;
            when(i)?.then_some(Entry { bar: i, side: Side::Buy, stop, target: None })
        })
        .collect()
}

fn breakout(bars: &[Bar]) -> Plan {
    let (highest, lowest) = (math::highest_before(bars, 20), math::lowest_before(bars, 10));
    let entries = buy_with_wide_stop(bars, 2.0, |i| Some(bars[i].close > highest[i]?));
    let lines =
        vec![line("20-day high", Look::Edge, bars, &highest), line("10-day low", Look::Slow, bars, &lowest)];
    let closes = closes(bars);
    Plan { lines, entries, leave: Box::new(move |i, _| lowest[i].is_some_and(|l| closes[i] < l)) }
}

fn average_cross(bars: &[Bar]) -> Plan {
    let (fast, slow) = (math::sma(bars, 20), math::sma(bars, 50));
    let entries = buy_with_wide_stop(bars, 3.0, |i| Some(crossing(&fast, &slow, i)? == Side::Buy));
    let lines = vec![
        line("20-day average", Look::Fast, bars, &fast),
        line("50-day average", Look::Slow, bars, &slow),
    ];
    Plan { lines, entries, leave: Box::new(move |i, _| crossing(&fast, &slow, i) == Some(Side::Short)) }
}

fn dip_buying(bars: &[Bar]) -> Plan {
    let (long, short, rsi) = (math::sma(bars, 200), math::sma(bars, 5), math::rsi(bars, 2));
    let entries = buy_with_wide_stop(bars, 3.0, |i| Some(bars[i].close > long[i]? && rsi[i]? < 10.0));
    let lines = vec![
        line("5-day average", Look::Fast, bars, &short),
        line("200-day average", Look::Slow, bars, &long),
    ];
    let closes = closes(bars);
    Plan { lines, entries, leave: Box::new(move |i, _| short[i].is_some_and(|s| closes[i] > s)) }
}

fn closes(bars: &[Bar]) -> Vec<f64> {
    bars.iter().map(|b| b.close).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn open(day: u32) -> i64 {
        open_of(NaiveDate::from_ymd_opt(2026, 12, day).unwrap())
    }

    /// Five-minute bars that move from one close to the next, with a wick of 0.1.
    fn session(day: u32, first: f64, closes: &[f64]) -> Vec<Bar> {
        let mut from = first;
        closes
            .iter()
            .enumerate()
            .map(|(i, &close)| {
                let open_price = std::mem::replace(&mut from, close);
                Bar {
                    time: open(day) + i as i64 * 300,
                    open: open_price,
                    high: open_price.max(close) + 0.1,
                    low: open_price.min(close) - 0.1,
                    close,
                    volume: 100.0,
                }
            })
            .collect()
    }

    fn daily(closes: impl IntoIterator<Item = f64>) -> Vec<Bar> {
        closes
            .into_iter()
            .enumerate()
            .map(|(i, close)| Bar {
                time: i as i64 * 86_400,
                open: close,
                high: close + 1.0,
                low: close - 1.0,
                close,
                volume: 100.0,
            })
            .collect()
    }

    fn found(method: Method, bars: &[Bar]) -> Vec<(usize, Side)> {
        plan(method, bars).entries.iter().map(|e| (e.bar, e.side)).collect()
    }

    #[test]
    fn opening_range_takes_the_first_break_of_each_day() {
        let mut bars = session(21, 100.0, &[101.0, 99.0, 100.0, 100.5, 102.0, 98.0]);
        bars.extend(session(22, 100.0, &[101.0, 99.0, 100.0, 98.0, 103.0]));
        assert_eq!(found(Method::OpeningRange, &bars), [(4, Side::Buy), (9, Side::Short)]);
        let first = plan(Method::OpeningRange, &bars).entries[0];
        assert!((first.stop - 98.9).abs() < 1e-9);
        assert!((first.target.unwrap() - 108.2).abs() < 1e-9);
    }

    #[test]
    fn opening_range_needs_the_opening() {
        let late = &session(21, 100.0, &[101.0, 99.0, 100.0, 100.5, 105.0])[1..];
        assert!(found(Method::OpeningRange, late).is_empty());
    }

    #[test]
    fn vwap_needs_a_touch_from_an_established_side() {
        let mut bars = session(21, 100.0, &[101.0, 102.0, 103.0, 104.0, 104.0]);
        bars[4].low = 101.0; // dips through VWAP, which is near 102, and closes above it
        assert_eq!(found(Method::Vwap, &bars), [(4, Side::Buy)]);
        assert_eq!(plan(Method::Vwap, &bars).entries[0].stop, 101.0);
    }

    #[test]
    fn gaps_either_continue_or_fill() {
        let yesterday = session(21, 100.0, &[100.0, 100.0]);
        let day = |closes: &[f64]| [yesterday.clone(), session(22, 103.0, closes)].concat();
        let up = plan(Method::Gap, &day(&[103.5, 103.0, 103.2, 104.0])).entries;
        assert_eq!((up[0].bar, up[0].side), (5, Side::Buy));
        let fill = plan(Method::Gap, &day(&[103.5, 103.0, 103.2, 102.0])).entries;
        assert_eq!((fill[0].side, fill[0].target), (Side::Short, Some(100.0)));
        let small = [yesterday.clone(), session(22, 100.2, &[100.3, 100.2, 100.3, 102.0])].concat();
        assert!(plan(Method::Gap, &small).entries.is_empty());
    }

    #[test]
    fn momentum_needs_volume() {
        let mut bars = session(21, 100.0, &[100.0; 20]);
        bars.extend(session(21, 100.0, &[102.0]).into_iter().map(|b| Bar { time: open(21) + 6000, ..b }));
        assert!(found(Method::Momentum, &bars).is_empty());
        bars[20].volume = 250.0;
        assert_eq!(found(Method::Momentum, &bars), [(20, Side::Buy)]);
    }

    #[test]
    fn mean_reversion_waits_for_the_return() {
        let mut closes = vec![100.0; 25];
        closes.extend([95.0, 94.0, 97.0]);
        let plan = plan(Method::MeanReversion, &session(21, 100.0, &closes));
        assert_eq!(plan.entries.len(), 1);
        assert_eq!((plan.entries[0].bar, plan.entries[0].side), (27, Side::Buy));
        assert!(plan.entries[0].target.unwrap() > 97.0);
    }

    #[test]
    fn scalping_and_crossover_follow_a_turn() {
        let turn = (0..60).map(|i| 200.0 - f64::from(i)).chain((0..60).map(|i| 141.0 + 2.0 * f64::from(i)));
        let bars = daily(turn);
        let crosses = found(Method::AverageCross, &bars);
        assert_eq!(crosses.len(), 1);
        assert!(crosses[0].0 > 60);
        let intraday: Vec<f64> = (0..30)
            .map(|i| 200.0 - f64::from(i))
            .chain((0..30).map(|i| 171.0 + 2.0 * f64::from(i)))
            .collect();
        assert_eq!(found(Method::Scalping, &session(21, 200.0, &intraday)).last().unwrap().1, Side::Buy);
    }

    #[test]
    fn breakout_buys_highs_and_leaves_at_lows() {
        let bars = daily((0..25).map(|_| 100.0).chain([105.0, 106.0, 90.0]));
        let plan = plan(Method::Breakout, &bars);
        assert_eq!(plan.entries.iter().map(|e| e.bar).collect::<Vec<_>>(), [25]);
        assert!(!(plan.leave)(26, Side::Buy));
        assert!((plan.leave)(27, Side::Buy));
    }

    #[test]
    fn pullback_needs_an_uptrend() {
        let mut rising: Vec<f64> = (0..80).map(|i| 100.0 + f64::from(i)).collect();
        let average = rising[60..].iter().sum::<f64>() / 20.0;
        rising.push(average + 2.0);
        let mut bars = daily(rising);
        bars[80].low = average - 1.0;
        assert_eq!(found(Method::TrendPullback, &bars), [(80, Side::Buy)]);
        let falling = daily((0..90).map(|i| 200.0 - f64::from(i)));
        assert!(found(Method::TrendPullback, &falling).is_empty());
    }

    #[test]
    fn dip_buying_needs_a_long_uptrend() {
        let rising = (0..210).map(|i| 100.0 + f64::from(i));
        let bars = daily(rising.chain([299.0, 290.0, 308.0]));
        let plan = plan(Method::DipBuying, &bars);
        assert_eq!(plan.entries.first().map(|e| e.bar), Some(210));
        assert!((plan.leave)(212, Side::Buy));
        assert!(found(Method::DipBuying, &daily((0..210).map(|i| 400.0 - f64::from(i)))).is_empty());
    }
}
