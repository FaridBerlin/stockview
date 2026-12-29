//! Real US stock prices from Alpaca's free Basic plan.
//!
//! That plan has two kinds of data, and this feed joins them:
//! - prices from all US exchanges, but only when they are at least 15 minutes old
//! - live trades from one exchange, IEX, for up to 30 stocks
//!
//! Only regular trading hours are shown.

mod book;
mod rest;
mod stream;

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use book::Book;
use rest::{Rest, Source};
use stream::Stream;

use crate::{
    Bar, Changes, Feed, FeedError, FeedInfo, Market, Quote, Stock, Timeframe, Trade, search::search,
};

const MARKET: Market = Market::NewYork;
const DAY: i64 = 86_400;
/// How recent prices from all exchanges may be. One minute more than the plan's limit, to be safe.
const DELAY: i64 = 16 * 60;
/// How often prices are fetched for stocks that the live stream does not cover.
const REFRESH: Duration = Duration::from_secs(15);
/// Every so many refreshes, official closing prices are loaded again.
const RELOAD_EVERY: u32 = 20;
/// How many stocks to ask for at once when ranking all of them. More would make the address too long.
const RANKED_AT_ONCE: usize = 500;

/// API keys for an Alpaca paper account. Those keys cannot move real money.
#[derive(Clone)]
pub struct Credentials {
    pub key_id: String,
    pub secret: String,
}

/// Leaves the secret out, so it cannot end up in a log.
impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials").finish_non_exhaustive()
    }
}

/// Server addresses and the clock. Tests replace these; the app uses the default.
#[derive(Debug, Clone)]
pub struct Options {
    pub trading_url: String,
    pub data_url: String,
    pub stream_url: String,
    /// The current time in Unix seconds.
    pub clock: fn() -> i64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            // The paper address refuses keys for a real-money account, which is what we want.
            trading_url: "https://paper-api.alpaca.markets".into(),
            data_url: "https://data.alpaca.markets".into(),
            stream_url: "wss://stream.data.alpaca.markets/v2/iex".into(),
            clock: || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
        }
    }
}

pub struct Alpaca {
    shared: Arc<Shared>,
    live: Mutex<mpsc::Receiver<(String, Trade)>>,
    /// Closing this channel stops the refresh thread.
    _running: mpsc::Sender<()>,
}

struct Shared {
    rest: Rest,
    clock: fn() -> i64,
    /// Every stock Alpaca knows, by symbol.
    stocks: HashMap<String, Stock>,
    /// Money traded per stock over the last days, to list well-known stocks first in a search.
    turnover: Mutex<HashMap<String, f64>>,
    book: Mutex<Book>,
    stream: Stream,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Alpaca {
    /// Checks the keys, loads the list of stocks and starts the live stream.
    pub fn connect(credentials: Credentials, options: Options) -> Result<Self, FeedError> {
        let rest = Rest::new(&credentials, &options);
        let stocks = rest.stocks()?;
        let (send, live) = mpsc::channel();
        let shared = Arc::new(Shared {
            rest,
            clock: options.clock,
            stocks,
            turnover: Mutex::default(),
            book: Mutex::default(),
            stream: Stream::start(options.stream_url, credentials, send.clone()),
        });
        let (running, stop) = mpsc::channel();
        thread::spawn({
            let shared = Arc::clone(&shared);
            move || shared.keep_fresh(&send, &stop)
        });
        Ok(Self { shared, live: Mutex::new(live), _running: running })
    }
}

impl Shared {
    /// Keeps prices moving for stocks beyond the stream's limit, or for all while it is down.
    fn keep_fresh(&self, send: &mpsc::Sender<(String, Trade)>, stop: &mpsc::Receiver<()>) {
        self.rank_stocks(stop);
        let mut rounds = 0;
        while stop.recv_timeout(REFRESH) == Err(mpsc::RecvTimeoutError::Timeout) {
            rounds += 1;
            // A failed request is simply tried again in the next round.
            if rounds % RELOAD_EVERY == 0 {
                let _ = self.load_quotes(&self.stream.watched());
            }
            if !MARKET.is_regular_hours((self.clock)()) {
                continue;
            }
            for (symbol, trade) in self.rest.latest_trades(&self.stream.not_streamed()).unwrap_or_default() {
                // The size may already be counted in a bar, so only the price is passed on.
                let _ = send.send((symbol, Trade { size: 0.0, ..trade }));
            }
        }
    }

    /// Until this is done, or where a request fails, a search simply lists shorter symbols first.
    fn rank_stocks(&self, stop: &mpsc::Receiver<()>) {
        let symbols: Vec<_> = self.stocks.keys().cloned().collect();
        let now = (self.clock)();
        for part in symbols.chunks(RANKED_AT_ONCE) {
            if stop.try_recv() == Err(mpsc::TryRecvError::Disconnected) {
                return;
            }
            // A week always includes a trading day.
            let Ok(days) = self.rest.bars(part, "1Day", now - 7 * DAY, now - DELAY, Source::AllExchanges)
            else {
                continue;
            };
            let traded = days
                .into_iter()
                .map(|(symbol, bars)| (symbol, bars.iter().map(|b| b.close * b.volume).sum::<f64>()));
            lock(&self.turnover).extend(traded);
        }
    }

    fn known(&self, symbols: &[String]) -> Vec<String> {
        symbols.iter().filter(|s| self.stocks.contains_key(*s)).cloned().collect()
    }

    fn load_quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        let symbols = self.known(symbols);
        if symbols.is_empty() {
            return Ok(Vec::new());
        }
        let now = (self.clock)();
        // Twelve days always include two sessions, even around holidays.
        let days = self.rest.bars(&symbols, "1Day", now - 12 * DAY, now - DELAY, Source::AllExchanges)?;
        let latest = self.rest.latest_trades(&symbols)?;
        let mut book = lock(&self.book);
        for (symbol, bars) in &days {
            book.set_closes(symbol, bars);
        }
        for (symbol, trade) in &latest {
            if trade.time >= now - DELAY && MARKET.is_regular_hours(trade.time) {
                book.apply(symbol, trade);
            }
        }
        Ok(symbols.iter().filter_map(|s| book.quote(s)).collect())
    }

    /// Regular-hours bars from `start` until now, complete except for the last few minutes.
    /// The last ones are made of at most five minutes each.
    fn intraday(&self, symbol: &str, step: &str, start: i64) -> Result<Vec<Bar>, FeedError> {
        let now = (self.clock)();
        // On a quarter hour, so that no bar of five minutes or more mixes the two sources.
        let split = (now - DELAY).div_euclid(900) * 900;
        let one = [symbol.to_owned()];
        let fine = if step == "1Min" { step } else { "5Min" };
        let mut bars = Vec::new();
        for (step, from, to, source) in
            [(step, start, split - 1, Source::AllExchanges), (fine, split, now, Source::Iex)]
        {
            let mut part = self.rest.bars(&one, step, from, to, source)?;
            bars.append(&mut part.remove(symbol).unwrap_or_default());
        }
        bars.retain(|b| MARKET.is_regular_hours(b.time));
        Ok(bars)
    }

    fn daily(&self, symbol: &str, years: i64) -> Result<Vec<Bar>, FeedError> {
        let now = (self.clock)();
        let today = MARKET.date_of(now);
        let one = [symbol.to_owned()];
        let mut found =
            self.rest.bars(&one, "1Day", now - years * 365 * DAY, now - DELAY, Source::AllExchanges)?;
        let mut bars = found.remove(symbol).unwrap_or_default();
        // Today's bar is built from intraday bars instead, so it can include the last few minutes.
        let recent = self.intraday(symbol, "5Min", now - DAY)?;
        if recent.iter().any(|b| MARKET.date_of(b.time) == today) {
            bars.retain(|b| MARKET.date_of(b.time) < today);
            bars.extend(recent.into_iter().filter(|b| MARKET.date_of(b.time) == today));
        }
        Ok(bars)
    }
}

impl Feed for Alpaca {
    fn info(&self) -> FeedInfo {
        FeedInfo {
            id: "alpaca",
            label: "Alpaca",
            description: "Real US stock prices. Live trades come from one exchange, IEX, so live volume is \
                          lower than the full market's. Older prices include all US exchanges.",
            starter_symbols: &["AAPL", "MSFT", "NVDA", "AMZN", "GOOGL"],
            europe: false,
        }
    }

    fn market(&self, _symbol: &str) -> Market {
        MARKET
    }

    fn now(&self, _symbol: &str) -> i64 {
        (self.shared.clock)()
    }

    fn search(&self, query: &str) -> Result<Vec<Stock>, FeedError> {
        let turnover = lock(&self.shared.turnover);
        Ok(search(query, self.shared.stocks.values(), |s| turnover.get(s).copied().unwrap_or(0.0)))
    }

    fn describe(&self, symbols: &[String]) -> Vec<Stock> {
        symbols.iter().filter_map(|s| self.shared.stocks.get(s)).cloned().collect()
    }

    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError> {
        if !self.shared.stocks.contains_key(symbol) {
            return Err(FeedError::UnknownSymbol(symbol.to_owned()));
        }
        let now = (self.shared.clock)();
        let bars = match timeframe {
            Timeframe::OneMinute | Timeframe::TwoMinutes => {
                self.shared.intraday(symbol, "1Min", now - 7 * DAY)
            }
            Timeframe::FiveMinutes | Timeframe::FifteenMinutes => {
                self.shared.intraday(symbol, "5Min", now - 60 * DAY)
            }
            // Hours start at half past, so they are put together from quarter hours.
            Timeframe::Hour => self.shared.intraday(symbol, "15Min", now - 180 * DAY),
            Timeframe::Day => self.shared.daily(symbol, 5),
            Timeframe::Week => self.shared.daily(symbol, 10),
        }?;
        if bars.is_empty() {
            return Err(FeedError::NoPrices(symbol.to_owned()));
        }
        Ok(bars)
    }

    fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        self.shared.load_quotes(symbols)
    }

    fn watch(&self, symbols: &[String]) {
        self.shared.stream.watch(self.shared.known(symbols));
    }

    fn poll(&self) -> Changes {
        let trades: Vec<_> =
            lock(&self.live).try_iter().filter(|(_, t)| MARKET.is_regular_hours(t.time)).collect();
        let mut book = lock(&self.shared.book);
        for (symbol, trade) in &trades {
            book.apply(symbol, trade);
        }
        Changes { trades, quotes: book.take_changed() }
    }

    fn problem(&self) -> Option<String> {
        self.shared.stream.problem()
    }
}
