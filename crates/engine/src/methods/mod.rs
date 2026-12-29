//! Well-known trading methods, applied to a chart.
//!
//! Each method follows fixed rules and is checked against the past bars of the chart. That shows
//! how the rules work and how they would have done, not what will happen next.

mod math;
mod rules;
mod trades;

use serde::{Deserialize, Serialize};

pub use trades::{Outcome, Setup, Side, Summary};

use crate::{Bar, Chart, LinePoint, Timeframe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    OpeningRange,
    Vwap,
    Gap,
    Scalping,
    Momentum,
    MeanReversion,
    TrendPullback,
    Breakout,
    AverageCross,
    DipBuying,
    PivotPoints,
    Macd,
    Ichimoku,
    Fibonacci,
    SupportResistance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    /// Positions are closed before the market closes.
    Day,
    /// Positions are held for days or weeks.
    Swing,
    /// Works either way. On intraday candles, positions are closed before the market closes.
    Both,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MethodInfo {
    pub id: Method,
    pub name: &'static str,
    pub style: Style,
    /// Whether the rules need volume, which some price sources only report in part.
    pub uses_volume: bool,
    /// Timeframes the method works on. The first is the usual one.
    pub timeframes: &'static [Timeframe],
    pub idea: &'static str,
    pub entry: &'static str,
    pub exit: &'static str,
    /// What has to happen for the next entry.
    pub waiting_for: &'static str,
    /// The exit rule in a few words, for methods without a target.
    pub leave: Option<&'static str>,
}

/// How a line should look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    Fast,
    Slow,
    Edge,
    /// The averages and VWAP that every chart has look the same in a method.
    Average20,
    Average50,
    Vwap,
    /// Where a move ended.
    End,
    /// A price at which the method gives up.
    Stop,
    /// Helps to see where other lines come from.
    Guide,
    /// The space between the two pieces of this line is shaded.
    Cloud,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MethodLine {
    pub name: &'static str,
    pub look: Look,
    /// Whether the values are not prices, so that the line needs its own place below the chart.
    pub own_scale: bool,
    /// Separate pieces, for lines that start anew every day.
    pub pieces: Vec<Vec<LinePoint>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MethodResult {
    pub lines: Vec<MethodLine>,
    /// If not empty, only one piece of each line is shown at a time. The first pieces apply from
    /// the first time given here, and so on.
    pub parts: Vec<i64>,
    /// Oldest first.
    pub setups: Vec<Setup>,
    pub summary: Summary,
    /// The first bar that was checked.
    pub since: Option<i64>,
}

const DAY: &[Timeframe] = &[Timeframe::FiveMinutes, Timeframe::FifteenMinutes];
const SWING: &[Timeframe] = &[Timeframe::Day];
const BOTH: &[Timeframe] = &[Timeframe::Day, Timeframe::FiveMinutes, Timeframe::FifteenMinutes];

impl Method {
    pub const ALL: [Self; 15] = [
        Self::OpeningRange,
        Self::Vwap,
        Self::Gap,
        Self::Scalping,
        Self::Momentum,
        Self::MeanReversion,
        Self::TrendPullback,
        Self::Breakout,
        Self::AverageCross,
        Self::DipBuying,
        Self::PivotPoints,
        Self::Macd,
        Self::Ichimoku,
        Self::Fibonacci,
        Self::SupportResistance,
    ];

    pub fn info(self) -> MethodInfo {
        let (name, style, idea, entry, exit) = match self {
            Self::OpeningRange => (
                "Opening range (ORB)",
                Style::Day,
                "The first 15 minutes set a high and a low. A break out of that range can start the day's move.",
                "The first candle that closes above the range (buy) or below it (short). One per day.",
                "Stop at the other side of the range. Target at twice the risk.",
            ),
            Self::Vwap => (
                "VWAP",
                Style::Day,
                "VWAP is the average price paid today, weighted by volume. In a trend, the price often returns to it and turns.",
                "After at least three closes on one side of VWAP, a candle touches it and closes back on that side.",
                "Stop behind that candle. Target at twice the risk.",
            ),
            Self::Gap => (
                "Gap trading",
                Style::Day,
                "The stock opens at least 0.5% away from yesterday's close. The gap either continues or fills.",
                "After 15 minutes, a close beyond the range in the gap's direction follows it. A close on the other side bets that the gap fills.",
                "Stop at the other side of the range. Target at twice the risk, or at yesterday's close when the gap fills.",
            ),
            Self::Scalping => (
                "Scalping",
                Style::Day,
                "Many quick trades for small gains. Scalpers often use 1-minute charts, so 5 minutes is a slow version. Costs matter most here.",
                "The 9-bar average crosses the 21-bar average, with the price on the same side of VWAP.",
                "Stop behind the last five candles. Target equal to the risk.",
            ),
            Self::Momentum => (
                "Momentum",
                Style::Day,
                "A strong move on high volume tends to attract more buyers for a while.",
                "A close above the last 20 candles, with at least twice their average volume.",
                "Stop below the last three candles. Target at twice the risk.",
            ),
            Self::MeanReversion => (
                "Mean reversion",
                Style::Day,
                "After an extreme move, the price often returns to its average.",
                "The price closes outside a Bollinger band with RSI below 30 or above 70, then closes back inside.",
                "Stop behind the last three candles. Target at the price the middle band has at entry.",
            ),
            Self::TrendPullback => (
                "Trend pullback",
                Style::Swing,
                "In an uptrend, buy a dip instead of chasing a high.",
                "The 20-day average is above a rising 50-day average. A candle dips to the 20-day average and closes above it.",
                "Stop below the last three candles. Target at twice the risk.",
            ),
            Self::Breakout => (
                "20-day breakout",
                Style::Swing,
                "A new 20-day high can be the start of a longer trend.",
                "A close above the highest price of the last 20 days.",
                "Sell on a close below the lowest price of the last 10 days. Stop at twice the average daily range.",
            ),
            Self::AverageCross => (
                "Average crossover",
                Style::Swing,
                "Follow the trend when a short average crosses a long one. It is slow, and loses in sideways markets.",
                "The 20-day average crosses above the 50-day average.",
                "Sell when it crosses back below. Stop at three times the average daily range.",
            ),
            Self::DipBuying => (
                "Dip buying (RSI 2)",
                Style::Swing,
                "In a long uptrend, a short sharp fall often recovers within days.",
                "The price is above its 200-day average and the 2-day RSI falls below 10.",
                "Sell on a close above the 5-day average. Stop at three times the average daily range.",
            ),
            Self::PivotPoints => (
                "Pivot points",
                Style::Day,
                "Yesterday's high, low and close give today's pivot (P), with resistance above it (R1, R2) and support below it (S1, S2). Many day traders watch the same levels.",
                "After at least three closes on one side of a level, a candle touches it and closes back on that side.",
                "Target at the next level. Stop half an average candle behind the level and the candle. Skipped if the target is closer than the stop.",
            ),
            Self::Macd => (
                "MACD",
                Style::Swing,
                "MACD is the 12-day average less the 26-day average. It shows whether a move gains or loses strength.",
                "The price is above its 200-day average. MACD is below zero, so there was a dip, and crosses above its signal line.",
                "Sell when MACD crosses back below the signal line. Stop at three times the average daily range.",
            ),
            Self::Ichimoku => (
                "Ichimoku cloud",
                Style::Swing,
                "The cloud shows support from past highs and lows. A price above it means an uptrend.",
                "The price is above the cloud and closed below the base line in the last ten days. It then closes back above the conversion line.",
                "Stop below the low of the last five candles. Target at twice the risk.",
            ),
            Self::Fibonacci => (
                "Fibonacci",
                Style::Both,
                "After a strong move, the price often gives back part of it before it goes on. Many traders wait for it between the 50% and 61.8% levels.",
                "After a rise, a candle dips below the 50% level and closes back above it. The other way round after a fall (short). One per move.",
                "Stop at the 78.6% level. Target at the end of the earlier move.",
            ),
            Self::SupportResistance => (
                "Support & resistance",
                Style::Both,
                "Prices where the stock turned at least twice before often stop it again.",
                "After at least three closes above a support, a candle touches it and closes back above it (buy). The other way round at a resistance (short).",
                "Stop half an average candle behind the level and the candle. Target at twice the risk.",
            ),
        };
        let timeframes = match style {
            Style::Day => DAY,
            Style::Swing => SWING,
            Style::Both => BOTH,
        };
        let uses_volume = matches!(self, Self::Vwap | Self::Scalping | Self::Momentum);
        let waiting_for = match self {
            Self::OpeningRange => "a close outside the first 15 minutes' range",
            Self::Vwap => "a touch of VWAP that turns",
            Self::Gap => "a gap of at least 0.5% at the open",
            Self::Scalping => "the 9-bar and 21-bar averages to cross",
            Self::Momentum => "a 20-bar high on twice the usual volume",
            Self::MeanReversion => "a return from outside the bands",
            Self::TrendPullback => "a dip to the 20-day average in an uptrend",
            Self::Breakout => "a close above the 20-day high",
            Self::AverageCross => "the 20-day average to cross above the 50-day",
            Self::DipBuying => "RSI below 10, above the 200-day average",
            Self::PivotPoints => "a touch of a level that turns",
            Self::Macd => "MACD to cross its signal line below zero",
            Self::Ichimoku => "a dip that ends above the cloud",
            Self::Fibonacci => "a return to the 50% level that turns",
            Self::SupportResistance => "a touch of a level that turns",
        };
        let leave = match self {
            Self::Breakout => Some("Sell below the 10-day low"),
            Self::AverageCross => Some("Sell when 20-day crosses below 50-day"),
            Self::DipBuying => Some("Sell above the 5-day average"),
            Self::Macd => Some("Sell when MACD crosses below its signal"),
            _ => None,
        };
        MethodInfo { id: self, name, style, uses_volume, timeframes, idea, entry, exit, waiting_for, leave }
    }

    /// Applies the method to every finished bar. A bar still in progress could change its mind.
    /// Returns nothing if the method does not work on the chart's timeframe.
    pub fn apply(self, chart: &Chart, now: i64) -> Option<MethodResult> {
        let info = self.info();
        let (market, timeframe) = (chart.market(), chart.timeframe());
        if !info.timeframes.contains(&timeframe) {
            return None;
        }
        let bars = chart.bars();
        let finished =
            bars.iter().rposition(|b| market.bar_end(timeframe, b.time) <= now).map_or(0, |i| i + 1);
        let bars: &[Bar] = &bars[..finished];
        let rules::Plan { lines, parts, entries, leave, leave_at, reason } = rules::plan(self, market, bars);
        let mut setups =
            trades::follow(market, bars, &entries, (timeframe != Timeframe::Day).then_some(now), &*leave);
        for setup in &mut setups {
            if let Ok(bar) = bars.binary_search_by_key(&setup.time, |b| b.time) {
                setup.reason = reason(bar, setup.side);
            }
            if setup.outcome == Outcome::Open {
                setup.leave_at = leave_at.as_ref().and_then(|line| *line.last()?);
            }
        }
        Some(MethodResult {
            lines,
            parts,
            summary: Summary::of(&setups),
            setups,
            since: bars.first().map(|b| b.time),
        })
    }
}
