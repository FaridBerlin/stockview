use serde::Serialize;

use crate::Bar;

/// What the price did over a period.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    pub first_time: i64,
    pub last_time: i64,
    pub bars: usize,
    /// The first bar's opening price.
    pub open: f64,
    /// The last bar's closing price.
    pub close: f64,
    pub change: f64,
    pub change_percent: f64,
    pub high: f64,
    pub high_time: i64,
    pub low: f64,
    pub low_time: i64,
    /// From the low to the high, as a share of the low.
    pub range_percent: f64,
    pub average_volume: f64,
}

/// Measures the bars that open between `from` and `to`, both included. Nothing if there are none.
pub fn measure(bars: &[Bar], from: i64, to: i64) -> Option<Measure> {
    let start = bars.partition_point(|b| b.time < from);
    let end = bars.partition_point(|b| b.time <= to);
    let bars = bars.get(start..end)?;
    let (first, last) = (bars.first()?, bars.last()?);
    // On a tie, the earlier bar counts.
    let highest = bars.iter().reduce(|a, b| if b.high > a.high { b } else { a })?;
    let lowest = bars.iter().reduce(|a, b| if b.low < a.low { b } else { a })?;
    let change = last.close - first.open;
    Some(Measure {
        first_time: first.time,
        last_time: last.time,
        bars: bars.len(),
        open: first.open,
        close: last.close,
        change,
        change_percent: change / first.open * 100.0,
        high: highest.high,
        high_time: highest.time,
        low: lowest.low,
        low_time: lowest.time,
        range_percent: (highest.high / lowest.low - 1.0) * 100.0,
        average_volume: bars.iter().map(|b| b.volume).sum::<f64>() / bars.len() as f64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars() -> Vec<Bar> {
        [(10.0, 12.0, 9.0, 11.0), (11.0, 15.0, 10.0, 14.0), (14.0, 15.0, 8.0, 9.0), (9.0, 30.0, 1.0, 20.0)]
            .iter()
            .enumerate()
            .map(|(i, &(open, high, low, close))| Bar {
                time: i as i64 * 100,
                open,
                high,
                low,
                close,
                volume: 10.0 * i as f64,
            })
            .collect()
    }

    #[test]
    fn measures_only_the_period() {
        let m = measure(&bars(), 0, 200).unwrap();
        assert_eq!((m.bars, m.open, m.close, m.change, m.change_percent), (3, 10.0, 9.0, -1.0, -10.0));
        assert_eq!((m.high, m.high_time, m.low, m.low_time), (15.0, 100, 8.0, 200));
        assert_eq!((m.range_percent, m.average_volume), (87.5, 10.0));
    }

    #[test]
    fn needs_at_least_one_bar() {
        assert_eq!(measure(&bars(), 100, 199).unwrap().bars, 1);
        assert_eq!(measure(&bars(), 101, 199), None);
        assert_eq!(measure(&bars(), 200, 100), None);
        assert_eq!(measure(&[], 0, 100), None);
    }
}
