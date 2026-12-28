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
    Alpaca, AlpacaOptions, Chart, ChartTail, Credentials, Feed, FeedInfo, Level, Measure, Method, MethodInfo,
    MethodResult, Quote, Range, SampleFeed, Stock, Timeframe, TrendLine,
};
use tauri::{State, ipc::Channel};

use crate::keys;

/// How often price changes are sent to the window. Faster than the eye can follow.
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

struct OpenChart {
    id: u64,
    symbol: String,
    chart: Chart,
}

struct Inner {
    feed: Arc<dyn Feed>,
    open: Option<OpenChart>,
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
    /// Where the range that was asked for starts.
    shown_from: Option<i64>,
    #[serde(flatten)]
    chart: Chart,
}

/// Everything that changed since the last update.
#[derive(Clone, Serialize)]
pub struct Update {
    quotes: Vec<Quote>,
    chart: Option<TailUpdate>,
    /// Why live prices are not arriving, or nothing if all is well.
    problem: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct TailUpdate {
    /// Matches `ChartReply::id`, so the window can skip updates for a chart it has left.
    id: u64,
    #[serde(flatten)]
    tail: ChartTail,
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
            feed,
            open: None,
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

    fn switch_to(&self, feed: Arc<dyn Feed>) {
        let old = {
            let mut inner = lock(&self.0);
            inner.open = None;
            // Charts still loading from the old source must not appear any more.
            inner.charts_requested += 1;
            std::mem::replace(&mut inner.feed, feed)
        };
        drop(old);
    }

    fn open(&self, symbol: String, timeframe: Timeframe, range: Range) -> Result<ChartReply, String> {
        let (id, feed) = {
            let mut inner = lock(&self.0);
            inner.charts_requested += 1;
            (inner.charts_requested, Arc::clone(&inner.feed))
        };
        let bars = feed.history(&symbol, timeframe).map_err(|e| e.to_string())?;
        let chart = Chart::new(timeframe, &bars);
        let mut inner = lock(&self.0);
        if inner.charts_requested == id {
            inner.open = Some(OpenChart { id, symbol, chart: chart.clone() });
        }
        Ok(ChartReply { id, shown_from: range.start(timeframe, chart.bars()), chart })
    }

    /// Runs `work` on the open chart with the market's time, unless another one was opened since.
    fn with_chart<T>(&self, id: u64, work: impl FnOnce(&Chart, i64) -> T) -> Option<T> {
        let (chart, now) = {
            let inner = lock(&self.0);
            let open = inner.open.as_ref().filter(|open| open.id == id)?;
            (open.chart.clone(), inner.feed.now())
        };
        Some(work(&chart, now))
    }
}

impl Inner {
    fn update(&mut self) -> Option<Update> {
        let changes = self.feed.poll();
        let mut chart = None;
        if let Some(open) = &mut self.open {
            for (_, trade) in changes.trades.iter().filter(|(symbol, _)| *symbol == open.symbol) {
                open.chart.apply(trade);
                chart = open.chart.tail().map(|tail| TailUpdate { id: open.id, tail });
            }
        }
        let problem = self.feed.problem();
        if changes.quotes.is_empty() && chart.is_none() && problem == self.problem {
            return None;
        }
        self.problem.clone_from(&problem);
        Some(Update { quotes: changes.quotes, chart, problem })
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
        market.switch_to(Arc::new(feed));
    }
    Ok(market.source(None))
}

#[tauri::command(async)]
pub fn connect_alpaca(market: State<'_, Market>, key_id: &str, secret: &str) -> Result<Source, String> {
    let credentials = Credentials { key_id: key_id.trim().to_owned(), secret: secret.trim().to_owned() };
    let feed = Alpaca::connect(credentials.clone(), alpaca_options()).map_err(|e| e.to_string())?;
    let warning = keys::save(&credentials).err().map(|reason| {
        format!("Your keys could not be saved, so you will need to enter them again next time. {reason}")
    });
    market.switch_to(Arc::new(feed));
    Ok(market.source(warning))
}

/// Forgets the keys and goes back to sample data.
#[tauri::command(async)]
pub fn disconnect_alpaca(market: State<'_, Market>) -> Source {
    let warning = keys::delete()
        .err()
        .map(|reason| format!("Your keys could not be removed from the password store. {reason}"));
    market.switch_to(sample());
    market.source(warning)
}

#[tauri::command(async)]
pub fn search(market: State<'_, Market>, query: &str) -> Result<Vec<Stock>, String> {
    market.feed().search(query).map_err(|e| e.to_string())
}

#[tauri::command]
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

#[tauri::command(async)]
pub fn open_chart(
    market: State<'_, Market>,
    symbol: String,
    timeframe: Timeframe,
    range: Range,
) -> Result<ChartReply, String> {
    market.open(symbol, timeframe, range)
}

#[tauri::command]
pub fn find_levels(market: State<'_, Market>, chart: u64) -> Option<Vec<Level>> {
    market.with_chart(chart, |chart, _| stock_view_engine::find_levels(chart.bars()))
}

#[tauri::command]
pub fn find_trend_lines(market: State<'_, Market>, chart: u64) -> Option<Vec<TrendLine>> {
    market.with_chart(chart, |chart, _| stock_view_engine::find_trend_lines(chart.bars()))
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
    fn updates_only_carry_the_open_chart() {
        let market = market();
        assert!(market.open("NOPE".into(), Timeframe::Day, Range::Day).is_err());
        market.open("HALO".into(), Timeframe::Day, Range::Day).unwrap();
        let reply = market.open("NRDV".into(), Timeframe::FiveMinutes, Range::Day).unwrap();
        let mut seen = 0;
        while seen < 3 {
            thread::sleep(Duration::from_millis(5));
            let Some(update) = lock(&market.0).update() else { continue };
            if let Some(tail) = update.chart {
                assert_eq!(tail.id, reply.id);
                let quote = update.quotes.iter().find(|q| q.symbol == "NRDV").unwrap();
                assert_eq!(quote.price, tail.tail.bar.close);
                seen += 1;
            }
        }
    }

    #[test]
    fn every_method_works_on_its_timeframes() {
        let market = market();
        for method in Method::ALL {
            for &timeframe in method.info().timeframes {
                let id = market.open("NRDV".into(), timeframe, Range::Day).unwrap().id;
                let result = market.with_chart(id, |chart, now| method.apply(chart, now)).unwrap().unwrap();
                assert!(!result.lines.is_empty() && result.summary.closed > 0, "{method:?} on {timeframe:?}");
                assert!(market.with_chart(id - 1, |_, _| ()).is_none());
            }
        }
        let week = market.open("NRDV".into(), Timeframe::Week, Range::Day).unwrap().id;
        assert_eq!(market.with_chart(week, |chart, now| Method::Vwap.apply(chart, now)), Some(None));
    }

    #[test]
    fn switching_the_source_closes_the_chart() {
        let market = market();
        market.open("NRDV".into(), Timeframe::Day, Range::Day).unwrap();
        market.switch_to(sample());
        assert!(lock(&market.0).open.is_none());
    }
}
