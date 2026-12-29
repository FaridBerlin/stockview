use serde::Serialize;

use crate::{Bar, Market, Quote, Stock, Timeframe, Trade};

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum FeedError {
    #[error("There is no stock with the symbol {0}.")]
    UnknownSymbol(String),
    #[error("There are no prices for {0} in this period.")]
    NoPrices(String),
    #[error("Alpaca did not accept these keys. Check that they belong to your paper account.")]
    KeysRejected,
    #[error("{0} did not accept this token.")]
    KeyRefused(&'static str),
    #[error("Too many requests at once. Wait a minute, then try again.")]
    RateLimited,
    #[error("Could not reach {service}: {reason}")]
    Unreachable { service: &'static str, reason: String },
    #[error("{service} reported a problem: {reason}")]
    Provider { service: &'static str, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedInfo {
    /// Separates the lists and drawings saved for each source.
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// The watchlist to begin with, until the user changes it.
    pub starter_symbols: &'static [&'static str],
    /// Whether European stocks are available too.
    pub europe: bool,
}

/// What happened since the last call to [`Feed::poll`].
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// Oldest first, each with its symbol.
    pub trades: Vec<(String, Trade)>,
    pub quotes: Vec<Quote>,
}

/// Where prices come from. A new provider only has to implement this trait.
///
/// `search`, `describe`, `history` and `quotes` may wait for the network. The others return at once.
pub trait Feed: Send + Sync {
    fn info(&self) -> FeedInfo;

    /// Where a stock is traded, which decides its trading hours.
    fn market(&self, symbol: &str) -> Market;

    /// The time in Unix seconds up to which a stock's prices are known. Simulated markets have their own.
    fn now(&self, symbol: &str) -> i64;

    /// The best matches for a symbol or company name, ignoring case. Without a query, well-known stocks.
    fn search(&self, query: &str) -> Result<Vec<Stock>, FeedError>;

    /// Names for the given symbols. Unknown symbols are left out. May wait for the network.
    fn describe(&self, symbols: &[String]) -> Vec<Stock>;

    /// Bars to build a chart from, in ascending time order. They may be finer than `timeframe`.
    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError>;

    /// Unknown symbols are left out.
    fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError>;

    /// Chooses the stocks to report changes for, most important first.
    fn watch(&self, symbols: &[String]);

    fn poll(&self) -> Changes;

    /// Why live prices are not arriving, or nothing if all is well.
    fn problem(&self) -> Option<String> {
        None
    }
}
