//! Connects the engine to the window: answers its requests and streams price changes to it.
//!
//! Commands marked `async` may wait for the network. They run on their own threads and never
//! hold the lock while waiting, so live prices keep moving.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use stock_view_engine::{
    Alpaca, AlpacaOptions, Bar, Chart, ChartTail, Credentials, Feed, FeedError, FeedInfo, Level, Measure,
    Method, MethodInfo, MethodResult, Quote, Range, SampleFeed, Sparcero, SparceroOptions, Stock, Timeframe,
    TrendLine, WithEurope, refine,
};
use tauri::{State, ipc::Channel};

use crate::keys;

/// How often price changes are sent to the window. Faster than the eye can follow.
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// How many charts the window can show side by side.
const CHARTS: usize = 4;

struct OpenChart {
    id: u64,
    symbol: String,
    /// What indicators, methods and measurements are calculated from.
    chart: Chart,
    /// Shorter candles for the same prices, if the window has room to show them.
    finer: Option<Chart>,
}

struct Inner {
    feed: Arc<dyn Feed>,
    /// The same source without European stocks, to add or remove them.
    base: Arc<dyn Feed>,
    /// The open charts. The window decides where each slot is shown.
    open: [Option<OpenChart>; CHARTS],
    /// The newest request for each slot. Older ones that finish later are ignored.
    newest: [u64; CHARTS],
    charts_requested: u64,
    /// Only the newest subscriber gets updates, so reloading the window leaves no old stream behind.
    subscription: u64,
    /// The last problem sent to the window, to report only changes.
    problem: Option<String>,
}

pub struct Market(Arc<Mutex<Inner>>);

/// The price source in use, after starting or switching.
#[derive(Clone, Serialize)]
pub struct Source {
    #[serde(flatten)]
    info: FeedInfo,
    /// Something the user should know, although the source works.
    warning: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct ChartReply {
    id: u64,
    /// The time zone of the exchange.
    zone: &'static str,
    /// How many decimals the prices need.
    decimals: u8,
    /// Where the range that was asked for starts.
    shown_from: Option<i64>,
    #[serde(flatten)]
    chart: Chart,
    /// The candles to show in place of the chart's own.
    finer: Option<Candles>,
}

#[derive(Clone, Serialize)]
pub struct Candles {
    timeframe: Timeframe,
    bars: Vec<Bar>,
}

/// Everything that changed since the last update.
#[derive(Clone, Serialize)]
pub struct Update {
    quotes: Vec<Quote>,
    charts: Vec<TailUpdate>,
    /// Why live prices are not arriving, or nothing if all is well.
    problem: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct TailUpdate {
    slot: usize,
    /// Matches `ChartReply::id`, so the window can skip updates for a chart it has left.
    id: u64,
    #[serde(flatten)]
    tail: ChartTail,
    /// The newest of the finer candles.
    finer: Option<Bar>,
}

pub fn sample() -> Arc<dyn Feed> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    Arc::new(SampleFeed::new(now))
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Market {
    pub fn new(feed: Arc<dyn Feed>) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            base: Arc::clone(&feed),
            feed,
            open: Default::default(),
            newest: [0; CHARTS],
            charts_requested: 0,
            subscription: 0,
            problem: None,
        })))
    }

    fn feed(&self) -> Arc<dyn Feed> {
        Arc::clone(&lock(&self.0).feed)
    }

    fn source(&self, warning: Option<String>) -> Source {
        Source { info: self.feed().info(), warning }
    }

    /// Switches to another source, with European stocks if `europe` is given.
    fn switch_to(&self, base: Arc<dyn Feed>, europe: Option<Sparcero>) {
        let feed = match europe {
            Some(europe) => Arc::new(WithEurope::new(Arc::clone(&base), europe)),
            None => Arc::clone(&base),
        };
        let old = {
            let mut inner = lock(&self.0);
            inner.open = Default::default();
            // Charts still loading from the old source must not appear any more.
            inner.newest = [0; CHARTS];
            (std::mem::replace(&mut inner.feed, feed), std::mem::replace(&mut inner.base, base))
        };
        drop(old);
    }

    fn open(
        &self,
        slot: usize,
        symbol: String,
        timeframe: Timeframe,
        candles: Timeframe,
        range: Range,
    ) -> Result<ChartReply, String> {
        if slot >= CHARTS {
            return Err(format!("There is only room for {CHARTS} charts."));
        }
        let (id, feed) = {
            let mut inner = lock(&self.0);
            inner.charts_requested += 1;
            inner.newest[slot] = inner.charts_requested;
            (inner.charts_requested, Arc::clone(&inner.feed))
        };
        let market = feed.market(&symbol);
        let load = |timeframe| Ok(Chart::new(market, timeframe, &feed.history(&symbol, timeframe)?));
        let (chart, finer) = thread::scope(|scope| {
            let finer = (candles != timeframe).then(|| scope.spawn(|| load(candles)));
            // Without finer candles, the chart's own ones are shown.
            let finer = |chart| (chart, finer.and_then(|f| f.join().ok()?.ok()));
            load(timeframe).map(finer)
        })
        .map_err(|e: FeedError| e.to_string())?;
        let shown = finer
            .as_ref()
            .map(|finer| Candles { timeframe: candles, bars: refine(chart.bars(), finer.bars()) });
        let mut inner = lock(&self.0);
        if inner.newest[slot] == id {
            inner.open[slot] = Some(OpenChart { id, symbol, chart: chart.clone(), finer });
        }
        Ok(ChartReply {
            id,
            zone: market.zone_name(),
            decimals: chart.decimals(),
            shown_from: range.start(market, timeframe, chart.bars()),
            chart,
            finer: shown,
        })
    }

    /// Runs `work` on an open chart with the market's time, unless another one took its slot.
    fn with_chart<T>(&self, id: u64, work: impl FnOnce(&Chart, i64) -> T) -> Option<T> {
        let (chart, now) = {
            let inner = lock(&self.0);
            let open = inner.open.iter().flatten().find(|open| open.id == id)?;
            (open.chart.clone(), inner.feed.now(&open.symbol))
        };
        Some(work(&chart, now))
    }
}

impl Inner {
    fn update(&mut self) -> Option<Update> {
        let changes = self.feed.poll();
        let mut charts = Vec::new();
        for (slot, open) in self.open.iter_mut().enumerate() {
            let Some(open) = open else { continue };
            let mut changed = false;
            for (_, trade) in changes.trades.iter().filter(|(symbol, _)| *symbol == open.symbol) {
                open.chart.apply(trade);
                if let Some(finer) = &mut open.finer {
                    finer.apply(trade);
                }
                changed = true;
            }
            if let Some(tail) = open.chart.tail().filter(|_| changed) {
                let finer = open.finer.as_ref().and_then(|f| f.bars().last().copied());
                charts.push(TailUpdate { slot, id: open.id, tail, finer });
            }
        }
        let problem = self.feed.problem();
        if changes.quotes.is_empty() && charts.is_empty() && problem == self.problem {
            return None;
        }
        self.problem.clone_from(&problem);
        Some(Update { quotes: changes.quotes, charts, problem })
    }
}

fn alpaca_options() -> AlpacaOptions {
    #[allow(unused_mut)]
    let mut options = AlpacaOptions::default();
    // Lets a development build use a stand-in server. Left out of released apps, where it
    // could be misused to send the keys elsewhere.
    #[cfg(debug_assertions)]
    if let Ok(host) = std::env::var("STOCK_VIEW_TEST_SERVER") {
        options.trading_url = format!("http://{host}");
        options.data_url = format!("http://{host}");
        options.stream_url = format!("ws://{host}/stream");
    }
    options
}

fn sparcero_options() -> SparceroOptions {
    #[allow(unused_mut)]
    let mut options = SparceroOptions::default();
    #[cfg(debug_assertions)]
    if let Ok(host) = std::env::var("STOCK_VIEW_TEST_SERVER") {
        options.prices_url = format!("http://{host}/prices");
        options.names_url = format!("http://{host}/names");
    }
    options
}

/// Connects with the saved keys, if there are any. Fails if that does not work, and then the
/// sample data stays in use.
#[tauri::command(async)]
pub fn start(market: State<'_, Market>) -> Result<Source, String> {
    // Reloading the window asks again, although the connection is still there.
    if market.feed().info().id == "alpaca" {
        return Ok(market.source(None));
    }
    // Without a password store there are no saved keys, which is the same as a first start.
    if let Ok(Some(credentials)) = keys::load() {
        let feed = Alpaca::connect(credentials, alpaca_options()).map_err(|e| e.to_string())?;
        let (europe, warning) = saved_europe();
        market.switch_to(Arc::new(feed), europe);
        return Ok(market.source(warning));
    }
    Ok(market.source(None))
}

#[tauri::command(async)]
pub fn connect_alpaca(market: State<'_, Market>, key_id: &str, secret: &str) -> Result<Source, String> {
    let credentials = Credentials { key_id: key_id.trim().to_owned(), secret: secret.trim().to_owned() };
    let feed = Alpaca::connect(credentials.clone(), alpaca_options()).map_err(|e| e.to_string())?;
    let unsaved = keys::save(&credentials).err().map(|reason| {
        format!("Your keys could not be saved, so you will need to enter them again next time. {reason}")
    });
    let (europe, warning) = saved_europe();
    let warning = unsaved.or(warning);
    market.switch_to(Arc::new(feed), europe);
    Ok(market.source(warning))
}

/// Forgets the keys and goes back to sample data.
#[tauri::command(async)]
pub fn disconnect_alpaca(market: State<'_, Market>) -> Source {
    let warning = keys::delete()
        .err()
        .map(|reason| format!("Your keys could not be removed from the password store. {reason}"));
    market.switch_to(sample(), None);
    market.source(warning)
}

/// European stocks, if a key for them is saved. The rest works without them.
fn saved_europe() -> (Option<Sparcero>, Option<String>) {
    let Ok(Some(key)) = keys::load_europe() else { return (None, None) };
    match Sparcero::connect(&key, sparcero_options()) {
        Ok(europe) => (Some(europe), None),
        Err(error) => {
            (None, Some(format!("European stocks are missing. {error} Restart the app to try again.")))
        }
    }
}

/// Adds European stocks to the US ones.
#[tauri::command(async)]
pub fn connect_europe(market: State<'_, Market>, key: &str) -> Result<Source, String> {
    let key = key.trim();
    let base = Arc::clone(&lock(&market.0).base);
    if base.info().id != "alpaca" {
        return Err("Connect Alpaca first.".into());
    }
    let europe = Sparcero::connect(key, sparcero_options()).map_err(|e| e.to_string())?;
    let warning = keys::save_europe(key).err().map(|reason| {
        format!("Your key could not be saved, so you will need to enter it again next time. {reason}")
    });
    market.switch_to(base, Some(europe));
    Ok(market.source(warning))
}

/// Forgets the key and goes back to US stocks only.
#[tauri::command(async)]
pub fn disconnect_europe(market: State<'_, Market>) -> Source {
    let warning = keys::delete_europe()
        .err()
        .map(|reason| format!("Your key could not be removed from the password store. {reason}"));
    let base = Arc::clone(&lock(&market.0).base);
    market.switch_to(base, None);
    market.source(warning)
}

#[tauri::command(async)]
pub fn search(market: State<'_, Market>, query: &str) -> Result<Vec<Stock>, String> {
    market.feed().search(query).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn describe(market: State<'_, Market>, symbols: Vec<String>) -> Vec<Stock> {
    market.feed().describe(&symbols)
}

#[tauri::command(async)]
pub fn quotes(market: State<'_, Market>, symbols: Vec<String>) -> Result<Vec<Quote>, String> {
    market.feed().quotes(&symbols).map_err(|e| e.to_string())
}

/// Chooses the stocks to stream, most important first.
#[tauri::command]
pub fn watch(market: State<'_, Market>, symbols: Vec<String>) {
    market.feed().watch(&symbols);
}

/// Opens a chart, calculated from bars of `timeframe` and shown with `candles`, in one of the places that the window can show side by side.
#[tauri::command(async)]
pub fn open_chart(
    market: State<'_, Market>,
    slot: usize,
    symbol: String,
    timeframe: Timeframe,
    candles: Timeframe,
    range: Range,
) -> Result<ChartReply, String> {
    market.open(slot, symbol, timeframe, candles, range)
}

#[tauri::command]
pub fn find_levels(market: State<'_, Market>, chart: u64) -> Option<Vec<Level>> {
    market.with_chart(chart, |chart, _| stock_view_engine::find_levels(chart.bars(), chart.decimals()))
}

#[tauri::command]
pub fn find_trend_lines(market: State<'_, Market>, chart: u64) -> Option<Vec<TrendLine>> {
    market.with_chart(chart, |chart, _| stock_view_engine::find_trend_lines(chart.bars(), chart.decimals()))
}

/// What the price did between two times. Also nothing if there are no bars between them.
#[tauri::command]
pub fn measure(market: State<'_, Market>, chart: u64, from: i64, to: i64) -> Option<Measure> {
    market.with_chart(chart, |chart, _| stock_view_engine::measure(chart.bars(), from, to))?
}

/// The trading methods that can be shown on a chart.
#[tauri::command]
pub fn methods() -> Vec<MethodInfo> {
    Method::ALL.map(Method::info).into()
}

#[tauri::command(async)]
pub fn apply_method(market: State<'_, Market>, chart: u64, method: Method) -> Option<MethodResult> {
    market.with_chart(chart, |chart, now| method.apply(chart, now))?
}

/// Streams price changes until the window closes or subscribes again.
#[tauri::command]
pub fn subscribe(market: State<'_, Market>, updates: Channel<Update>) {
    let inner = Arc::clone(&market.0);
    let mine = {
        let mut inner = lock(&inner);
        inner.subscription += 1;
        inner.problem = None;
        inner.subscription
    };
    thread::spawn(move || {
        loop {
            thread::sleep(UPDATE_INTERVAL);
            let update = {
                let mut inner = lock(&inner);
                if inner.subscription != mine {
                    return;
                }
                inner.update()
            };
            if let Some(update) = update
                && updates.send(update).is_err()
            {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn market() -> Market {
        Market::new(Arc::new(SampleFeed::new(1_798_372_800)))
    }

    #[test]
    fn updates_only_carry_open_charts() {
        let market = market();
        assert!(market.open(0, "NOPE".into(), Timeframe::Day, Timeframe::Day, Range::Day).is_err());
        market.open(0, "HALO".into(), Timeframe::Day, Timeframe::Day, Range::Day).unwrap();
        let reply = market
            .open(0, "NRDV".into(), Timeframe::FiveMinutes, Timeframe::FiveMinutes, Range::Day)
            .unwrap();
        let mut seen = 0;
        while seen < 3 {
            thread::sleep(Duration::from_millis(5));
            let Some(update) = lock(&market.0).update() else { continue };
            for tail in update.charts {
                assert_eq!(tail.id, reply.id);
                let quote = update.quotes.iter().find(|q| q.symbol == "NRDV").unwrap();
                assert_eq!(quote.price, tail.tail.bar.close);
                seen += 1;
            }
        }
    }

    #[test]
    fn four_charts_are_live_at_once() {
        let market = market();
        let open = |slot, symbol: &str, timeframe| {
            market.open(slot, symbol.into(), timeframe, timeframe, Range::Day).unwrap().id
        };
        let first = open(0, "NRDV", Timeframe::FiveMinutes);
        open(1, "HALO", Timeframe::FiveMinutes);
        open(2, "KEST", Timeframe::Day);
        // The same stock twice, with different candles.
        open(3, "NRDV", Timeframe::OneMinute);
        let halo = open(1, "HALO", Timeframe::Day);
        let mut seen = [0; CHARTS];
        while seen.contains(&0) {
            thread::sleep(Duration::from_millis(5));
            let Some(update) = lock(&market.0).update() else { continue };
            for tail in update.charts {
                assert!(tail.slot != 1 || tail.id == halo);
                seen[tail.slot] += 1;
            }
        }
        assert!(market.with_chart(first, |_, _| ()).is_some());
        assert!(market.open(CHARTS, "NRDV".into(), Timeframe::Day, Timeframe::Day, Range::Day).is_err());
    }

    #[test]
    fn finer_candles_change_nothing_but_the_picture() {
        let market = market();
        let five = Timeframe::FiveMinutes;
        let plain = market.open(0, "NRDV".into(), five, five, Range::FourHours).unwrap();
        let reply = market.open(1, "NRDV".into(), five, Timeframe::OneMinute, Range::FourHours).unwrap();
        assert_eq!(plain.shown_from, reply.shown_from);
        let method =
            |id| market.with_chart(id, |chart, now| Method::Vwap.apply(chart, now)).unwrap().unwrap();
        assert_eq!(method(plain.id), method(reply.id));

        let shown = |bars: &[Bar]| bars.iter().filter(|b| Some(b.time) >= reply.shown_from).count();
        assert_eq!((shown(plain.chart.bars()), shown(&reply.finer.unwrap().bars)), (48, 240));
        loop {
            thread::sleep(Duration::from_millis(5));
            let Some(update) = lock(&market.0).update() else { continue };
            if let Some(tail) = update.charts.iter().find(|t| t.slot == 1) {
                let finer = tail.finer.unwrap();
                assert_eq!(finer.close, tail.tail.bar.close);
                assert!((0..300).contains(&(finer.time - tail.tail.bar.time)));
                break;
            }
        }
    }

    #[test]
    fn every_method_works_on_its_timeframes() {
        let market = market();
        for method in Method::ALL {
            for &timeframe in method.info().timeframes {
                let id = market.open(0, "NRDV".into(), timeframe, timeframe, Range::Day).unwrap().id;
                let result = market.with_chart(id, |chart, now| method.apply(chart, now)).unwrap().unwrap();
                assert!(!result.lines.is_empty() && result.summary.closed > 0, "{method:?} on {timeframe:?}");
                assert!(market.with_chart(id - 1, |_, _| ()).is_none());
            }
        }
        let week = market.open(0, "NRDV".into(), Timeframe::Week, Timeframe::Week, Range::Day).unwrap().id;
        assert_eq!(market.with_chart(week, |chart, now| Method::Vwap.apply(chart, now)), Some(None));
    }

    #[test]
    fn switching_the_source_closes_the_chart() {
        let market = market();
        market.open(0, "NRDV".into(), Timeframe::Day, Timeframe::Day, Range::Day).unwrap();
        market.switch_to(sample(), None);
        assert!(lock(&market.0).open.iter().all(Option::is_none));
    }
}
