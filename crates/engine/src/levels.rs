use serde::Serialize;

use crate::Bar;

/// How many of the newest bars are searched.
const LOOKBACK: usize = 250;
/// A turning point is higher or lower than this many bars on each side.
const REACH: usize = 4;
/// How many levels are returned on each side of the current price.
const PER_SIDE: usize = 2;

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
pub fn find_levels(bars: &[Bar]) -> Vec<Level> {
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
            price: cents(c.price()),
            touches: c.touches,
        }));
        if levels.len() == before {
            let extreme = match kind {
                LevelKind::Support => bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min),
                LevelKind::Resistance => bars.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max),
            };
            if on_this_side(extreme) {
                levels.push(Level { kind, price: cents(extreme), touches: 1 });
            }
        }
    }
    levels
}

struct Turn {
    price: f64,
    /// From 1 for the oldest bar to 2 for the newest.
    weight: f64,
}

fn turning_points(bars: &[Bar]) -> Vec<Turn> {
    let mut turns = Vec::new();
    for i in REACH..bars.len().saturating_sub(REACH) {
        let weight = 1.0 + i as f64 / bars.len() as f64;
        let (before, after) = (&bars[i - REACH..i], &bars[i + 1..=i + REACH]);
        // Strict on one side only, so that two equal neighbours count once.
        let Bar { high, low, .. } = bars[i];
        if before.iter().all(|b| b.high < high) && after.iter().all(|b| b.high <= high) {
            turns.push(Turn { price: high, weight });
        }
        if before.iter().all(|b| b.low > low) && after.iter().all(|b| b.low >= low) {
            turns.push(Turn { price: low, weight });
        }
    }
    turns
}

#[derive(Debug, Default)]
struct Cluster {
    lowest: f64,
    sum: f64,
    touches: usize,
    strength: f64,
}

impl Cluster {
    fn price(&self) -> f64 {
        self.sum / self.touches as f64
    }
}

/// Groups turns whose prices span no more than `width`.
fn cluster(mut turns: Vec<Turn>, width: f64) -> Vec<Cluster> {
    turns.sort_by(|a, b| a.price.total_cmp(&b.price));
    let mut clusters: Vec<Cluster> = Vec::new();
    for turn in turns {
        if clusters.last().is_none_or(|c| turn.price - c.lowest > width) {
            clusters.push(Cluster { lowest: turn.price, ..Cluster::default() });
        }
        let current = clusters.last_mut().expect("one was just added if there was none");
        current.sum += turn.price;
        current.touches += 1;
        current.strength += turn.weight;
    }
    clusters
}

fn cents(price: f64) -> f64 {
    (price * 100.0).round() / 100.0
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
        let levels = find_levels(&bars(wave));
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
        let levels = find_levels(&bars((0..40).map(f64::from)));
        // The price ends at its highest close, so only the last bar's own high is above it.
        assert_eq!(levels[0], Level { kind: LevelKind::Support, price: -0.5, touches: 1 });
        assert_eq!(levels[1], Level { kind: LevelKind::Resistance, price: 39.5, touches: 1 });
    }

    #[test]
    fn copes_with_very_short_history() {
        assert!(find_levels(&[]).is_empty());
        assert_eq!(find_levels(&bars([10.0])).len(), 2);
    }

    #[test]
    fn returns_at_most_two_levels_on_each_side() {
        // Four ranges on top of each other, visited one after the other, then back to the middle.
        let steps = [70.0, 80.0, 110.0, 120.0, 95.0];
        let prices = steps
            .iter()
            .flat_map(|s| (0..40).map(move |i| s + 3.0 * (f64::from(i) * std::f64::consts::PI / 5.0).sin()));
        let levels = find_levels(&bars(prices));
        for kind in [LevelKind::Support, LevelKind::Resistance] {
            let side: Vec<_> = levels.iter().filter(|l| l.kind == kind).collect();
            assert_eq!(side.len(), 2, "{levels:?}");
        }
    }
}
