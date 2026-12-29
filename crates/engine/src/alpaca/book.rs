use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use super::MARKET;
use crate::{Bar, Quote, Trade};

/// The newest known price of each stock.
#[derive(Default)]
pub struct Book {
    entries: HashMap<String, Entry>,
    changed: HashSet<String>,
}

struct Entry {
    /// The trading day that `price` belongs to.
    day: NaiveDate,
    /// When the newest trade happened, to skip older ones that arrive late.
    time: i64,
    price: f64,
    previous_close: f64,
}

impl Book {
    /// Starts from official daily bars. The last one may be a day still in progress.
    pub fn set_closes(&mut self, symbol: &str, days: &[Bar]) {
        let Some(last) = days.last() else { return };
        let before = days.len().checked_sub(2).map_or(last.open, |i| days[i].close);
        let day = MARKET.date_of(last.time);
        self.entries.insert(
            symbol.to_owned(),
            Entry { day, time: last.time, price: last.close, previous_close: before },
        );
        self.changed.insert(symbol.to_owned());
    }

    pub fn apply(&mut self, symbol: &str, trade: &Trade) {
        let Some(entry) = self.entries.get_mut(symbol) else { return };
        if trade.time < entry.time {
            return;
        }
        let day = MARKET.date_of(trade.time);
        if day > entry.day {
            entry.previous_close = entry.price;
            entry.day = day;
        }
        entry.time = trade.time;
        entry.price = trade.price;
        self.changed.insert(symbol.to_owned());
    }

    pub fn quote(&self, symbol: &str) -> Option<Quote> {
        self.entries.get(symbol).map(|e| Quote {
            symbol: symbol.to_owned(),
            price: e.price,
            previous_close: e.previous_close,
            decimals: 2,
        })
    }

    /// Quotes that changed since the last call.
    pub fn take_changed(&mut self) -> Vec<Quote> {
        let changed = std::mem::take(&mut self.changed);
        changed.iter().filter_map(|s| self.quote(s)).collect()
    }
}
