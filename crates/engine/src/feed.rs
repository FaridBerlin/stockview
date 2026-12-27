use crate::{Bar, Quote, Stock, Timeframe, Trade};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FeedError {
    #[error("There is no stock with the symbol {0}.")]
    UnknownSymbol(String),
}

/// Where prices come from. A new provider only has to implement this trait.
pub trait Feed: Send {
    /// Shown in the app so it is always clear where prices come from.
    fn label(&self) -> &str;

    /// Stocks whose symbol or name contains `query`, ignoring case.
    fn search(&self, query: &str) -> Vec<Stock>;

    /// Bars to build a chart from, in ascending time order. They may be finer than `timeframe`.
    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError>;

    fn quote(&self, symbol: &str) -> Result<Quote, FeedError>;

    /// Trades since the last call, oldest first, each with its symbol.
    fn poll(&mut self) -> Vec<(String, Trade)>;
}
