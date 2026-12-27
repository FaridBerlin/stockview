//! Connects the engine to the window: answers its requests and streams price changes to it.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use serde::Serialize;
use stock_view_engine::{Chart, ChartTail, Feed, Quote, Stock, Timeframe};
use tauri::{State, ipc::Channel};

/// How often price changes are sent to the window. Faster than the eye can follow.
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

struct OpenChart {
    id: u64,
    symbol: String,
    chart: Chart,
}

struct Inner {
    feed: Box<dyn Feed>,
    open: Option<OpenChart>,
    charts_opened: u64,
    /// Only the newest subscriber gets updates, so reloading the window leaves no old stream behind.
    subscription: u64,
}

pub struct Market(Arc<Mutex<Inner>>);

#[derive(Clone, Serialize)]
pub struct ChartReply {
    id: u64,
    #[serde(flatten)]
    chart: Chart,
}

/// Everything that changed since the last update.
#[derive(Clone, Serialize)]
pub struct Update {
    quotes: Vec<Quote>,
    chart: Option<TailUpdate>,
}

#[derive(Clone, Serialize)]
pub struct TailUpdate {
    /// Matches `ChartReply::id`, so the window can skip updates for a chart it has left.
    id: u64,
    #[serde(flatten)]
    tail: ChartTail,
}

impl Market {
    pub fn new(feed: Box<dyn Feed>) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            feed,
            open: None,
            charts_opened: 0,
            subscription: 0,
        })))
    }
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    fn open(&mut self, symbol: String, timeframe: Timeframe) -> Result<ChartReply, String> {
        let bars = self
            .feed
            .history(&symbol, timeframe)
            .map_err(|e| e.to_string())?;
        let chart = Chart::new(timeframe, &bars);
        self.charts_opened += 1;
        let id = self.charts_opened;
        self.open = Some(OpenChart {
            id,
            symbol,
            chart: chart.clone(),
        });
        Ok(ChartReply { id, chart })
    }

    fn update(&mut self) -> Option<Update> {
        let trades = self.feed.poll();
        if trades.is_empty() {
            return None;
        }
        let mut chart = None;
        if let Some(open) = &mut self.open {
            for (_, trade) in trades.iter().filter(|(symbol, _)| *symbol == open.symbol) {
                open.chart.apply(trade);
                chart = open
                    .chart
                    .tail()
                    .map(|tail| TailUpdate { id: open.id, tail });
            }
        }
        let changed: HashSet<_> = trades.into_iter().map(|(symbol, _)| symbol).collect();
        let quotes = changed
            .iter()
            .filter_map(|s| self.feed.quote(s).ok())
            .collect();
        Some(Update { quotes, chart })
    }
}

#[tauri::command]
pub fn feed_label(market: State<'_, Market>) -> String {
    lock(&market.0).feed.label().to_owned()
}

#[tauri::command]
pub fn search(market: State<'_, Market>, query: &str) -> Vec<Stock> {
    lock(&market.0).feed.search(query)
}

/// Quotes for the symbols that have one. Unknown symbols are left out.
#[tauri::command]
pub fn quotes(market: State<'_, Market>, symbols: Vec<String>) -> Vec<Quote> {
    let inner = lock(&market.0);
    symbols
        .iter()
        .filter_map(|s| inner.feed.quote(s).ok())
        .collect()
}

#[tauri::command]
pub fn open_chart(
    market: State<'_, Market>,
    symbol: String,
    timeframe: Timeframe,
) -> Result<ChartReply, String> {
    lock(&market.0).open(symbol, timeframe)
}

/// Streams price changes until the window closes or subscribes again.
#[tauri::command]
pub fn subscribe(market: State<'_, Market>, updates: Channel<Update>) {
    let inner = Arc::clone(&market.0);
    let mine = {
        let mut inner = lock(&inner);
        inner.subscription += 1;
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
    use stock_view_engine::SampleFeed;

    #[test]
    fn updates_only_carry_the_open_chart() {
        let market = Market::new(Box::new(SampleFeed::new(1_798_372_800)));
        let mut inner = lock(&market.0);
        assert!(inner.open("NOPE".into(), Timeframe::Day).is_err());
        inner.open("HALO".into(), Timeframe::Day).unwrap();
        let reply = inner.open("NRDV".into(), Timeframe::FiveMinutes).unwrap();
        let mut seen = 0;
        while seen < 3 {
            thread::sleep(Duration::from_millis(5));
            let Some(update) = inner.update() else {
                continue;
            };
            if let Some(tail) = update.chart {
                assert_eq!(tail.id, reply.id);
                let quote = update.quotes.iter().find(|q| q.symbol == "NRDV").unwrap();
                assert_eq!(quote.price, tail.tail.bar.close);
                seen += 1;
            }
        }
    }
}
