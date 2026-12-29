use std::collections::HashMap;

use super::{
    Look, Method, MethodLine,
    math::{self, Line},
    trades::{Entry, Side},
};
use crate::{
    Bar, LinePoint, Market, decimals,
    levels::{LOOKBACK, LevelKind, REACH, Turn, cluster, turning_points},
};

const OPENING_SECONDS: i64 = 15 * 60;
/// A smaller difference to yesterday's close does not count as a gap.
const SMALLEST_GAP: f64 = 0.005;
/// Shorter moves, in average ranges, are too small for Fibonacci levels.
const SMALLEST_MOVE: f64 = 4.0;

type Leave = Box<dyn Fn(usize, Side) -> bool>;
type Reason = Box<dyn Fn(usize, Side) -> String>;

/// A method's lines and entries, and its rule for leaving before the stop or target.
pub struct Plan {
    pub lines: Vec<MethodLine>,
    /// See `MethodResult::parts`.
    pub parts: Vec<i64>,
    pub entries: Vec<Entry>,
    pub leave: Leave,
    /// The price at each bar beyond which `leave` applies, if it depends on a price.
    pub leave_at: Option<Line>,
    /// What an entry on this bar was based on, in a few words.
    pub reason: Reason,
}

pub fn plan(method: Method, market: Market, bars: &[Bar]) -> Plan {
    match method {
        Method::OpeningRange => opening_range(market, bars),
        Method::Vwap => vwap_touch(market, bars),
        Method::Gap => gap(market, bars),
        Method::Scalping => scalping(market, bars),
        Method::Momentum => momentum(bars),
        Method::MeanReversion => mean_reversion(bars),
        Method::TrendPullback => trend_pullback(bars),
        Method::Breakout => breakout(bars),
        Method::AverageCross => average_cross(bars),
        Method::DipBuying => dip_buying(bars),
        Method::PivotPoints => pivot_points(market, bars),
        Method::Macd => macd(bars),
        Method::Ichimoku => ichimoku(bars),
        Method::Fibonacci => fibonacci(bars),
        Method::SupportResistance => support_resistance(bars, decimals(market, bars)),
    }
}

impl Plan {
    fn new(lines: Vec<MethodLine>, entries: Vec<Entry>, reason: Reason) -> Self {
        Self { lines, parts: Vec::new(), entries, leave: Box::new(|_, _| false), leave_at: None, reason }
    }
}

/// One trading day within a list of bars.
struct Day<'a> {
    market: Market,
    /// Position of the first bar in the whole list.
    start: usize,
    bars: &'a [Bar],
    previous_close: Option<f64>,
}

impl Day<'_> {
    /// How many bars belong to the first 15 minutes, and their high and low.
    /// Nothing if the data starts later that day.
    fn opening(&self) -> Option<(usize, f64, f64)> {
        let open = self.market.open_of(self.market.date_of(self.bars[0].time));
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

/// The same reason for every entry, worded for its side.
fn either(buy: &'static str, short: &'static str) -> Reason {
    Box::new(move |_, side| if side == Side::Buy { buy } else { short }.into())
}

/// Reasons that were written down with each entry.
fn noted(reasons: HashMap<usize, String>) -> Reason {
    Box::new(move |i, _| reasons.get(&i).cloned().unwrap_or_default())
}

fn days(market: Market, bars: &[Bar]) -> Vec<Day<'_>> {
    let mut start = 0;
    let mut previous_close = None;
    bars.chunk_by(|a, b| market.date_of(a.time) == market.date_of(b.time))
        .map(|chunk| {
            let day = Day { market, start, bars: chunk, previous_close };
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
    MethodLine { name, look, own_scale: false, pieces: vec![points.collect()] }
}

fn vwap(market: Market, bars: &[Bar]) -> (Line, MethodLine) {
    let mut values = Vec::with_capacity(bars.len());
    let mut pieces = Vec::new();
    for day in days(market, bars) {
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
    (values, MethodLine { name: "VWAP", look: Look::Vwap, own_scale: false, pieces })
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

fn opening_range(market: Market, bars: &[Bar]) -> Plan {
    let (mut highs, mut lows, mut entries) = (Vec::new(), Vec::new(), Vec::new());
    for day in days(market, bars) {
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
        MethodLine { name: "Range high", look: Look::Edge, own_scale: false, pieces: highs },
        MethodLine { name: "Range low", look: Look::Edge, own_scale: false, pieces: lows },
    ];
    Plan::new(lines, entries, either("close above the range", "close below the range"))
}

/// Whether bar `i` touches a level and closes back on the side where the three bars before it closed.
fn turns_at(bars: &[Bar], i: usize, side: Side, level: impl Fn(usize) -> Option<f64>) -> bool {
    let beyond = |i: usize, price: f64| level(i).is_some_and(|l| (price - l) * side.sign() > 0.0);
    let near = if side == Side::Buy { bars[i].low } else { bars[i].high };
    (i - 3..i).all(|p| beyond(p, bars[p].close)) && !beyond(i, near) && beyond(i, bars[i].close)
}

/// A stop half an average range behind a level, and behind the candle that touched it.
fn behind_level(bar: &Bar, side: Side, level: f64, range: f64) -> f64 {
    match side {
        Side::Buy => bar.low.min(level) - 0.5 * range,
        Side::Short => bar.high.max(level) + 0.5 * range,
    }
}

fn vwap_touch(market: Market, bars: &[Bar]) -> Plan {
    let (values, shown) = vwap(market, bars);
    let mut entries = Vec::new();
    for day in days(market, bars) {
        for i in day.start + 3..day.start + day.bars.len() {
            for side in [Side::Buy, Side::Short] {
                if turns_at(bars, i, side, |i| values[i]) {
                    entries.push(entry(bars, i, side, behind(bars, i, 1, side), 2.0));
                }
            }
        }
    }
    Plan::new(vec![shown], entries, either("back above VWAP", "back below VWAP"))
}

fn gap(market: Market, bars: &[Bar]) -> Plan {
    let (mut closes, mut highs, mut lows) = (Vec::new(), Vec::new(), Vec::new());
    let (mut entries, mut reasons) = (Vec::new(), HashMap::new());
    for day in days(market, bars) {
        let (Some(previous), Some((count, high, low))) = (day.previous_close, day.opening()) else {
            continue;
        };
        let first = day.bars[0].open;
        if (first / previous - 1.0).abs() < SMALLEST_GAP {
            continue;
        }
        closes.push(day.level(previous));
        highs.push(day.bars[..count].iter().map(|b| LinePoint { time: b.time, value: high }).collect());
        lows.push(day.bars[..count].iter().map(|b| LinePoint { time: b.time, value: low }).collect());
        let broke = |b: &Bar| b.close > high || b.close < low;
        let Some(i) = day.bars[count..].iter().position(broke).map(|i| day.start + count + i) else {
            continue;
        };
        let (side, stop) = if bars[i].close > high { (Side::Buy, low) } else { (Side::Short, high) };
        let with_gap = (first - previous) * side.sign() > 0.0;
        let planned = entry(bars, i, side, stop, 2.0);
        let gap = (first / previous - 1.0) * 100.0;
        let what = if with_gap { "goes on" } else { "starts to fill" };
        reasons.insert(i, format!("{gap:+.1}% gap {what}"));
        entries.push(if with_gap { planned } else { Entry { target: Some(previous), ..planned } });
    }
    let line = |name, look, pieces| MethodLine { name, look, own_scale: false, pieces };
    let lines = vec![
        line("Yesterday's close", Look::Edge, closes),
        line("Range high", Look::End, highs),
        line("Range low", Look::End, lows),
    ];
    Plan::new(lines, entries, noted(reasons))
}

fn scalping(market: Market, bars: &[Bar]) -> Plan {
    let (fast, slow) = (math::ema(bars, 9), math::ema(bars, 21));
    let (average, _) = vwap(market, bars);
    let entries = (0..bars.len())
        .filter_map(|i| {
            let side = crossing(&fast, &slow, i)?;
            ((bars[i].close - average[i]?) * side.sign() > 0.0)
                .then(|| entry(bars, i, side, behind(bars, i, 5, side), 1.0))
        })
        .collect();
    let lines =
        vec![line("9-bar average", Look::Fast, bars, &fast), line("21-bar average", Look::Slow, bars, &slow)];
    Plan::new(lines, entries, either("9-bar crossed above 21-bar", "9-bar crossed below 21-bar"))
}

fn momentum(bars: &[Bar]) -> Plan {
    let highest = math::highest_before(bars, 20);
    let volumes: Vec<f64> = bars.iter().map(|b| b.volume).collect();
    // How many times the average of the 20 bars before.
    let volume = move |i: usize| volumes[i] * 20.0 / volumes[i - 20..i].iter().sum::<f64>();
    let entries = (20..bars.len())
        .filter(|&i| highest[i].is_some_and(|h| bars[i].close > h) && volume(i) >= 2.0)
        .map(|i| entry(bars, i, Side::Buy, behind(bars, i, 3, Side::Buy), 2.0))
        .collect();
    let reason = Box::new(move |i, _| format!("{:.1} times the usual volume", volume(i)));
    Plan::new(vec![line("20-bar high", Look::Edge, bars, &highest)], entries, reason)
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
        line("Middle", Look::Average20, bars, &middle),
        line("Lower band", Look::Edge, bars, &lower),
    ];
    let reason = Box::new(move |i: usize, side| {
        let limit = if side == Side::Buy { "below 30" } else { "above 70" };
        format!("RSI was {:.0}, {limit}", rsi[i - 1].unwrap_or_default())
    });
    Plan::new(lines, entries, reason)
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
        line("20-day average", Look::Average20, bars, &fast),
        line("50-day average", Look::Average50, bars, &slow),
    ];
    Plan::new(lines, entries, either("dip to the 20-day average", ""))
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
    Plan {
        leave_at: Some(lowest.clone()),
        leave: Box::new(move |i, _| lowest[i].is_some_and(|l| closes[i] < l)),
        ..Plan::new(lines, entries, either("close above the 20-day high", ""))
    }
}

fn average_cross(bars: &[Bar]) -> Plan {
    let (fast, slow) = (math::sma(bars, 20), math::sma(bars, 50));
    let entries = buy_with_wide_stop(bars, 3.0, |i| Some(crossing(&fast, &slow, i)? == Side::Buy));
    let lines = vec![
        line("20-day average", Look::Average20, bars, &fast),
        line("50-day average", Look::Average50, bars, &slow),
    ];
    Plan {
        leave: Box::new(move |i, _| crossing(&fast, &slow, i) == Some(Side::Short)),
        ..Plan::new(lines, entries, either("20-day crossed above 50-day", ""))
    }
}

fn dip_buying(bars: &[Bar]) -> Plan {
    let (long, short, rsi) = (math::sma(bars, 200), math::sma(bars, 5), math::rsi(bars, 2));
    let entries = buy_with_wide_stop(bars, 3.0, |i| Some(bars[i].close > long[i]? && rsi[i]? < 10.0));
    let lines = vec![
        line("5-day average", Look::Fast, bars, &short),
        line("200-day average", Look::Slow, bars, &long),
    ];
    let closes = closes(bars);
    Plan {
        leave_at: Some(short.clone()),
        leave: Box::new(move |i, _| short[i].is_some_and(|s| closes[i] > s)),
        ..Plan::new(
            lines,
            entries,
            Box::new(move |i, _| format!("RSI {:.1}, below 10", rsi[i].unwrap_or_default())),
        )
    }
}

/// A pivot and the levels around it, from the high, low and close of the day before.
fn pivot_levels(day: &Day) -> Option<[f64; 5]> {
    // Without its opening, the day is not complete.
    day.opening()?;
    let (high, low) = extremes(day.bars)?;
    let pivot = (high + low + day.bars.last()?.close) / 3.0;
    let range = high - low;
    Some([pivot - range, 2.0 * pivot - high, pivot, 2.0 * pivot - low, pivot + range])
}

fn pivot_points(market: Market, bars: &[Bar]) -> Plan {
    let days = days(market, bars);
    let range = math::atr(bars, 14);
    const NAMES: [&str; 5] = ["S2", "S1", "Pivot", "R1", "R2"];
    let mut shown = NAMES.map(|_| Vec::new());
    let (mut entries, mut reasons) = (Vec::new(), HashMap::new());
    for pair in days.windows(2) {
        let (Some(levels), day) = (pivot_levels(&pair[0]), &pair[1]) else { continue };
        for (pieces, level) in shown.iter_mut().zip(levels) {
            pieces.push(day.level(level));
        }
        for i in day.start + 3..day.start + day.bars.len() {
            let Some(range) = range[i] else { continue };
            for (n, &level) in levels.iter().enumerate() {
                for side in [Side::Buy, Side::Short] {
                    let next = if side == Side::Buy { n.checked_add(1) } else { n.checked_sub(1) };
                    let Some(&target) = next.and_then(|n| levels.get(n)) else { continue };
                    let stop = behind_level(&bars[i], side, level, range);
                    let close = bars[i].close;
                    let worthwhile = (target - close) * side.sign() >= (close - stop) * side.sign();
                    if worthwhile && turns_at(bars, i, side, |_| Some(level)) {
                        let turned = if side == Side::Buy { "back above" } else { "back below" };
                        let name = if n == 2 { "the pivot" } else { NAMES[n] };
                        reasons.insert(i, format!("{turned} {name}"));
                        entries.push(Entry { bar: i, side, stop, target: Some(target) });
                    }
                }
            }
        }
    }
    let lines = NAMES.into_iter().zip(shown).map(|(name, pieces)| {
        let look = if name == "Pivot" { Look::Fast } else { Look::Edge };
        MethodLine { name, look, own_scale: false, pieces }
    });
    // From top to bottom, as on the chart.
    Plan::new(lines.rev().collect(), entries, noted(reasons))
}

fn macd(bars: &[Bar]) -> Plan {
    let long = math::sma(bars, 200);
    let (macd, signal) = math::macd(bars);
    let entries = buy_with_wide_stop(bars, 3.0, |i| {
        Some(crossing(&macd, &signal, i)? == Side::Buy && macd[i]? < 0.0 && bars[i].close > long[i]?)
    });
    let below = |name, look, values| MethodLine { own_scale: true, ..line(name, look, bars, values) };
    let lines = vec![
        below("MACD", Look::Fast, &macd),
        below("Signal line", Look::Slow, &signal),
        line("200-day average", Look::Edge, bars, &long),
    ];
    Plan {
        leave: Box::new(move |i, _| crossing(&macd, &signal, i) == Some(Side::Short)),
        ..Plan::new(lines, entries, either("MACD crossed above its signal line", ""))
    }
}

fn ichimoku(bars: &[Bar]) -> Plan {
    let (conversion, base) = (math::midpoint(bars, 9), math::midpoint(bars, 26));
    // The cloud is drawn 26 bars ahead of the prices it comes from.
    let ahead = |i: usize| i.checked_sub(26);
    let first: Line =
        (0..bars.len()).map(|i| ahead(i).and_then(|i| Some((conversion[i]? + base[i]?) / 2.0))).collect();
    let wide = math::midpoint(bars, 52);
    let second: Line = (0..bars.len()).map(|i| ahead(i).and_then(|i| wide[i])).collect();
    let entries = (10..bars.len())
        .filter(|&i| {
            let rules = || {
                let above_cloud = bars[i].close > first[i]?.max(second[i]?);
                let dipped = (i - 10..i).any(|p| base[p].is_some_and(|b| bars[p].close < b));
                let back = bars[i - 1].close <= conversion[i - 1]? && bars[i].close > conversion[i]?;
                Some(above_cloud && dipped && back)
            };
            rules().unwrap_or(false)
        })
        .map(|i| entry(bars, i, Side::Buy, behind(bars, i, 5, Side::Buy), 2.0))
        .collect();
    let lines = vec![
        line("Conversion line", Look::Fast, bars, &conversion),
        line("Base line", Look::Slow, bars, &base),
        MethodLine {
            pieces: [&first, &second].map(|edge| line("", Look::Cloud, bars, edge).pieces.concat()).into(),
            ..line("Cloud", Look::Cloud, bars, &first)
        },
    ];
    Plan::new(lines, entries, either("back above the conversion line", ""))
}

/// A large move from one turning point to the next.
struct Move {
    from: Turn,
    to: Turn,
    /// The bars on which this was the newest move known. It is only known some bars after its end.
    bars: std::ops::Range<usize>,
}

impl Move {
    /// The price after giving back a part of the move.
    fn after_losing(&self, part: f64) -> f64 {
        self.to.price - (self.to.price - self.from.price) * part
    }

    /// A straight line from the start to the end.
    fn path(&self, bars: &[Bar]) -> Vec<LinePoint> {
        [self.from, self.to].map(|t| LinePoint { time: bars[t.bar].time, value: t.price }).into()
    }
}

/// Finds the moves that are at least `SMALLEST_MOVE` average ranges long. Smaller ones in between
/// count as part of them.
fn moves(bars: &[Bar]) -> Vec<Move> {
    let range = math::atr(bars, 14);
    let mut moves: Vec<Move> = Vec::new();
    let mut last: Option<Turn> = None;
    for turn in turning_points(bars) {
        let Some(previous) = last else {
            last = Some(turn);
            continue;
        };
        let from = if turn.kind == previous.kind {
            let further = match turn.kind {
                LevelKind::Resistance => turn.price > previous.price,
                LevelKind::Support => turn.price < previous.price,
            };
            if !further {
                continue;
            }
            last = Some(turn);
            // The move went on, unless there was none yet.
            let Some(current) = moves.last() else { continue };
            current.from
        } else {
            let long =
                range[turn.bar].is_some_and(|r| (turn.price - previous.price).abs() >= SMALLEST_MOVE * r);
            let right_way = (turn.price > previous.price) == (turn.kind == LevelKind::Resistance);
            if !(long && right_way) {
                continue;
            }
            last = Some(turn);
            previous
        };
        let known = turn.bar + REACH;
        if let Some(before) = moves.last_mut() {
            before.bars.end = known;
        }
        moves.push(Move { from, to: turn, bars: known..bars.len() });
    }
    moves
}

fn fibonacci(bars: &[Bar]) -> Plan {
    const LEVELS: [(&str, f64); 6] =
        [("0%", 0.0), ("38.2%", 0.382), ("50%", 0.5), ("61.8%", 0.618), ("78.6%", 0.786), ("100%", 1.0)];
    let mut shown = LEVELS.map(|_| Vec::new());
    let (mut parts, mut paths) = (Vec::new(), Vec::new());
    let mut entries = Vec::new();
    for found in moves(bars) {
        parts.push(bars[found.bars.start].time);
        paths.push(found.path(bars));
        let side = if found.to.kind == LevelKind::Resistance { Side::Buy } else { Side::Short };
        let sign = side.sign();
        for (pieces, (_, part)) in shown.iter_mut().zip(LEVELS) {
            let value = found.after_losing(part);
            // Drawn from the end of the move, although it is only known a little later.
            pieces.push(level_line(bars, found.to.bar, found.bars.end - 1, value));
        }
        let (near, half, stop) =
            (found.after_losing(0.382), found.after_losing(0.5), found.after_losing(0.786));
        for (i, bar) in bars.iter().enumerate().take(found.bars.end).skip(found.to.bar + 1) {
            let &Bar { high, low, close, .. } = bar;
            let deepest = if side == Side::Buy { low } else { high };
            if (deepest - stop) * sign <= 0.0 {
                break;
            }
            let turned = (deepest - half) * sign <= 0.0 && (close - half) * sign > 0.0;
            if i >= found.bars.start && turned && (near - close) * sign > 0.0 {
                entries.push(Entry { bar: i, side, stop, target: Some(found.to.price) });
                break;
            }
        }
    }
    let lines = LEVELS.into_iter().zip(shown).map(|((name, _), pieces)| {
        let look = match name {
            "0%" => Look::End,
            "38.2%" => Look::Edge,
            "50%" => Look::Fast,
            "61.8%" => Look::Slow,
            // Where the stop goes.
            "78.6%" => Look::Stop,
            _ => Look::Guide,
        };
        MethodLine { name, look, own_scale: false, pieces }
    });
    let path = MethodLine { name: "Move", look: Look::Guide, own_scale: false, pieces: paths };
    let reason = either("back above the 50% level", "back below the 50% level");
    Plan { parts, ..Plan::new(std::iter::once(path).chain(lines).collect(), entries, reason) }
}

/// A horizontal line from one bar to another.
fn level_line(bars: &[Bar], from: usize, to: usize, value: f64) -> Vec<LinePoint> {
    [from, to].map(|i| LinePoint { time: bars[i].time, value }).into()
}

/// A price where the stock turned repeatedly, and the bar of the first of these turns.
type Repeated = (f64, usize);

fn support_resistance(bars: &[Bar], decimals: u8) -> Plan {
    let range = math::atr(bars, 14);
    let turns = turning_points(bars);
    let mut found: Vec<(Entry, Repeated)> = Vec::new();
    let mut levels: Vec<Repeated> = Vec::new();
    let mut known = 0;
    let nearest = |levels: &[Repeated], price: f64| {
        let by_price = |a: &Repeated, b: &Repeated| a.0.total_cmp(&b.0);
        let below = levels.iter().copied().filter(|l| l.0 < price).max_by(by_price);
        (below, levels.iter().copied().filter(|l| l.0 > price).min_by(by_price))
    };
    for i in 3..bars.len() {
        let Some(range) = range[i] else { continue };
        let now_known = known + turns[known..].iter().take_while(|t| t.bar + REACH <= i).count();
        if now_known > known {
            known = now_known;
            let recent = turns[..known].iter().filter(|t| t.bar + LOOKBACK > i).copied().collect();
            levels = cluster(recent, range)
                .iter()
                .filter(|c| c.touches > 1)
                .map(|c| (c.price(), c.first))
                .collect();
        }
        let (support, resistance) = nearest(&levels, bars[i - 1].close);
        for (side, near) in [(Side::Buy, support), (Side::Short, resistance)] {
            let Some((level, first)) = near.filter(|l| turns_at(bars, i, side, |_| Some(l.0))) else {
                continue;
            };
            let stop = behind_level(&bars[i], side, level, range);
            found.push((entry(bars, i, side, stop, 2.0), (level, first)));
        }
    }

    // Only two levels matter now. Each entry is shown with the one it came from.
    let last = bars.len().saturating_sub(1);
    let (support, resistance) = bars.last().map_or((None, None), |b| nearest(&levels, b.close));
    let current =
        |level: Option<Repeated>| level.map_or(Vec::new(), |(p, first)| level_line(bars, first, last, p));
    let is = |now: Option<Repeated>, price: f64| now.is_some_and(|l| (l.0 - price).abs() < 0.005);
    let same = |price| is(support, price) || is(resistance, price);
    let parts: Vec<i64> = found.iter().map(|(e, _)| bars[e.bar].time).collect();
    let traded =
        found.iter().map(
            |(e, (price, first))| {
                if same(*price) { Vec::new() } else { level_line(bars, *first, e.bar, *price) }
            },
        );
    let line = |name, look, pieces| MethodLine { name, look, own_scale: false, pieces };
    let shown = parts.len().max(1);
    let lines = vec![
        line("Resistance", Look::Slow, vec![current(resistance); shown]),
        line("Support", Look::Fast, vec![current(support); shown]),
        line("Level of the trade", Look::Guide, traded.collect()),
    ];
    let digits = usize::from(decimals);
    let reasons = found
        .iter()
        .map(|(e, (level, _))| {
            let kind = if e.side == Side::Buy { "support" } else { "resistance" };
            // The price has crossed the level since, so the chart names it the other way round.
            let now = match e.side {
                Side::Buy if is(resistance, *level) => ", now resistance",
                Side::Short if is(support, *level) => ", now support",
                _ => "",
            };
            (e.bar, format!("{kind} at {level:.digits$} held{now}"))
        })
        .collect();
    let entries = found.into_iter().map(|(e, _)| e).collect();
    Plan { parts, ..Plan::new(lines, entries, noted(reasons)) }
}

fn closes(bars: &[Bar]) -> Vec<f64> {
    bars.iter().map(|b| b.close).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Market::NewYork;
    use chrono::NaiveDate;

    fn open(day: u32) -> i64 {
        NewYork.open_of(NaiveDate::from_ymd_opt(2026, 12, day).unwrap())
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
        plan(method, NewYork, bars).entries.iter().map(|e| (e.bar, e.side)).collect()
    }

    #[test]
    fn opening_range_takes_the_first_break_of_each_day() {
        let mut bars = session(21, 100.0, &[101.0, 99.0, 100.0, 100.5, 102.0, 98.0]);
        bars.extend(session(22, 100.0, &[101.0, 99.0, 100.0, 98.0, 103.0]));
        assert_eq!(found(Method::OpeningRange, &bars), [(4, Side::Buy), (9, Side::Short)]);
        let first = plan(Method::OpeningRange, NewYork, &bars).entries[0];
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
        assert_eq!(plan(Method::Vwap, NewYork, &bars).entries[0].stop, 101.0);
    }

    #[test]
    fn gaps_either_continue_or_fill() {
        let yesterday = session(21, 100.0, &[100.0, 100.0]);
        let day = |closes: &[f64]| [yesterday.clone(), session(22, 103.0, closes)].concat();
        let up = plan(Method::Gap, NewYork, &day(&[103.5, 103.0, 103.2, 104.0])).entries;
        assert_eq!((up[0].bar, up[0].side), (5, Side::Buy));
        let fill = plan(Method::Gap, NewYork, &day(&[103.5, 103.0, 103.2, 102.0])).entries;
        assert_eq!((fill[0].side, fill[0].target), (Side::Short, Some(100.0)));
        let small = [yesterday.clone(), session(22, 100.2, &[100.3, 100.2, 100.3, 102.0])].concat();
        assert!(plan(Method::Gap, NewYork, &small).entries.is_empty());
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
        let plan = plan(Method::MeanReversion, NewYork, &session(21, 100.0, &closes));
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
        let plan = plan(Method::Breakout, NewYork, &bars);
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
        let plan = plan(Method::DipBuying, NewYork, &bars);
        assert_eq!(plan.entries.first().map(|e| e.bar), Some(210));
        assert!((plan.leave)(212, Side::Buy));
        assert!(found(Method::DipBuying, &daily((0..210).map(|i| 400.0 - f64::from(i)))).is_empty());
    }

    #[test]
    fn pivots_come_from_the_day_before() {
        // High 110.1, low 99.9, close 105: pivot 105, R1 110.1, S1 99.9.
        let yesterday = session(21, 100.0, &[[110.0, 104.0].as_slice(), &[105.0; 10]].concat());
        let mut today = session(22, 107.0, &[107.0, 107.0, 106.0, 105.5]);
        today[3].low = 104.9;
        let plan = plan(Method::PivotPoints, NewYork, &[yesterday.clone(), today].concat());
        assert_eq!(plan.entries.len(), 1);
        let Entry { bar, side, stop, target } = plan.entries[0];
        assert_eq!((bar, side), (15, Side::Buy));
        assert!(stop < 104.9);
        assert!((target.unwrap() - 110.1).abs() < 1e-9);
        assert_eq!(plan.lines.iter().map(|l| l.name).collect::<Vec<_>>(), ["R2", "R1", "Pivot", "S1", "S2"]);
        // Without its first bar, yesterday's high and low are not certain.
        let mut late = yesterday[1..].to_vec();
        late.extend(session(22, 107.0, &[107.0; 4]));
        assert!(super::plan(Method::PivotPoints, NewYork, &late).lines[0].pieces.is_empty());
    }

    #[test]
    fn macd_buys_the_turn_after_a_dip_in_an_uptrend() {
        let rise = (0..230).map(|i| 100.0 + f64::from(i));
        let dip = (1..=20).map(|i| 329.0 - 3.0 * f64::from(i));
        let recovery = (1..=20).map(|i| 269.0 + 3.0 * f64::from(i));
        let bars = daily(rise.chain(dip).chain(recovery));
        let plan = plan(Method::Macd, NewYork, &bars);
        assert_eq!(plan.entries.len(), 1);
        assert!(plan.entries[0].bar > 249);
        assert_eq!(plan.lines.iter().filter(|l| l.own_scale).count(), 2);
        let falling = (0..230).map(|i| 500.0 - f64::from(i)).chain((1..20).map(|i| 271.0 + f64::from(i)));
        assert!(found(Method::Macd, &daily(falling)).is_empty());
    }

    #[test]
    fn ichimoku_buys_back_above_the_conversion_line() {
        let rise = (0..100).map(|i| 100.0 + f64::from(i));
        let bars = daily(rise.chain([194.0, 189.0, 184.0, 183.0, 184.0, 198.0]));
        assert_eq!(found(Method::Ichimoku, &bars), [(105, Side::Buy)]);
        let falling = (0..100).map(|i| 300.0 - f64::from(i)).chain([215.0]);
        assert!(found(Method::Ichimoku, &daily(falling)).is_empty());
    }

    /// Flat, up from 100 to 140, and then as given.
    fn after_a_rise(then: &[f64]) -> Vec<Bar> {
        let flat = (0..20).map(|i| if i == 15 { 100.0 } else { 104.0 });
        let rise = (1..=10).map(|i| 100.0 + 4.0 * f64::from(i));
        daily(flat.chain(rise).chain(then.iter().copied()))
    }

    #[test]
    fn fibonacci_buys_the_bounce_from_half_the_move() {
        // The move runs from 99 to 141, so half of it is lost at 120 and 78.6% at 108.
        let bars = after_a_rise(&[136.0, 131.0, 127.0, 123.0, 118.0, 115.0, 121.0, 122.0]);
        let plan = plan(Method::Fibonacci, NewYork, &bars);
        assert_eq!(plan.entries.len(), 1);
        let Entry { bar, side, stop, target } = plan.entries[0];
        assert_eq!((bar, side, target), (36, Side::Buy, Some(141.0)));
        assert!((stop - (141.0 - 0.786 * 42.0)).abs() < 1e-9);
        // Every line has one piece for each move.
        assert!(plan.lines.iter().all(|l| l.pieces.len() == plan.parts.len()));
        // Too deep a fall ends it.
        let deep = after_a_rise(&[136.0, 131.0, 127.0, 123.0, 106.0, 121.0]);
        assert!(found(Method::Fibonacci, &deep).is_empty());
    }

    #[test]
    fn support_needs_two_earlier_turns() {
        let wave = |i: i32| 100.0 + 10.0 * (f64::from(i) * std::f64::consts::PI / 10.0).sin();
        let bars = daily((0..90).map(wave));
        let entries = found(Method::SupportResistance, &bars);
        assert!(entries.iter().any(|(_, side)| *side == Side::Buy));
        assert!(entries.iter().any(|(_, side)| *side == Side::Short));
        // Lows are at 15, 35 and so on. The second one is known at 39.
        assert!(entries.iter().filter(|(_, side)| *side == Side::Buy).all(|(bar, _)| *bar > 39));
    }

    #[test]
    fn fibonacci_shows_the_levels_that_an_entry_came_from() {
        let wave = |i: i32| 100.0 + 10.0 * (f64::from(i) / 6.0).sin() + 4.0 * (f64::from(i) / 2.5).sin();
        let bars = daily((0..300).map(wave));
        let Plan { lines, parts, entries, .. } = plan(Method::Fibonacci, NewYork, &bars);
        assert!(entries.len() > 3);
        for e in entries {
            let part = parts.iter().rposition(|t| *t <= bars[e.bar].time).unwrap();
            let price = |name| lines.iter().find(|l| l.name == name).unwrap().pieces[part][0].value;
            assert_eq!((e.stop, e.target), (price("78.6%"), Some(price("0%"))));
        }
    }

    #[test]
    fn nothing_depends_on_later_bars() {
        let price = |i: i32| {
            let i = f64::from(i);
            200.0 + 0.1 * i + 14.0 * (i / 9.0).sin() + 5.0 * (i / 2.3).sin() + 3.0 * (i / 31.0).cos()
        };
        let days: Vec<Bar> = daily((0..500).map(price));
        let closes: Vec<f64> = (0..78).map(price).collect();
        let hours: Vec<Bar> =
            [21, 22, 23].into_iter().flat_map(|day| session(day, closes[0], &closes)).collect();
        for method in Method::ALL {
            for bars in [&days, &hours] {
                let Plan { entries: all, reason, .. } = plan(method, NewYork, bars);
                assert!(all.iter().all(|e| !reason(e.bar, e.side).is_empty()), "{method:?}");
                for end in (1..bars.len()).step_by(7) {
                    let known: Vec<_> = all.iter().filter(|e| e.bar < end).copied().collect();
                    assert_eq!(plan(method, NewYork, &bars[..end]).entries, known, "{method:?} up to {end}");
                }
            }
        }
    }
}
