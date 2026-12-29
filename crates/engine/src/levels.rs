use serde::Serialize;

use crate::{Bar, decimals::round_to};

/// How many of the newest bars are searched.
pub(crate) const LOOKBACK: usize = 250;
/// A turning point is higher or lower than this many bars on each side.
pub(crate) const REACH: usize = 4;
/// How many levels are returned on each side of the current price.
const PER_SIDE: usize = 2;
/// A trend line spans at least this many bars.
const SHORTEST_LINE: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LevelKind {
    /// Below the current price, where earlier falls have stopped.
    Support,
    /// Above the current price, where earlier rises have stopped.
    Resistance,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    pub kind: LevelKind,
    pub price: f64,
    /// How often the price turned around here.
    pub touches: usize,
}

/// Finds prices where the stock has turned around before, strongest first on each side.
///
/// Turning points that lie close together count as one level. More and more recent turns make a
/// level stronger. A side without a repeated turn gets the period's lowest low or highest high.
/// Prices are rounded to `decimals`.
pub fn find_levels(bars: &[Bar], decimals: u8) -> Vec<Level> {
    let bars = &bars[bars.len().saturating_sub(LOOKBACK)..];
    let Some(last) = bars.last() else { return Vec::new() };
    let average_range = bars.iter().map(|b| b.high - b.low).sum::<f64>() / bars.len() as f64;
    let clusters = cluster(turning_points(bars), average_range);

    let mut levels = Vec::new();
    for kind in [LevelKind::Support, LevelKind::Resistance] {
        let on_this_side = |price: f64| match kind {
            LevelKind::Support => price < last.close,
            LevelKind::Resistance => price > last.close,
        };
        let mut found: Vec<_> =
            clusters.iter().filter(|c| c.touches > 1 && on_this_side(c.price())).collect();
        found.sort_by(|a, b| b.strength.total_cmp(&a.strength));
        let before = levels.len();
        levels.extend(found.iter().take(PER_SIDE).map(|c| Level {
            kind,
            price: round_to(c.price(), decimals),
            touches: c.touches,
        }));
        if levels.len() == before {
            let extreme = match kind {
                LevelKind::Support => bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min),
                LevelKind::Resistance => bars.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max),
            };
            if on_this_side(extreme) {
                levels.push(Level { kind, price: round_to(extreme, decimals), touches: 1 });
            }
        }
    }
    levels
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Turn {
    pub bar: usize,
    pub kind: LevelKind,
    pub price: f64,
    /// From 1 for the oldest bar to 2 for the newest.
    weight: f64,
}

/// Prices that no bar nearby went past. One is only known `REACH` bars later.
pub(crate) fn turning_points(bars: &[Bar]) -> Vec<Turn> {
    let mut turns = Vec::new();
    for i in REACH..bars.len().saturating_sub(REACH) {
        let weight = 1.0 + i as f64 / bars.len() as f64;
        let (before, after) = (&bars[i - REACH..i], &bars[i + 1..=i + REACH]);
        // Strict on one side only, so that two equal neighbours count once.
        let Bar { high, low, .. } = bars[i];
        if before.iter().all(|b| b.high < high) && after.iter().all(|b| b.high <= high) {
            turns.push(Turn { bar: i, kind: LevelKind::Resistance, price: high, weight });
        }
        if before.iter().all(|b| b.low > low) && after.iter().all(|b| b.low >= low) {
            turns.push(Turn { bar: i, kind: LevelKind::Support, price: low, weight });
        }
    }
    turns
}

/// A sloped line along the lows (support) or highs (resistance), ending at the newest bar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendLine {
    pub kind: LevelKind,
    pub start_time: i64,
    pub start_price: f64,
    pub end_time: i64,
    pub end_price: f64,
    /// How many turning points the line touches.
    pub touches: usize,
}

/// Finds the best line below the price and the best line above it.
///
/// A line joins two turning points and is only used if the price has not broken it since the
/// first one. More touches are better, then a longer line.
pub fn find_trend_lines(bars: &[Bar], decimals: u8) -> Vec<TrendLine> {
    let bars = &bars[bars.len().saturating_sub(LOOKBACK)..];
    let Some(last) = bars.last() else { return Vec::new() };
    let average_range = bars.iter().map(|b| b.high - b.low).sum::<f64>() / bars.len() as f64;
    let slack = average_range * 0.3;
    let turns = turning_points(bars);

    let mut lines = Vec::new();
    for kind in [LevelKind::Support, LevelKind::Resistance] {
        let turns: Vec<_> = turns.iter().filter(|t| t.kind == kind).collect();
        // How far a price lies on the wrong side of the line.
        let past = |line: f64, bar: &Bar| match kind {
            LevelKind::Support => line - bar.low,
            LevelKind::Resistance => bar.high - line,
        };
        let mut best: Option<(usize, usize, TrendLine)> = None;
        for (n, a) in turns.iter().enumerate() {
            for b in turns[n + 1..].iter().filter(|b| b.bar - a.bar >= SHORTEST_LINE) {
                let slope = (b.price - a.price) / (b.bar - a.bar) as f64;
                let at = |i: usize| a.price + slope * (i - a.bar) as f64;
                if bars.iter().enumerate().skip(a.bar).any(|(i, bar)| past(at(i), bar) > slack) {
                    continue;
                }
                let touches = turns[n..].iter().filter(|t| (t.price - at(t.bar)).abs() <= slack).count();
                let length = b.bar - a.bar;
                if best.as_ref().is_none_or(|(t, l, _)| (touches, length) > (*t, *l)) {
                    let line = TrendLine {
                        kind,
                        start_time: bars[a.bar].time,
                        start_price: round_to(a.price, decimals),
                        end_time: last.time,
                        end_price: round_to(at(bars.len() - 1), decimals),
                        touches,
                    };
                    best = Some((touches, length, line));
                }
            }
        }
        lines.extend(best.map(|(.., line)| line));
    }
    lines
}

#[derive(Debug, Default)]
pub(crate) struct Cluster {
    lowest: f64,
    sum: f64,
    pub touches: usize,
    /// The bar of the earliest turn.
    pub first: usize,
    strength: f64,
}

impl Cluster {
    pub fn price(&self) -> f64 {
        self.sum / self.touches as f64
    }
}

/// Groups turns whose prices span no more than `width`.
pub(crate) fn cluster(mut turns: Vec<Turn>, width: f64) -> Vec<Cluster> {
    turns.sort_by(|a, b| a.price.total_cmp(&b.price));
    let mut clusters: Vec<Cluster> = Vec::new();
    for turn in turns {
        if clusters.last().is_none_or(|c| turn.price - c.lowest > width) {
            clusters.push(Cluster { lowest: turn.price, first: turn.bar, ..Cluster::default() });
        }
        let current = clusters.last_mut().expect("one was just added if there was none");
        current.sum += turn.price;
        current.touches += 1;
        current.first = current.first.min(turn.bar);
        current.strength += turn.weight;
    }
    clusters
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars that follow `prices`, each half a point high and low.
    fn bars(prices: impl IntoIterator<Item = f64>) -> Vec<Bar> {
        prices
            .into_iter()
            .enumerate()
            .map(|(i, p)| Bar {
                time: i as i64 * 300,
                open: p,
                high: p + 0.5,
                low: p - 0.5,
                close: p,
                volume: 1.0,
            })
            .collect()
    }

    #[test]
    fn finds_both_edges_of_a_range() {
        // Swings between 90 and 110 and ends in the middle.
        let wave = (0..=100).map(|i| 100.0 + 10.0 * (f64::from(i) * std::f64::consts::PI / 10.0).sin());
        let levels = find_levels(&bars(wave), 2);
        assert_eq!(
            levels,
            [
                Level { kind: LevelKind::Support, price: 89.5, touches: 5 },
                Level { kind: LevelKind::Resistance, price: 110.5, touches: 5 },
            ]
        );
    }

    #[test]
    fn uses_the_lowest_low_when_nothing_repeats() {
        let levels = find_levels(&bars((0..40).map(f64::from)), 2);
        // The price ends at its highest close, so only the last bar's own high is above it.
        assert_eq!(levels[0], Level { kind: LevelKind::Support, price: -0.5, touches: 1 });
        assert_eq!(levels[1], Level { kind: LevelKind::Resistance, price: 39.5, touches: 1 });
    }

    #[test]
    fn draws_a_channel_around_a_rising_wave() {
        let wave = (0..=100)
            .map(|i| 100.0 + 0.2 * f64::from(i) + 10.0 * (f64::from(i) * std::f64::consts::PI / 10.0).sin());
        let lines = find_trend_lines(&bars(wave), 2);
        assert_eq!(
            lines.iter().map(|l| l.kind).collect::<Vec<_>>(),
            [LevelKind::Support, LevelKind::Resistance]
        );
        for line in lines {
            assert_eq!(line.touches, 5);
            let slope =
                (line.end_price - line.start_price) / ((line.end_time - line.start_time) / 300) as f64;
            assert!((slope - 0.2).abs() < 0.01, "{slope}");
        }
    }

    #[test]
    fn leaves_out_a_broken_trend_line() {
        let wave = (0..=100).map(|i| 100.0 + 10.0 * (f64::from(i) * std::f64::consts::PI / 10.0).sin());
        let lines = find_trend_lines(&bars(wave.chain([95.0, 85.0, 70.0])), 2);
        assert!(lines.iter().all(|l| l.kind == LevelKind::Resistance), "{lines:?}");
        assert!(find_trend_lines(&[], 2).is_empty());
    }

    #[test]
    fn copes_with_very_short_history() {
        assert!(find_levels(&[], 2).is_empty());
        assert_eq!(find_levels(&bars([10.0]), 2).len(), 2);
    }

    #[test]
    fn returns_at_most_two_levels_on_each_side() {
        // Four ranges on top of each other, visited one after the other, then back to the middle.
        let steps = [70.0, 80.0, 110.0, 120.0, 95.0];
        let prices = steps
            .iter()
            .flat_map(|s| (0..40).map(move |i| s + 3.0 * (f64::from(i) * std::f64::consts::PI / 5.0).sin()));
        let levels = find_levels(&bars(prices), 2);
        for kind in [LevelKind::Support, LevelKind::Resistance] {
            let side: Vec<_> = levels.iter().filter(|l| l.kind == kind).collect();
            assert_eq!(side.len(), 2, "{levels:?}");
        }
    }
}
