use serde::{Deserialize, Serialize};

/// One candle. `time` is when the bar opened, in Unix seconds (UTC).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Bar {
    pub time: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// A single sale reported by the market.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trade {
    pub time: i64,
    pub price: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timeframe {
    #[serde(rename = "1m")]
    OneMinute,
    #[serde(rename = "2m")]
    TwoMinutes,
    #[serde(rename = "5m")]
    FiveMinutes,
    #[serde(rename = "15m")]
    FifteenMinutes,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "1D")]
    Day,
    #[serde(rename = "1W")]
    Week,
}

impl Timeframe {
    pub const ALL: [Self; 7] = [
        Self::OneMinute,
        Self::TwoMinutes,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::Hour,
        Self::Day,
        Self::Week,
    ];

    pub fn is_intraday(self) -> bool {
        !matches!(self, Self::Day | Self::Week)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stock {
    pub symbol: String,
    pub name: String,
    /// Empty for US stocks, whose exchange makes no difference here.
    pub exchange: String,
    /// An ISO code, or `GBX` for pence.
    pub currency: String,
}

impl Stock {
    /// A stock on one of the US exchanges.
    pub fn us(symbol: impl Into<String>, name: impl Into<String>) -> Self {
        Self { symbol: symbol.into(), name: name.into(), exchange: String::new(), currency: "USD".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub symbol: String,
    pub price: f64,
    pub previous_close: f64,
    /// How many decimals the stock's prices need.
    pub decimals: u8,
}
