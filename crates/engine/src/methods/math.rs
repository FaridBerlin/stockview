//! Indicators the methods need, one value per bar. `None` until there are enough bars.

use crate::Bar;

pub type Line = Vec<Option<f64>>;

pub fn sma(bars: &[Bar], length: usize) -> Line {
    let mut sum = 0.0;
    (0..bars.len())
        .map(|i| {
            sum += bars[i].close;
            if i >= length {
                sum -= bars[i - length].close;
            }
            (i + 1 >= length).then(|| sum / length as f64)
        })
        .collect()
}

pub fn ema(bars: &[Bar], length: usize) -> Line {
    let start = sma(&bars[..bars.len().min(length)], length);
    let weight = 2.0 / (length as f64 + 1.0);
    let mut value = None;
    bars.iter()
        .enumerate()
        .map(|(i, bar)| {
            value = match value {
                Some(v) => Some(v + weight * (bar.close - v)),
                None => start.get(i).copied().flatten(),
            };
            value
        })
        .collect()
}

/// Middle, lower and upper Bollinger band: the average, and two standard deviations either side.
pub fn bollinger(bars: &[Bar], length: usize) -> (Line, Line, Line) {
    let middle = sma(bars, length);
    let band = |sign: f64| {
        middle
            .iter()
            .enumerate()
            .map(|(i, m)| {
                m.map(|m| {
                    let window = &bars[i + 1 - length..=i];
                    let variance = window.iter().map(|b| (b.close - m).powi(2)).sum::<f64>() / length as f64;
                    m + sign * 2.0 * variance.sqrt()
                })
            })
            .collect()
    };
    (middle.clone(), band(-1.0), band(1.0))
}

/// Wilder's smoothing: a plain average first, then each new value counts for one part in `length`.
fn wilder(values: impl Iterator<Item = f64>, length: usize) -> Line {
    let mut sum = 0.0;
    let mut value = None;
    values
        .enumerate()
        .map(|(i, v)| {
            value = match value {
                Some(a) => Some(a + (v - a) / length as f64),
                None => {
                    sum += v;
                    (i + 1 == length).then(|| sum / length as f64)
                }
            };
            value
        })
        .collect()
}

pub fn rsi(bars: &[Bar], length: usize) -> Line {
    let changes = || bars.windows(2).map(|w| w[1].close - w[0].close);
    let gains = wilder(changes().map(|c| c.max(0.0)), length);
    let losses = wilder(changes().map(|c| (-c).max(0.0)), length);
    let values = gains.into_iter().zip(losses).map(|(gain, loss)| {
        let (gain, loss) = gain.zip(loss)?;
        Some(if gain + loss == 0.0 { 50.0 } else { 100.0 * gain / (gain + loss) })
    });
    // The first bar has no change.
    std::iter::once(None).take(bars.len()).chain(values).collect()
}

/// Average true range: how far the price typically moves in one bar, gaps included.
pub fn atr(bars: &[Bar], length: usize) -> Line {
    let ranges = (0..bars.len()).map(|i| {
        let Bar { high, low, .. } = bars[i];
        match i.checked_sub(1).map(|p| bars[p].close) {
            Some(before) => high.max(before) - low.min(before),
            None => high - low,
        }
    });
    wilder(ranges, length)
}

/// The highest high of the `length` bars before each bar, not counting the bar itself.
pub fn highest_before(bars: &[Bar], length: usize) -> Line {
    before(bars, length, |w| w.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max))
}

/// The lowest low of the `length` bars before each bar, not counting the bar itself.
pub fn lowest_before(bars: &[Bar], length: usize) -> Line {
    before(bars, length, |w| w.iter().map(|b| b.low).fold(f64::INFINITY, f64::min))
}

fn before(bars: &[Bar], length: usize, pick: impl Fn(&[Bar]) -> f64) -> Line {
    (0..bars.len()).map(|i| i.checked_sub(length).map(|from| pick(&bars[from..i]))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closes(values: &[f64]) -> Vec<Bar> {
        let bar = |(i, &c): (usize, &f64)| Bar {
            time: i as i64,
            open: c,
            high: c + 1.0,
            low: c - 1.0,
            close: c,
            volume: 1.0,
        };
        values.iter().enumerate().map(bar).collect()
    }

    #[test]
    fn averages() {
        let bars = closes(&[1.0, 2.0, 3.0, 6.0]);
        assert_eq!(sma(&bars, 3), [None, None, Some(2.0), Some(11.0 / 3.0)]);
        assert_eq!(ema(&bars, 3), [None, None, Some(2.0), Some(4.0)]);
        assert_eq!(ema(&bars, 9), [None; 4]);
    }

    #[test]
    fn bands_are_two_deviations_wide() {
        let (middle, lower, upper) = bollinger(&closes(&[1.0, 3.0]), 2);
        assert_eq!((middle[1], lower[1], upper[1]), (Some(2.0), Some(0.0), Some(4.0)));
    }

    #[test]
    fn rsi_runs_from_0_to_100() {
        assert_eq!(rsi(&closes(&[1.0, 2.0, 3.0]), 2), [None, None, Some(100.0)]);
        assert_eq!(rsi(&closes(&[3.0, 2.0, 1.0]), 2), [None, None, Some(0.0)]);
        assert_eq!(rsi(&closes(&[1.0, 2.0, 1.0]), 2), [None, None, Some(50.0)]);
        assert!(rsi(&[], 2).is_empty());
    }

    #[test]
    fn true_range_includes_gaps() {
        assert_eq!(atr(&closes(&[10.0, 20.0]), 2), [None, Some((2.0 + 11.0) / 2.0)]);
    }

    #[test]
    fn extremes_leave_out_the_current_bar() {
        let bars = closes(&[1.0, 5.0, 9.0]);
        assert_eq!(highest_before(&bars, 2), [None, None, Some(6.0)]);
        assert_eq!(lowest_before(&bars, 2), [None, None, Some(0.0)]);
    }
}
