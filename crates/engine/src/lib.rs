//! The part of Stock View that every platform shares: candles, indicators and
//! price feeds. It has no user interface code, so the Linux desktop app and a
//! future Android app can both use it.

mod alpaca;
mod chart;
mod decimals;
mod europe;
mod feed;
mod levels;
mod measure;
mod methods;
mod range;
mod sample;
mod search;
mod session;
mod sparcero;
mod types;

pub use alpaca::{Alpaca, Credentials, Options as AlpacaOptions};
pub use chart::{Chart, ChartTail, LinePoint, refine};
pub use decimals::decimals;
pub use europe::WithEurope;
pub use feed::{Changes, Feed, FeedError, FeedInfo};
pub use levels::{Level, LevelKind, TrendLine, find_levels, find_trend_lines};
pub use measure::{Measure, measure};
pub use methods::{Method, MethodInfo, MethodLine, MethodResult, Outcome, Setup, Side, Style, Summary};
pub use range::Range;
pub use sample::SampleFeed;
pub use session::Market;
pub use sparcero::{Options as SparceroOptions, Sparcero};
pub use types::{Bar, Quote, Stock, Timeframe, Trade};
