use serde::Serialize;

use crate::{Bar, Market, Timeframe, Trade, decimals};

const SHORT: usize = 20;
const LONG: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LinePoint {
    pub time: i64,
    pub value: f64,
}

/// Candles and indicators for one timeframe, kept up to date trade by trade.
#[derive(Debug, Clone, Serialize)]
pub struct Chart {
    #[serde(skip)]
    market: Market,
    #[serde(skip)]
    timeframe: Timeframe,
    bars: Vec<Bar>,
    sma20: Vec<LinePoint>,
    sma50: Vec<LinePoint>,
    /// Empty on daily and weekly charts, because VWAP restarts every session.
    vwap: Vec<LinePoint>,
    #[serde(skip)]
    session: VwapSession,
}

/// The newest bar and its indicator values: all that changes when a trade arrives.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartTail {
    pub bar: Bar,
    pub sma20: Option<f64>,
    pub sma50: Option<f64>,
    pub vwap: Option<f64>,
}

/// Running totals for today's VWAP, not counting the newest bar.
#[derive(Debug, Clone, Copy, Default)]
struct VwapSession {
    value: f64,
    volume: f64,
}

impl VwapSession {
    fn add(&mut self, bar: &Bar) {
        self.value += typical_price(bar) * bar.volume;
        self.volume += bar.volume;
    }

    fn including(mut self, bar: &Bar) -> f64 {
        self.add(bar);
        if self.volume > 0.0 { self.value / self.volume } else { typical_price(bar) }
    }
}

fn typical_price(bar: &Bar) -> f64 {
    (bar.high + bar.low + bar.close) / 3.0
}

impl Chart {
    /// Builds a chart from finer bars in ascending time order.
    pub fn new(market: Market, timeframe: Timeframe, source: &[Bar]) -> Self {
        let bars = aggregate(market, timeframe, source);
        let mut chart = Self {
            market,
            timeframe,
            sma20: moving_average(&bars, SHORT),
            sma50: moving_average(&bars, LONG),
            vwap: Vec::new(),
            session: VwapSession::default(),
            bars,
        };
        if timeframe.is_intraday() {
            for i in 0..chart.bars.len() {
                chart.roll_session(i);
                let bar = &chart.bars[i];
                chart.vwap.push(LinePoint { time: bar.time, value: chart.session.including(bar) });
            }
        }
        chart
    }

    pub fn market(&self) -> Market {
        self.market
    }

    pub fn timeframe(&self) -> Timeframe {
        self.timeframe
    }

    /// How many decimals its prices need.
    pub fn decimals(&self) -> u8 {
        decimals(self.market, &self.bars)
    }

    pub fn bars(&self) -> &[Bar] {
        &self.bars
    }

    /// Applies a trade to the newest bar, or starts a new one.
    /// Late trades that belong to an earlier bar are ignored.
    pub fn apply(&mut self, trade: &Trade) {
        let started = match apply_trade(&mut self.bars, self.market, self.timeframe, trade) {
            Applied::Ignored => return,
            Applied::Updated => false,
            Applied::Started => true,
        };
        let last = self.bars.len() - 1;
        if self.timeframe.is_intraday() {
            if started {
                self.roll_session(last);
            }
            let bar = &self.bars[last];
            set_last(&mut self.vwap, LinePoint { time: bar.time, value: self.session.including(bar) });
        }
        for (line, length) in [(&mut self.sma20, SHORT), (&mut self.sma50, LONG)] {
            if let Some(window) = self.bars.len().checked_sub(length) {
                let sum: f64 = self.bars[window..].iter().map(|b| b.close).sum();
                set_last(line, LinePoint { time: self.bars[last].time, value: sum / length as f64 });
            }
        }
    }

    pub fn tail(&self) -> Option<ChartTail> {
        let value = |line: &[LinePoint]| line.last().map(|p| p.value);
        Some(ChartTail {
            bar: *self.bars.last()?,
            sma20: value(&self.sma20),
            sma50: value(&self.sma50),
            vwap: value(&self.vwap),
        })
    }

    /// Prepares the VWAP totals for bar `i`: adds the bar before it, or starts over on a new day.
    fn roll_session(&mut self, i: usize) {
        match i.checked_sub(1).map(|p| self.bars[p]) {
            Some(previous)
                if self.market.date_of(previous.time) == self.market.date_of(self.bars[i].time) =>
            {
                self.session.add(&previous);
            }
            _ => self.session = VwapSession::default(),
        }
    }
}

/// Puts finer bars in place of the newest ones of `bars`, from the first moment both cover.
pub fn refine(bars: &[Bar], finer: &[Bar]) -> Vec<Bar> {
    let from = finer.first().map_or(bars.len(), |first| bars.partition_point(|b| b.time < first.time));
    let Some(split) = bars.get(from) else { return bars.to_vec() };
    let finer = &finer[finer.partition_point(|b| b.time < split.time)..];
    if finer.is_empty() { bars.to_vec() } else { [&bars[..from], finer].concat() }
}

fn set_last(line: &mut Vec<LinePoint>, point: LinePoint) {
    match line.last_mut() {
        Some(last) if last.time == point.time => *last = point,
        _ => line.push(point),
    }
}

fn moving_average(bars: &[Bar], length: usize) -> Vec<LinePoint> {
    bars.windows(length)
        .map(|w| LinePoint {
            time: w[length - 1].time,
            value: w.iter().map(|b| b.close).sum::<f64>() / length as f64,
        })
        .collect()
}

fn aggregate(market: Market, timeframe: Timeframe, source: &[Bar]) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for bar in source {
        let start = market.bar_start(timeframe, bar.time);
        match out.last_mut() {
            Some(last) if last.time == start => {
                last.high = last.high.max(bar.high);
                last.low = last.low.min(bar.low);
                last.close = bar.close;
                last.volume += bar.volume;
            }
            _ => out.push(Bar { time: start, ..*bar }),
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    Updated,
    Started,
    Ignored,
}

pub(crate) fn apply_trade(
    bars: &mut Vec<Bar>,
    market: Market,
    timeframe: Timeframe,
    trade: &Trade,
) -> Applied {
    let start = market.bar_start(timeframe, trade.time);
    match bars.last_mut() {
        Some(last) if start < last.time => Applied::Ignored,
        Some(last) if start == last.time => {
            last.high = last.high.max(trade.price);
            last.low = last.low.min(trade.price);
            last.close = trade.price;
            last.volume += trade.size;
            Applied::Updated
        }
        _ => {
            let Trade { price, size, .. } = *trade;
            bars.push(Bar { time: start, open: price, high: price, low: price, close: price, volume: size });
            Applied::Started
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Market::NewYork;
    use chrono::NaiveDate;

    fn open(day: u32) -> i64 {
        NewYork.open_of(NaiveDate::from_ymd_opt(2026, 12, day).unwrap())
    }

    fn flat(time: i64, price: f64, volume: f64) -> Bar {
        Bar { time, open: price, high: price, low: price, close: price, volume }
    }

    #[test]
    fn merges_bars_into_a_longer_timeframe() {
        let t = open(21);
        let bars = [
            Bar { time: t, open: 5.0, high: 8.0, low: 4.0, close: 6.0, volume: 10.0 },
            Bar { time: t + 300, open: 6.0, high: 9.0, low: 3.0, close: 7.0, volume: 20.0 },
        ];
        let chart = Chart::new(NewYork, Timeframe::Day, &bars);
        assert_eq!(chart.bars(), [Bar { time: t, open: 5.0, high: 9.0, low: 3.0, close: 7.0, volume: 30.0 }]);
    }

    #[test]
    fn finer_bars_replace_the_newest_ones() {
        let bars: Vec<_> = (0..4).map(|i| flat(i * 300, 1.0, 1.0)).collect();
        // Starts in the middle of the second bar, so only the third and fourth are complete.
        let finer: Vec<_> = (7..20).map(|i| flat(i * 60, 2.0, 1.0)).collect();
        let times: Vec<_> = refine(&bars, &finer).iter().map(|b| b.time).collect();
        assert_eq!(times, [0, 300, 600, 660, 720, 780, 840, 900, 960, 1020, 1080, 1140]);
        assert_eq!(refine(&bars, &[]), bars);
        assert_eq!(refine(&bars, &finer[12..]), bars);
    }

    #[test]
    fn averages_only_full_windows() {
        let bars: Vec<_> = (0..21).map(|i| flat(i64::from(i), f64::from(i), 1.0)).collect();
        let line = moving_average(&bars, 20);
        assert_eq!(line, [LinePoint { time: 19, value: 9.5 }, LinePoint { time: 20, value: 10.5 }]);
        assert!(moving_average(&bars, 50).is_empty());
    }

    #[test]
    fn vwap_is_weighted_by_volume_and_restarts_each_day() {
        let bars = [flat(open(21), 10.0, 1.0), flat(open(21) + 300, 20.0, 3.0), flat(open(22), 50.0, 2.0)];
        let chart = Chart::new(NewYork, Timeframe::FiveMinutes, &bars);
        let values: Vec<_> = chart.vwap.iter().map(|p| p.value).collect();
        assert_eq!(values, [10.0, 17.5, 50.0]);
        assert!(Chart::new(NewYork, Timeframe::Day, &bars).vwap.is_empty());
    }

    /// Updating trade by trade must give the same chart as building it from scratch.
    #[test]
    fn live_updates_match_a_rebuilt_chart() {
        let trades: Vec<_> = (0..4000)
            .map(|i| {
                let day = open([21, 22, 23][i / 1500]);
                Trade {
                    time: day + (i as i64 % 1500) * 15,
                    price: 100.0 + (i as f64 * 0.37).sin() * 5.0,
                    size: 1.0 + (i % 7) as f64,
                }
            })
            .collect();
        for timeframe in Timeframe::ALL {
            let mut source = Vec::new();
            let mut live = Chart::new(NewYork, timeframe, &[]);
            for trade in &trades {
                apply_trade(&mut source, NewYork, Timeframe::OneMinute, trade);
                live.apply(trade);
            }
            let rebuilt = Chart::new(NewYork, timeframe, &source);
            assert_eq!(live.bars, rebuilt.bars, "{timeframe:?}");
            for (a, b) in [(&live.sma20, &rebuilt.sma20), (&live.sma50, &rebuilt.sma50)] {
                assert_eq!(a, b, "{timeframe:?}");
            }
            assert_eq!(live.vwap.len(), rebuilt.vwap.len());
        }
    }

    #[test]
    fn ignores_late_trades() {
        let t = open(21);
        let mut chart =
            Chart::new(NewYork, Timeframe::FiveMinutes, &[flat(t, 10.0, 1.0), flat(t + 300, 11.0, 1.0)]);
        let before = chart.tail();
        chart.apply(&Trade { time: t + 10, price: 99.0, size: 5.0 });
        assert_eq!(chart.tail(), before);
    }
}
