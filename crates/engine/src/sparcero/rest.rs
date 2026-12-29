use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::Options;
use crate::{Bar, FeedError};

const SERVICE: &str = "Sparcero";
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BODY: u64 = 64 * 1024 * 1024;
/// How many instruments one request may ask for.
pub const MOST_ISINS: usize = 200;
pub const MOST_PAIRS: usize = 100;
/// Shorter names are refused.
const SHORTEST_NAME: usize = 3;

/// Sparcero's two services: prices by ISIN, and the names and tickers that belong to an ISIN.
pub struct Rest {
    agent: ureq::Agent,
    authorization: String,
    prices_url: String,
    names_url: String,
}

#[derive(Deserialize)]
struct Instruments {
    data: HashMap<String, Option<Instrument>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Instrument {
    resolved: Option<Resolved>,
    #[serde(default)]
    pub tickers: Vec<Ticker>,
}

#[derive(Debug, Clone, Deserialize)]
struct Resolved {
    name: Option<String>,
    #[serde(flatten)]
    kind: Kind,
}

/// What Bloomberg calls the kind of an instrument. Missing if it is unknown.
#[derive(Debug, Clone, Default, Deserialize)]
struct Kind {
    security_type: Option<String>,
    security_type2: Option<String>,
}

impl Kind {
    /// Whether it is a share or an ETF, not a bond, a fund or a warrant.
    fn is_share(&self) -> bool {
        const SHARES: [&str; 5] =
            ["Common Stock", "Preference", "Depositary Receipt", "REIT", "Partnership Shares"];
        self.security_type.as_deref() == Some("ETP")
            || self.security_type2.as_deref().is_none_or(|kind| SHARES.contains(&kind))
    }
}

/// What a search by name or ticker found. Which list is used depends on the kind of search.
#[derive(Default, Deserialize)]
struct Matches {
    #[serde(default)]
    results: Vec<Match>,
    #[serde(default)]
    listings: Vec<Match>,
    #[serde(default)]
    tickers: Vec<Match>,
}

#[derive(Deserialize)]
struct Match {
    isin: String,
    #[serde(flatten)]
    kind: Kind,
}

/// What an instrument is called on one exchange.
#[derive(Debug, Clone, Deserialize)]
pub struct Ticker {
    pub operating_mic: Option<String>,
    pub ticker: Option<String>,
    pub currency: Option<String>,
    pub name: Option<String>,
}

impl Instrument {
    pub fn is_share(&self) -> bool {
        self.resolved.as_ref().is_none_or(|r| r.kind.is_share())
    }

    pub fn name(&self) -> Option<&str> {
        self.resolved.as_ref()?.name.as_deref()
    }
}

#[derive(Deserialize)]
struct Candles {
    fields: Vec<String>,
    series: Vec<RawSeries>,
}

#[derive(Deserialize)]
struct RawSeries {
    #[serde(rename = "operatingVenue")]
    mic: String,
    isin: String,
    currency: Option<String>,
    candles: Vec<Vec<Option<f64>>>,
    #[serde(default)]
    unfinished: bool,
}

/// The candles of one instrument on one exchange in one currency.
#[derive(Debug, Clone)]
pub struct Series {
    pub mic: String,
    pub isin: String,
    pub currency: String,
    pub bars: Vec<Bar>,
    /// Whether the last bar can still change.
    pub unfinished: bool,
}

/// Sparcero counts days in UTC, which is the same day as in Europe while markets are open.
pub enum Period {
    /// The first day as 2026-12-23. The last one is today.
    Since(String),
    Range(&'static str),
    Everything,
}

impl Rest {
    pub fn new(key: &str, options: &Options) -> Self {
        let config =
            ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).build();
        Self {
            agent: config.into(),
            authorization: format!("Bearer {key}"),
            prices_url: options.prices_url.clone(),
            names_url: options.names_url.clone(),
        }
    }

    /// Fails if the key is not valid.
    pub fn check(&self) -> Result<(), FeedError> {
        self.get::<Value>(&format!("{}/cgi/exchange-list/", self.prices_url), &[]).map(drop)
    }

    /// The ISINs of shares with a ticker, on one exchange or on all.
    pub fn isins_of_ticker(&self, ticker: &str, mic: Option<&str>) -> Result<Vec<String>, FeedError> {
        let mut query = vec![("limit", "500")];
        query.extend(mic.map(|mic| ("mic", mic)));
        self.isins(&format!("{}/ticker/{}", self.names_url, escape(ticker)), &query)
    }

    /// The ISINs of shares whose name starts with `name`. Bonds can crowd some out, because Sparcero
    /// returns no more than 100 instruments.
    pub fn isins_of_name(&self, name: &str) -> Result<Vec<String>, FeedError> {
        if name.chars().count() < SHORTEST_NAME {
            return Ok(Vec::new());
        }
        self.isins(&format!("{}/search", self.names_url), &[("name", name), ("limit", "100")])
    }

    fn isins(&self, url: &str, query: &[(&str, &str)]) -> Result<Vec<String>, FeedError> {
        let Matches { results, listings, tickers } = self.get(url, query)?.unwrap_or_default();
        let mut found = Vec::new();
        for Match { isin, kind } in [results, listings, tickers].into_iter().flatten() {
            if kind.is_share() && !found.contains(&isin) {
                found.push(isin);
            }
        }
        Ok(found)
    }

    pub fn instruments(&self, isins: &[String]) -> Result<HashMap<String, Instrument>, FeedError> {
        if isins.is_empty() {
            return Ok(HashMap::new());
        }
        let isins = isins[..isins.len().min(MOST_ISINS)].join(",");
        let query = [("isins", isins.as_str()), ("include", "tickers")];
        let answer: Option<Instruments> = self.get(&format!("{}/isin", self.names_url), &query)?;
        let found = answer.map(|a| a.data).unwrap_or_default();
        Ok(found.into_iter().filter_map(|(isin, instrument)| Some((isin, instrument?))).collect())
    }

    /// Candles of up to [`MOST_PAIRS`] instruments, each given as `MIC:ISIN`. Those without prices are left out.
    pub fn candles(
        &self,
        pairs: &[String],
        interval: &str,
        period: &Period,
    ) -> Result<Vec<Series>, FeedError> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        let pairs = pairs.join(",");
        let mut query = vec![("pairs", pairs.as_str()), ("interval", interval), ("fields", "o,h,l,c,v")];
        match period {
            Period::Since(day) => query.push(("from", day)),
            Period::Range(range) => query.push(("range", range)),
            Period::Everything => {}
        }
        let answer: Option<Candles> = self.get(&format!("{}/cgi/candles/", self.prices_url), &query)?;
        let Some(Candles { fields, series }) = answer else { return Ok(Vec::new()) };
        let place = |name: &str| {
            fields.iter().position(|f| f == name).ok_or_else(|| FeedError::Provider {
                service: SERVICE,
                reason: format!("candles without {name}"),
            })
        };
        let [t, o, h, l, c, v] =
            [place("t")?, place("o")?, place("h")?, place("l")?, place("c")?, place("v")?];
        Ok(series
            .into_iter()
            .map(|s| Series {
                bars: s
                    .candles
                    .iter()
                    .filter_map(|row| {
                        let value = |i: usize| row.get(i).copied().flatten();
                        // Before the open, the running day has no prices yet.
                        Some(Bar {
                            time: value(t)? as i64,
                            open: value(o)?,
                            high: value(h)?,
                            low: value(l)?,
                            close: value(c)?,
                            volume: value(v).unwrap_or(0.0),
                        })
                    })
                    .collect(),
                mic: s.mic,
                isin: s.isin,
                currency: currency(s.currency.as_deref().unwrap_or_default()),
                unfinished: s.unfinished,
            })
            .collect())
    }

    /// Nothing if Sparcero does not know what was asked for.
    fn get<T: DeserializeOwned>(&self, url: &str, query: &[(&str, &str)]) -> Result<Option<T>, FeedError> {
        let unreachable = |e: ureq::Error| FeedError::Unreachable { service: SERVICE, reason: e.to_string() };
        let mut answer = self
            .agent
            .get(url)
            .query_pairs(query.iter().copied())
            .header("Authorization", &self.authorization)
            .call()
            .map_err(unreachable)?;
        let status = answer.status().as_u16();
        let body = answer.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(unreachable)?;
        let provider = |reason| FeedError::Provider { service: SERVICE, reason };
        match status {
            200 => serde_json::from_slice(&body)
                .map(Some)
                .map_err(|e| provider(format!("unexpected answer ({e})"))),
            401 => Err(FeedError::KeyRefused(SERVICE)),
            404 => Ok(None),
            429 => Err(FeedError::RateLimited),
            _ => Err(provider(format!("status {status}"))),
        }
    }
}

/// London quotes in pence, for which there is no official code. Everything else is a code already.
pub fn currency(code: &str) -> String {
    if matches!(code, "GBp" | "GBx" | "GBX") { "GBX".into() } else { code.to_uppercase() }
}

/// Escapes a ticker for an address. Sparcero wants a slash, as in `BT/A`, as it is.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'/' {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
