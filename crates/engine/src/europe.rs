//! Adds European stocks to a source of US ones.

use std::sync::Arc;

use crate::{
    Bar, Changes, Feed, FeedError, FeedInfo, Market, Quote, Sparcero, Stock, Timeframe,
    search::{LIMIT, quality},
    sparcero::without_legal_form,
};

pub struct WithEurope {
    us: Arc<dyn Feed>,
    europe: Sparcero,
}

impl WithEurope {
    pub fn new(us: Arc<dyn Feed>, europe: Sparcero) -> Self {
        Self { us, europe }
    }

    fn is_european(&self, symbol: &str) -> bool {
        Sparcero::covers(symbol) && self.us.describe(&[symbol.to_owned()]).is_empty()
    }

    fn split(&self, symbols: &[String]) -> (Vec<String>, Vec<String>) {
        symbols.iter().cloned().partition(|s| self.is_european(s))
    }
}

impl Feed for WithEurope {
    fn info(&self) -> FeedInfo {
        FeedInfo {
            label: "US and Europe",
            description: "Real US prices from Alpaca, where live trades come from one exchange, IEX, so live \
                          volume is lower than the full market's. European prices come from Sparcero and are \
                          about 15 minutes late.",
            europe: true,
            ..self.us.info()
        }
    }

    fn market(&self, symbol: &str) -> Market {
        if self.is_european(symbol) { Sparcero::market(symbol) } else { self.us.market(symbol) }
    }

    fn now(&self, symbol: &str) -> i64 {
        if self.is_european(symbol) { self.europe.now() } else { self.us.now(symbol) }
    }

    /// The best matches from both sides. Among equally good ones, US stocks come first.
    fn search(&self, query: &str) -> Result<Vec<Stock>, FeedError> {
        let mut found = self.us.search(query)?;
        match self.europe.search(query) {
            Ok(european) => found.extend(european),
            // US stocks can still be found while Sparcero does not answer.
            Err(error) if found.is_empty() => return Err(error),
            Err(_) => {}
        }
        let query = query.trim().to_lowercase();
        // Keeps the order within each side.
        let short = without_legal_form(&query);
        found
            .sort_by_key(|stock| quality(&query, stock).or_else(|| quality(short, stock)).unwrap_or(u8::MAX));
        found.truncate(LIMIT);
        Ok(found)
    }

    fn describe(&self, symbols: &[String]) -> Vec<Stock> {
        let (european, us) = self.split(symbols);
        [self.us.describe(&us), self.europe.describe(&european)].concat()
    }

    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError> {
        if self.is_european(symbol) {
            self.europe.history(symbol, timeframe)
        } else {
            self.us.history(symbol, timeframe)
        }
    }

    fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        let (european, us) = self.split(symbols);
        match (self.us.quotes(&us), self.europe.quotes(&european)) {
            (Ok(us), Ok(europe)) => Ok([us, europe].concat()),
            // Half of the prices are better than none. Live updates report what is wrong.
            (Ok(quotes), Err(error)) | (Err(error), Ok(quotes)) => {
                if quotes.is_empty() {
                    Err(error)
                } else {
                    Ok(quotes)
                }
            }
            (Err(error), Err(_)) => Err(error),
        }
    }

    fn watch(&self, symbols: &[String]) {
        let (european, us) = self.split(symbols);
        self.us.watch(&us);
        self.europe.watch(european);
    }

    fn poll(&self) -> Changes {
        let mut changes = self.us.poll();
        let Changes { trades, quotes } = self.europe.poll();
        changes.trades.extend(trades);
        changes.quotes.extend(quotes);
        changes
    }

    fn problem(&self) -> Option<String> {
        self.us.problem().or_else(|| self.europe.problem())
    }
}
