//! European stock prices from Sparcero's free service, about 15 minutes late.
//!
//! Exchanges have to publish their trades for free after 15 minutes. Sparcero collects them and
//! makes candles of them. It knows stocks by ISIN, so tickers are looked up first.

mod exchanges;
mod known;
mod rest;

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use chrono::DateTime;
use exchanges::{EXCHANGES, Exchange};
use known::{KNOWN, known};
use rest::{Instrument, MOST_ISINS, MOST_PAIRS, Period, Rest, Series};

use crate::{
    Bar, Changes, FeedError, Market, Quote, Stock, Timeframe, Trade, decimals,
    search::{LIMIT, quality},
};

const DAY: i64 = 86_400;
/// Trades that are older than this have all arrived.
const DELAY: i64 = 20 * 60;
/// How long trades are expected to go on arriving after the close, including the closing auction.
const AFTER_CLOSE: i64 = 45 * 60;
const REFRESH: Duration = Duration::from_secs(60);
/// Today's candles are loaded again for a new chart if they are older than this.
const FRESH: Duration = Duration::from_secs(90);

/// Server addresses and the clock. Tests replace these; the app uses the default.
#[derive(Debug, Clone)]
pub struct Options {
    pub prices_url: String,
    pub names_url: String,
    /// The current time in Unix seconds.
    pub clock: fn() -> i64,
    pub refresh: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prices_url: "https://mifid.sparcero.com/api/1.0".into(),
            names_url: "https://mapper.sparcero.com/api/1.0".into(),
            clock: || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
            refresh: REFRESH,
        }
    }
}

pub struct Sparcero {
    shared: Arc<Shared>,
    live: Mutex<mpsc::Receiver<Event>>,
    /// Closing this channel stops the refresh thread.
    _running: mpsc::Sender<()>,
}

enum Event {
    Trade(String, Trade),
    Quote(Quote),
}

struct Shared {
    rest: Rest,
    clock: fn() -> i64,
    /// Every stock looked up so far, by symbol.
    listings: Mutex<HashMap<String, Listing>>,
    /// The matches of earlier searches.
    searches: Mutex<HashMap<String, Vec<Listing>>>,
    watched: Mutex<Vec<String>>,
    /// Today's candles of one minute. Open charts have been told about all of them.
    today: Mutex<HashMap<String, Minutes>>,
    problem: Mutex<Option<String>>,
}

#[derive(Debug, Clone)]
struct Listing {
    stock: Stock,
    isin: String,
    exchange: &'static Exchange,
}

struct Minutes {
    bars: Vec<Bar>,
    loaded: Instant,
}

impl Listing {
    fn pair(&self) -> String {
        format!("{}:{}", self.exchange.mic, self.isin)
    }

    /// Whether the company is from the country of this exchange.
    fn is_home(&self) -> bool {
        self.isin.starts_with(self.exchange.country)
    }

    /// The bars that belong to this listing, in the currency it is quoted in.
    fn pick(&self, series: &[Series]) -> Option<Series> {
        let find = |currency: &str| {
            series
                .iter()
                .find(|s| s.isin == self.isin && s.mic == self.exchange.mic && s.currency == currency)
        };
        if let Some(found) = find(&self.stock.currency) {
            return Some(found.clone());
        }
        if self.stock.currency != "GBX" {
            return None;
        }
        // London quotes this stock in pence, but Sparcero has its prices in pounds.
        let mut found = find("GBP")?.clone();
        let pence = |pounds: f64| (pounds * 1e6).round() / 1e4;
        for bar in &mut found.bars {
            for price in [&mut bar.open, &mut bar.high, &mut bar.low, &mut bar.close] {
                *price = pence(*price);
            }
        }
        Some(found)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The day of a time as 2026-12-23, in UTC.
fn day(time: i64) -> String {
    DateTime::from_timestamp(time, 0)
        .expect("timestamps are within the supported range")
        .format("%Y-%m-%d")
        .to_string()
}

/// Leaves out what happened before the open, and counts the closing auction to the last bar.
fn regular_hours(market: Market, bars: impl IntoIterator<Item = Bar>, seconds: i64) -> Vec<Bar> {
    let mut regular: Vec<Bar> = Vec::new();
    for mut bar in bars {
        let date = market.date_of(bar.time);
        if bar.time < market.open_of(date) {
            continue;
        }
        bar.time = bar.time.min(market.close_of(date) - seconds);
        match regular.last_mut() {
            Some(last) if last.time == bar.time => {
                last.high = last.high.max(bar.high);
                last.low = last.low.min(bar.low);
                last.close = bar.close;
                last.volume += bar.volume;
            }
            _ => regular.push(bar),
        }
    }
    regular
}

/// Daily candles are dated 0:00 UTC. The app dates them to the open.
fn daily(market: Market, bars: &[Bar]) -> Vec<Bar> {
    let open = |time| DateTime::from_timestamp(time, 0).map_or(time, |t| market.open_of(t.date_naive()));
    bars.iter().map(|b| Bar { time: open(b.time), ..*b }).collect()
}

/// "siemens ag" as "siemens", because names are written in many ways.
pub fn without_legal_form(query: &str) -> &str {
    const FORMS: [&str; 14] =
        ["ag", "se", "plc", "nv", "n.v.", "sa", "s.a.", "spa", "s.p.a.", "ab", "a/s", "asa", "oyj", "kgaa"];
    match query.rsplit_once(' ') {
        Some((name, form)) if FORMS.contains(&form) => name.trim_end(),
        _ => query,
    }
}

/// Large companies that match a search.
fn known_matches(query: &str) -> Vec<Stock> {
    KNOWN
        .iter()
        .filter_map(|(symbol, name)| {
            let (_, exchange) = exchanges::split(symbol)?;
            let stock = Stock {
                symbol: (*symbol).into(),
                name: (*name).into(),
                exchange: exchange.name.into(),
                currency: exchange.currency.into(),
            };
            quality(query, &stock).map(|_| stock)
        })
        .collect()
}

/// Trades that change a chart in the same way as the whole candle.
fn as_trades(bar: &Bar) -> [Trade; 4] {
    let trade = |price, size| Trade { time: bar.time, price, size };
    [trade(bar.open, bar.volume), trade(bar.high, 0.0), trade(bar.low, 0.0), trade(bar.close, 0.0)]
}

impl Shared {
    /// The listings of an instrument on the exchanges that the app knows.
    fn listings_of(isin: &str, instrument: &Instrument) -> Vec<Listing> {
        let mut found: Vec<Listing> = Vec::new();
        if !instrument.is_share() {
            return found;
        }
        for entry in &instrument.tickers {
            let Some(ticker) = entry.ticker.as_deref().filter(|t| !t.is_empty()) else { continue };
            let mic = entry.operating_mic.as_deref();
            let Some(exchange) = EXCHANGES.iter().find(|e| Some(e.mic) == mic) else { continue };
            // London's second listings of foreign shares, such as 0HKP, which hardly trade.
            if exchange.market == Market::London && ticker.starts_with('0') {
                continue;
            }
            let currency = entry.currency.as_deref().filter(|c| !c.is_empty()).map(rest::currency);
            let symbol = exchanges::symbol(ticker, exchange);
            let name = known(&symbol).map(|(_, name)| name).or(entry.name.as_deref()).or(instrument.name());
            let listing = Listing {
                stock: Stock {
                    // Exchanges fill names up with spaces.
                    name: name.unwrap_or(ticker).split_whitespace().collect::<Vec<_>>().join(" "),
                    symbol,
                    exchange: exchange.name.into(),
                    currency: currency.unwrap_or_else(|| exchange.currency.into()),
                },
                isin: isin.to_owned(),
                exchange,
            };
            // Some stocks trade in several currencies under one ticker. The usual one counts.
            match found.iter_mut().find(|l| l.stock.symbol == listing.stock.symbol) {
                Some(known) if listing.stock.currency == exchange.currency => *known = listing,
                Some(_) => {}
                None => found.push(listing),
            }
        }
        found
    }

    fn remember(&self, listings: &[Listing]) {
        lock(&self.listings).extend(listings.iter().map(|l| (l.stock.symbol.clone(), l.clone())));
    }

    /// Looks up a symbol such as `SIE.DE`.
    fn find(&self, symbol: &str) -> Result<Listing, FeedError> {
        if let Some(known) = lock(&self.listings).get(symbol) {
            return Ok(known.clone());
        }
        let unknown = || FeedError::UnknownSymbol(symbol.to_owned());
        let (ticker, exchange) = exchanges::split(symbol).ok_or_else(unknown)?;
        let mut isins = self.rest.isins_of_ticker(&ticker, Some(exchange.mic))?;
        if isins.is_empty() && exchange.market == Market::London {
            isins = self.rest.isins_of_ticker(&format!("{ticker}/"), Some(exchange.mic))?;
        }
        let found: Vec<_> = self
            .rest
            .instruments(&isins)?
            .iter()
            .flat_map(|(isin, instrument)| Self::listings_of(isin, instrument))
            .filter(|l| l.stock.symbol == symbol)
            .collect();
        // If several companies share the ticker, one from the exchange's country is meant.
        let listing = found.iter().find(|l| l.is_home()).or(found.first()).cloned().ok_or_else(unknown)?;
        self.remember(std::slice::from_ref(&listing));
        Ok(listing)
    }

    fn search(&self, query: &str) -> Result<Vec<Listing>, FeedError> {
        if let Some(known) = lock(&self.searches).get(query) {
            return Ok(known.clone());
        }
        // A symbol with its exchange, as in "SIE.DE", means only that one.
        if exchanges::split(query).is_some() {
            match self.find(&query.to_uppercase()) {
                Ok(listing) => return Ok(vec![listing]),
                Err(FeedError::UnknownSymbol(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let (by_ticker, by_name) = thread::scope(|scope| {
            let by_ticker = scope.spawn(|| self.rest.isins_of_ticker(&query.to_uppercase(), None));
            let by_name = self.rest.isins_of_name(query);
            (by_ticker.join().expect("looking up a ticker does not panic"), by_name)
        });
        let mut isins = by_ticker?;
        let more: Vec<_> = by_name?.into_iter().filter(|isin| !isins.contains(isin)).collect();
        isins.extend(more);
        let mut found: Vec<Listing> = Vec::new();
        for part in isins.chunks(MOST_ISINS) {
            for (isin, instrument) in &self.rest.instruments(part)? {
                found.extend(Self::listings_of(isin, instrument));
            }
        }
        let place = |l: &Listing| known(&l.stock.symbol).map_or(usize::MAX, |(place, _)| place);
        let order = |l: &Listing| EXCHANGES.iter().position(|e| e.mic == l.exchange.mic);
        // A company's own exchange comes before others that trade it too.
        let rank = |l: &Listing| {
            Some((quality(query, &l.stock)?, place(l), !l.is_home(), order(l), l.stock.symbol.clone()))
        };
        found.retain(|l| rank(l).is_some());
        found.sort_by_cached_key(rank);
        // Each company once. Its other listings are found by their own symbols.
        let mut seen = HashSet::new();
        found.retain(|l| seen.insert(l.isin.clone()));
        found.truncate(LIMIT);
        self.remember(&found);
        lock(&self.searches).insert(query.to_owned(), found.clone());
        Ok(found)
    }

    fn series(&self, listing: &Listing, interval: &str, period: &Period) -> Result<Vec<Bar>, FeedError> {
        let series = self.rest.candles(&[listing.pair()], interval, period)?;
        Ok(listing.pick(&series).map(|s| s.bars).unwrap_or_default())
    }

    /// Finished candles of one minute, from `series`.
    fn minutes(listing: &Listing, series: &[Series]) -> Vec<Bar> {
        let Some(series) = listing.pick(series) else { return Vec::new() };
        let finished = series.bars.len() - usize::from(series.unfinished && !series.bars.is_empty());
        regular_hours(listing.exchange.market, series.bars[..finished].iter().copied(), 60)
    }

    /// Today's candles of one minute, if they were loaded a moment ago.
    fn known_minutes(&self, listing: &Listing) -> Option<Vec<Bar>> {
        let market = listing.exchange.market;
        let today = market.date_of((self.clock)());
        let known = lock(&self.today);
        let minutes = known.get(&listing.stock.symbol)?;
        let current = minutes.loaded.elapsed() < FRESH
            && minutes.bars.last().is_none_or(|b| market.date_of(b.time) == today);
        current.then(|| minutes.bars.clone())
    }

    /// Loads today's candles of one minute for many stocks, by symbol.
    fn load_minutes(&self, listings: &[Listing]) -> Result<HashMap<String, Vec<Bar>>, FeedError> {
        let since = Period::Since(day((self.clock)()));
        let mut found = HashMap::new();
        for part in listings.chunks(MOST_PAIRS) {
            let pairs: Vec<_> = part.iter().map(Listing::pair).collect();
            let series = self.rest.candles(&pairs, "1m", &since)?;
            found.extend(part.iter().map(|l| (l.stock.symbol.clone(), Self::minutes(l, &series))));
        }
        Ok(found)
    }

    fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        let listings = self.known(symbols)?;
        let mut minutes = HashMap::new();
        let mut missing = Vec::new();
        for listing in &listings {
            match self.known_minutes(listing) {
                Some(known) => drop(minutes.insert(listing.stock.symbol.clone(), known)),
                None => missing.push(listing.clone()),
            }
        }
        minutes.extend(self.load_minutes(&missing)?);
        self.load_quotes(&listings, &minutes)
    }

    /// Today's candles of one minute, as far as all open charts know them.
    fn today(&self, listing: &Listing) -> Result<Vec<Bar>, FeedError> {
        let symbol = &listing.stock.symbol;
        if let Some(known) = self.known_minutes(listing) {
            return Ok(known);
        }
        let since = Period::Since(day((self.clock)()));
        let bars = Self::minutes(listing, &self.rest.candles(&[listing.pair()], "1m", &since)?);
        let minutes = Minutes { bars: bars.clone(), loaded: Instant::now() };
        lock(&self.today).insert(symbol.clone(), minutes);
        Ok(bars)
    }

    fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError> {
        let listing = self.find(symbol)?;
        let market = listing.exchange.market;
        let now = (self.clock)();
        let start_of_today = market.open_of(market.date_of(now));
        let recent = self.today(&listing)?;
        let since = |days: i64| Period::Since(day(now - days * DAY));
        let mut bars = match timeframe {
            Timeframe::OneMinute | Timeframe::TwoMinutes => {
                regular_hours(market, self.series(&listing, "1m", &since(7))?, 60)
            }
            Timeframe::FiveMinutes => regular_hours(market, self.series(&listing, "5m", &since(60))?, 300),
            Timeframe::FifteenMinutes => {
                regular_hours(market, self.series(&listing, "15m", &since(60))?, 900)
            }
            Timeframe::Hour => regular_hours(market, self.series(&listing, "15m", &since(180))?, 900),
            Timeframe::Day | Timeframe::Week => {
                daily(market, &self.series(&listing, "1d", &Period::Everything)?)
            }
        };
        // Today's bars are made of minutes instead, so that live updates continue from them.
        bars.retain(|b| b.time < start_of_today);
        bars.extend(recent);
        if bars.is_empty() { Err(FeedError::NoPrices(symbol.to_owned())) } else { Ok(bars) }
    }

    /// The last price and the close of the trading day before.
    ///
    /// The last price is the one that charts show, from today's `minutes`. The candle of the day would
    /// be up to a minute ahead of them.
    fn load_quotes(
        &self,
        listings: &[Listing],
        minutes: &HashMap<String, Vec<Bar>>,
    ) -> Result<Vec<Quote>, FeedError> {
        let mut quotes = Vec::new();
        for part in listings.chunks(MOST_PAIRS) {
            let pairs: Vec<_> = part.iter().map(Listing::pair).collect();
            // Two weeks always include two trading days, even around holidays.
            let series = self.rest.candles(&pairs, "1d", &Period::Range("2w"))?;
            quotes.extend(part.iter().filter_map(|listing| {
                let symbol = listing.stock.symbol.clone();
                let market = listing.exchange.market;
                let mut days = daily(market, &listing.pick(&series)?.bars);
                let decimals = decimals(market, &days);
                let newest = minutes.get(&symbol).and_then(|m| Some((m.first()?, m.last()?)));
                if let Some((first, last)) = newest {
                    let date = market.date_of(last.time);
                    days.retain(|day| market.date_of(day.time) < date);
                    days.push(Bar { open: first.open, ..*last });
                }
                let last = days.last()?;
                let previous_close = days.len().checked_sub(2).map_or(last.open, |i| days[i].close);
                Some(Quote { symbol, price: last.close, previous_close, decimals })
            }));
        }
        Ok(quotes)
    }

    /// Finds the listings of symbols, leaving out those that cannot be found.
    fn known(&self, symbols: &[String]) -> Result<Vec<Listing>, FeedError> {
        let mut found = Vec::new();
        for symbol in symbols {
            match self.find(symbol) {
                Ok(listing) => found.push(listing),
                Err(FeedError::UnknownSymbol(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }

    fn is_trading(&self, market: Market) -> bool {
        let now = (self.clock)();
        let date = market.date_of(now);
        (market.open_of(date)..market.close_of(date) + AFTER_CLOSE).contains(&now)
    }

    fn keep_fresh(&self, send: &mpsc::Sender<Event>, stop: &mpsc::Receiver<()>, refresh: Duration) {
        while stop.recv_timeout(refresh) == Err(mpsc::RecvTimeoutError::Timeout) {
            // A failed request is simply tried again in the next round.
            let problem = self.refresh(send).err().map(|e| format!("European prices have stopped. {e}"));
            *lock(&self.problem) = problem;
        }
    }

    fn refresh(&self, send: &mpsc::Sender<Event>) -> Result<(), FeedError> {
        let watched = lock(&self.watched).clone();
        let mut listings = self.known(&watched)?;
        listings.retain(|l| self.is_trading(l.exchange.market));
        let mut minutes = self.load_minutes(&listings)?;
        let quotes = self.load_quotes(&listings, &minutes);
        for listing in &listings {
            if let Some(bars) = minutes.remove(&listing.stock.symbol) {
                self.add_minutes(listing, bars, send);
            }
        }
        for quote in quotes? {
            let _ = send.send(Event::Quote(quote));
        }
        Ok(())
    }

    /// Passes on the minutes that open charts do not know yet.
    fn add_minutes(&self, listing: &Listing, bars: Vec<Bar>, send: &mpsc::Sender<Event>) {
        let symbol = &listing.stock.symbol;
        let mut today = lock(&self.today);
        // Without an entry no chart was opened, so nobody needs to be told.
        let Some(known) = today.get_mut(symbol) else { return };
        let last = known.bars.last().map_or(0, |b| b.time);
        for bar in bars.iter().filter(|b| b.time > last) {
            for trade in as_trades(bar) {
                let _ = send.send(Event::Trade(symbol.clone(), trade));
            }
        }
        // Charts still show the closing auction as part of the last minute they were given.
        *known = Minutes { bars, loaded: Instant::now() };
    }
}

impl Sparcero {
    /// Checks the key and starts to follow prices.
    pub fn connect(key: &str, options: Options) -> Result<Self, FeedError> {
        let rest = Rest::new(key, &options);
        rest.check()?;
        let shared = Arc::new(Shared {
            rest,
            clock: options.clock,
            listings: Mutex::default(),
            searches: Mutex::default(),
            watched: Mutex::default(),
            today: Mutex::default(),
            problem: Mutex::default(),
        });
        let (send, live) = mpsc::channel();
        let (running, stop) = mpsc::channel();
        thread::spawn({
            let shared = Arc::clone(&shared);
            move || shared.keep_fresh(&send, &stop, options.refresh)
        });
        Ok(Self { shared, live: Mutex::new(live), _running: running })
    }

    /// Whether a symbol has the form of a European one, such as `SIE.DE`.
    pub fn covers(symbol: &str) -> bool {
        exchanges::split(symbol).is_some()
    }

    pub fn market(symbol: &str) -> Market {
        exchanges::split(symbol).map_or(Market::Frankfurt, |(_, exchange)| exchange.market)
    }

    /// Until when prices are complete.
    pub fn now(&self) -> i64 {
        (self.shared.clock)() - DELAY
    }

    pub fn search(&self, query: &str) -> Result<Vec<Stock>, FeedError> {
        let query = without_legal_form(&query.trim().to_lowercase()).to_owned();
        // One letter matches far too much to be worth asking.
        if query.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let mut stocks = known_matches(&query);
        match self.shared.search(&query) {
            Ok(found) => {
                for Listing { stock, .. } in found {
                    if stocks.iter().all(|s| s.symbol != stock.symbol) {
                        stocks.push(stock);
                    }
                }
            }
            Err(error) if stocks.is_empty() => return Err(error),
            Err(_) => {}
        }
        // Keeps large companies before others that match equally well.
        stocks.sort_by_key(|stock| quality(&query, stock));
        stocks.truncate(LIMIT);
        Ok(stocks)
    }

    pub fn describe(&self, symbols: &[String]) -> Vec<Stock> {
        symbols.iter().filter_map(|s| self.shared.find(s).ok()).map(|l| l.stock).collect()
    }

    pub fn history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Bar>, FeedError> {
        self.shared.history(symbol, timeframe)
    }

    pub fn quotes(&self, symbols: &[String]) -> Result<Vec<Quote>, FeedError> {
        self.shared.quotes(symbols)
    }

    pub fn watch(&self, symbols: Vec<String>) {
        *lock(&self.shared.watched) = symbols;
    }

    pub fn poll(&self) -> Changes {
        let mut changes = Changes::default();
        for event in lock(&self.live).try_iter() {
            match event {
                Event::Trade(symbol, trade) => changes.trades.push((symbol, trade)),
                Event::Quote(quote) => changes.quotes.push(quote),
            }
        }
        changes
    }

    pub fn problem(&self) -> Option<String> {
        lock(&self.shared.problem).clone()
    }
}
