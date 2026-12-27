//! The part of Stock View that every platform shares: candles, indicators and
//! price feeds. It has no user interface code, so the Linux desktop app and a
//! future Android app can both use it.

mod chart;
mod feed;
mod sample;
mod session;
mod types;

pub use chart::{Chart, ChartTail, LinePoint};
pub use feed::{Feed, FeedError};
pub use sample::SampleFeed;
pub use types::{Bar, Quote, Stock, Timeframe, Trade};
