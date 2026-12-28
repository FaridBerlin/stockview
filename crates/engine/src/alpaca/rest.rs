use std::{collections::HashMap, time::Duration};

use chrono::{DateTime, SecondsFormat};
use serde::{Deserialize, de::DeserializeOwned};

use super::{Credentials, Options};
use crate::{Bar, FeedError, Stock, Trade};

const SERVICE: &str = "Alpaca";
const TIMEOUT: Duration = Duration::from_secs(20);
/// The list of all stocks is several megabytes.
const MAX_BODY: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    AllExchanges,
    Iex,
}

/// Alpaca's request-and-answer interface.
pub struct Rest {
    agent: ureq::Agent,
    credentials: Credentials,
    trading_url: String,
    data_url: String,
}

#[derive(Deserialize)]
struct Asset {
    symbol: String,
    name: String,
    #[serde(default)]
    exchange: String,
}

#[derive(Deserialize)]
struct BarsPage {
    bars: Option<HashMap<String, Vec<RawBar>>>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct RawBar {
    t: String,
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    v: f64,
}

#[derive(Deserialize)]
struct LatestTrades {
    trades: Option<HashMap<String, RawTrade>>,
}

/// A trade as Alpaca sends it, both here and in the live stream.
#[derive(Deserialize)]
pub struct RawTrade {
    t: String,
    p: f64,
    s: f64,
}

#[derive(Deserialize)]
struct Problem {
    message: String,
}

impl RawTrade {
    pub fn parse(&self) -> Option<Trade> {
        Some(Trade { time: timestamp(&self.t)?, price: self.p, size: self.s })
    }
}

fn timestamp(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp())
}

fn rfc3339(time: i64) -> String {
    DateTime::from_timestamp(time, 0)
        .expect("timestamps are within the supported range")
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

impl Rest {
    pub fn new(credentials: &Credentials, options: &Options) -> Self {
        let config =
            ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).build();
        Self {
            agent: config.into(),
            credentials: credentials.clone(),
            trading_url: options.trading_url.clone(),
            data_url: options.data_url.clone(),
        }
    }

    pub fn stocks(&self) -> Result<HashMap<String, Stock>, FeedError> {
        let url = format!("{}/v2/assets", self.trading_url);
        let assets: Vec<Asset> = self.get(&url, &[("status", "active"), ("asset_class", "us_equity")])?;
        // The free plan has no prices for stocks that are only traded over the counter.
        let listed = assets.into_iter().filter(|a| a.exchange != "OTC");
        Ok(listed.map(|a| (a.symbol.clone(), Stock { symbol: a.symbol, name: a.name })).collect())
    }

    /// Bars by symbol, in ascending time order, adjusted for stock splits.
    pub fn bars(
        &self,
        symbols: &[String],
        step: &str,
        start: i64,
        end: i64,
        source: Source,
    ) -> Result<HashMap<String, Vec<Bar>>, FeedError> {
        let url = format!("{}/v2/stocks/bars", self.data_url);
        let (symbols, start, end) = (symbols.join(","), rfc3339(start), rfc3339(end));
        let mut found: HashMap<String, Vec<Bar>> = HashMap::new();
        let mut page = String::new();
        loop {
            let mut query = vec![
                ("symbols", symbols.as_str()),
                ("timeframe", step),
                ("start", &start),
                ("end", &end),
                ("limit", "10000"),
                ("adjustment", "split"),
                ("feed", if source == Source::Iex { "iex" } else { "sip" }),
            ];
            if !page.is_empty() {
                query.push(("page_token", &page));
            }
            let answer: BarsPage = self.get(&url, &query)?;
            for (symbol, bars) in answer.bars.unwrap_or_default() {
                found.entry(symbol).or_default().extend(bars.iter().filter_map(|b| {
                    Some(Bar {
                        time: timestamp(&b.t)?,
                        open: b.o,
                        high: b.h,
                        low: b.l,
                        close: b.c,
                        volume: b.v,
                    })
                }));
            }
            match answer.next_page_token {
                Some(next) if !next.is_empty() => page = next,
                _ => return Ok(found),
            }
        }
    }

    pub fn latest_trades(&self, symbols: &[String]) -> Result<Vec<(String, Trade)>, FeedError> {
        if symbols.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/v2/stocks/trades/latest", self.data_url);
        let answer: LatestTrades = self.get(&url, &[("symbols", &symbols.join(",")), ("feed", "iex")])?;
        Ok(answer
            .trades
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(symbol, trade)| Some((symbol, trade.parse()?)))
            .collect())
    }

    fn get<T: DeserializeOwned>(&self, url: &str, query: &[(&str, &str)]) -> Result<T, FeedError> {
        let unreachable = |e: ureq::Error| FeedError::Unreachable { service: SERVICE, reason: e.to_string() };
        let mut answer = self
            .agent
            .get(url)
            .query_pairs(query.iter().copied())
            .header("APCA-API-KEY-ID", &self.credentials.key_id)
            .header("APCA-API-SECRET-KEY", &self.credentials.secret)
            .call()
            .map_err(unreachable)?;
        let status = answer.status().as_u16();
        let body = answer.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(unreachable)?;
        let provider = |reason| FeedError::Provider { service: SERVICE, reason };
        match status {
            200 => serde_json::from_slice(&body).map_err(|e| provider(format!("unexpected answer ({e})"))),
            401 => Err(FeedError::KeysRejected),
            429 => Err(FeedError::RateLimited),
            _ => {
                let message = serde_json::from_slice::<Problem>(&body).map(|p| p.message);
                match message {
                    // Alpaca also uses 403 for data that the plan does not include.
                    Err(_) if status == 403 => Err(FeedError::KeysRejected),
                    Ok(m) if status == 403 && !m.contains("subscription") => Err(FeedError::KeysRejected),
                    Ok(m) => Err(provider(m)),
                    Err(_) => Err(provider(format!("status {status}"))),
                }
            }
        }
    }
}
