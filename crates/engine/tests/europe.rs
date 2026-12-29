//! Runs European stocks against a small stand-in for Sparcero's servers.

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use stock_view_engine::{
    Chart, Feed, FeedError, Market, Method, SampleFeed, Sparcero, SparceroOptions, Timeframe, WithEurope,
};

/// Wednesday, 23 December 2026, 11:47 in Berlin.
const NOW: i64 = 1_798_022_820;
/// 9:00 in Berlin on that day.
const OPEN: i64 = NOW - 167 * 60;
const DAY: i64 = 86_400;
const SIEMENS: &str = "DE0007236101";
const EON: &str = "DE000ENAG999";
const SSE: &str = "GB0007908733";
const BP: &str = "GB0007980591";
const BOND: &str = "XS0000000000";

fn instrument(isin: &str) -> Value {
    let ticker = |mic: &str, ticker: &str, currency: &str, name: &str| json!({ "mic": mic, "operating_mic": mic, "ticker": ticker, "currency": currency, "name": name, "origin": "exchange" });
    let (name, tickers) = match isin {
        SIEMENS => (
            "SIEMENS AG-REG",
            json!([
                ticker("XWBO", "SIE", "EUR", "SIEMENS AG"),
                ticker("XMIL", "1SIE", "EUR", "SIEMENS"),
                ticker("XETR", "SIE", "EUR", "SIEMENS AG  NA O.N."),
                ticker("BCXE", "SIEd", "EUR", "SIEMENS AG"),
            ]),
        ),
        EON => ("E.ON SE", json!([ticker("XETR", "EOAN", "EUR", "E.ON SE NA O.N.")])),
        SSE => (
            "SSE PLC",
            json!([ticker("XFRA", "SCT", "EUR", "SSE PLC"), ticker("XLON", "SSE", "GBX", "SSE PLC")]),
        ),
        BP => (
            "BP PLC",
            json!([
                ticker("XETR", "BPE5", "EUR", "BP PLC"),
                ticker("XLON", "0HKP", "USD", "BP PLC"),
                ticker("XLON", "BP/", "GBX", "BP PLC")
            ]),
        ),
        // A bond without a ticker.
        _ => ("SIEMENS FINANCIERINGSMAT", json!([])),
    };
    json!({ "isin": isin, "resolved": { "name": name, "ticker": "X", "security_type": "Common Stock", "security_type2": "Common Stock" }, "status": "ok", "tickers": tickers })
}

fn candles(query: &str, later: bool) -> Value {
    let row = |time: i64, close: f64| json!([time, close - 1.0, close + 1.0, close - 2.0, close, 100]);
    let midnight = OPEN - 8 * 3600;
    let yesterday = OPEN - DAY;
    let (candles, unfinished) = if query.contains("interval=1d") {
        let today = if later { 111.0 } else { 110.0 };
        // Before the open, the running day has no prices.
        let empty = json!([midnight + DAY, null, null, null, null, null]);
        (vec![row(midnight - 2 * DAY, 90.0), row(midnight - DAY, 100.0), row(midnight, today), empty], true)
    } else if query.contains("interval=1m") {
        let mut rows =
            vec![row(OPEN - 60, 1.0), row(OPEN, 105.0), row(OPEN + 60, 106.0), row(OPEN + 120, 107.0)];
        if later {
            rows.push(row(OPEN + 180, 108.0));
        }
        (rows, true)
    } else {
        // The last five minutes, and the closing auction at 17:35.
        let close = yesterday + 8 * 3600 + 1800;
        (vec![row(yesterday, 95.0), row(close - 300, 98.0), row(close + 300, 100.0), row(OPEN, 107.0)], false)
    };
    let series: Vec<_> =
        [("XETR", SIEMENS, "EUR"), ("XETR", EON, "EUR"), ("XLON", SSE, "USD"), ("XLON", SSE, "GBP")]
            .into_iter()
            .filter(|(mic, isin, _)| query.contains(&format!("{mic}:{isin}")))
            .map(|(mic, isin, currency)| {
                let mut series =
                    json!({ "operatingVenue": mic, "isin": isin, "currency": currency, "candles": candles });
                if unfinished {
                    series["unfinished"] = json!(true);
                }
                series
            })
            .collect();
    json!({ "interval": "", "fields": ["t", "o", "h", "l", "c", "v"], "series": series })
}

fn answer(path: &str, later: bool) -> (u16, Value) {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let ticker = |isins: &[&str]| {
        let found: Vec<_> = isins.iter().map(|i| json!({ "isin": i })).collect();
        let list = if query.contains("mic=") { "tickers" } else { "listings" };
        json!({ "count": isins.len(), "isins": isins, list: found })
    };
    let body = match route {
        "/prices/cgi/exchange-list/" => json!([]),
        "/prices/cgi/candles/" => candles(query, later),
        "/names/ticker/SIE" | "/names/ticker/1SIE" => ticker(&[SIEMENS]),
        "/names/ticker/EOAN" => ticker(&[EON]),
        "/names/ticker/SSE" => ticker(&[SSE]),
        "/names/ticker/BP/" | "/names/ticker/0HKP" => ticker(&[BP]),
        "/names/search" if query.contains("name=siemens") => {
            json!({ "results": [
                { "isin": BOND, "security_type": "EURO MTN", "security_type2": "Corp" },
                { "isin": SIEMENS, "security_type": "Common Stock", "security_type2": "Common Stock" },
            ] })
        }
        "/names/search" if query.contains("name=e.on") => json!({ "results": [{ "isin": EON }] }),
        "/names/search" => {
            let name = query.split('&').find_map(|p| p.strip_prefix("name=")).unwrap();
            if name.len() < 3 {
                return (400, json!({ "error": "name_too_short" }));
            }
            json!({ "count": 0, "results": [] })
        }
        "/names/isin" => {
            let isins = query.split('&').find_map(|p| p.strip_prefix("isins=")).unwrap();
            let data: serde_json::Map<_, _> =
                isins.split(',').map(|i| (i.to_owned(), instrument(i))).collect();
            json!({ "data": data })
        }
        _ if route.starts_with("/names/ticker/") => ticker(&[]),
        _ => return (500, json!({ "error": format!("unexpected request {path}") })),
    };
    (200, body)
}

fn serve(mut stream: TcpStream, later: bool) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut accepted = false;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        accepted |= line.trim().eq_ignore_ascii_case("authorization: bearer right");
        if line.trim().is_empty() {
            break;
        }
    }
    let path = first.split(' ').nth(1).unwrap().replace("%2C", ",").replace("%3A", ":");
    let (status, body) =
        if accepted { answer(&path, later) } else { (401, json!({ "error": "invalid_api_key" })) };
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

/// The switch makes the server answer as it would a minute later.
fn start() -> (SparceroOptions, Arc<AtomicBool>) {
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", http.local_addr().unwrap());
    let later = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&later);
    thread::spawn(move || {
        for stream in http.incoming() {
            let later = later.load(Ordering::Relaxed);
            thread::spawn(move || serve(stream.unwrap(), later));
        }
    });
    let options = SparceroOptions {
        prices_url: format!("{url}/prices"),
        names_url: format!("{url}/names"),
        clock: || NOW,
        refresh: Duration::from_millis(20),
    };
    (options, switch)
}

fn europe() -> (WithEurope, Arc<AtomicBool>) {
    let (options, later) = start();
    let europe = Sparcero::connect("right", options).unwrap();
    (WithEurope::new(Arc::new(SampleFeed::new(NOW)), europe), later)
}

#[test]
fn refuses_a_wrong_key() {
    let error = Sparcero::connect("wrong", start().0).err();
    assert_eq!(error, Some(FeedError::KeyRefused("Sparcero")));
}

#[test]
fn finds_european_stocks_by_name_and_symbol() {
    let (feed, _) = europe();
    let symbols = |q| feed.search(q).unwrap().into_iter().map(|s| s.symbol).collect::<Vec<_>>();
    // Listed on the exchange of the company's country only, and without the bond.
    assert_eq!(symbols("Siemens"), ["SIE.DE", "ENR.DE", "SHL.DE"]);
    for name in ["siemens ag", "Deutsche Bank AG", "E.ON SE", "sse plc"] {
        assert!(["SIE.DE", "DBK.DE", "EOAN.DE", "SSE.L"].contains(&symbols(name)[0].as_str()), "{name}");
    }
    assert_eq!(symbols("0HKP.L"), [""; 0]);
    assert_eq!(symbols("sie")[0], "SIE.DE");
    assert_eq!(symbols("1SIE.MI"), ["1SIE.MI"]);
    assert_eq!(symbols("SIE.DE"), ["SIE.DE"]);
    assert_eq!(symbols("e.on"), ["EOAN.DE"]);
    assert_eq!(symbols("eon")[0], "EOAN.DE");
    assert_eq!(symbols("SSE")[0], "SSE.L");
    assert_eq!(symbols("bp")[0], "BP.L");
    // Bonds hide its shares from a search by name.
    assert_eq!(symbols("deutsche bank"), ["DBK.DE"]);
    // US stocks are still there.
    assert_eq!(symbols("NRDV")[0], "NRDV");
}

#[test]
fn knows_the_exchange_and_currency() {
    let (feed, _) = europe();
    let stocks = feed.describe(&["SSE.L".into(), "NRDV".into(), "NOPE.DE".into()]);
    let found: Vec<_> =
        stocks.iter().map(|s| (s.symbol.as_str(), s.exchange.as_str(), s.currency.as_str())).collect();
    assert_eq!(found, [("NRDV", "", "USD"), ("SSE.L", "London", "GBX")]);
    assert_eq!(feed.market("SSE.L"), Market::London);
    assert_eq!(feed.market("NRDV"), Market::NewYork);
}

#[test]
fn builds_charts_with_european_hours() {
    let (feed, _) = europe();
    let bars = feed.history("SIE.DE", Timeframe::FiveMinutes).unwrap();
    let close = OPEN - DAY + 8 * 3600 + 1800;
    // The closing auction counts to the last five minutes. Today's last minute is not finished.
    let found: Vec<_> = bars.iter().map(|b| (b.time, b.close, b.volume)).collect();
    let expected = [
        (OPEN - DAY, 95.0, 100.0),
        (close - 300, 100.0, 200.0),
        (OPEN, 105.0, 100.0),
        (OPEN + 60, 106.0, 100.0),
    ];
    assert_eq!(found, expected);
    let chart = Chart::new(feed.market("SIE.DE"), Timeframe::FiveMinutes, &bars);
    assert!(Method::OpeningRange.apply(&chart, feed.now("SIE.DE")).is_some());

    let days: Vec<_> =
        feed.history("SIE.DE", Timeframe::Day).unwrap().iter().map(|b| (b.time, b.close)).collect();
    let expected = [(OPEN - 2 * DAY, 90.0), (OPEN - DAY, 100.0), (OPEN, 105.0), (OPEN + 60, 106.0)];
    assert_eq!(days, expected);
    let error = feed.history("NOPE.DE", Timeframe::Day);
    assert_eq!(error, Err(FeedError::UnknownSymbol("NOPE.DE".into())));
}

#[test]
fn live_updates_continue_a_chart_without_counting_twice() {
    let (feed, later) = europe();
    let market = feed.market("SIE.DE");
    let mut chart =
        Chart::new(market, Timeframe::OneMinute, &feed.history("SIE.DE", Timeframe::OneMinute).unwrap());
    feed.watch(&["SIE.DE".into()]);
    let quote = feed.quotes(&["SIE.DE".into()]).unwrap().remove(0);
    assert_eq!((quote.price, quote.previous_close), (110.0, 100.0));

    later.store(true, Ordering::Relaxed);
    let until = Instant::now() + Duration::from_secs(5);
    let mut price = 0.0;
    while price != 111.0 || chart.bars().last().unwrap().close != 107.0 {
        assert!(Instant::now() < until, "no update arrived");
        let changes = feed.poll();
        for (symbol, trade) in &changes.trades {
            if symbol == "SIE.DE" {
                chart.apply(trade);
            }
        }
        price = changes
            .quotes
            .iter()
            .filter(|q| q.symbol == "SIE.DE")
            .map(|q| q.price)
            .next_back()
            .unwrap_or(price);
        thread::sleep(Duration::from_millis(5));
    }
    let rebuilt =
        Chart::new(market, Timeframe::OneMinute, &feed.history("SIE.DE", Timeframe::OneMinute).unwrap());
    assert_eq!(chart.bars(), rebuilt.bars());
}

#[test]
fn shows_london_prices_in_pence() {
    let (feed, _) = europe();
    let quote = feed.quotes(&["SSE.L".into()]).unwrap().remove(0);
    assert_eq!((quote.price, quote.previous_close), (11_000.0, 10_000.0));
    let bars = feed.history("SSE.L", Timeframe::FiveMinutes).unwrap();
    assert_eq!(bars.last().unwrap().close, 10_600.0);
    assert_eq!(bars.last().unwrap().volume, 100.0);
}

#[test]
fn finds_london_tickers_that_end_with_a_slash() {
    let (feed, _) = europe();
    let found = feed.describe(&["BP.L".into()]);
    assert_eq!((found[0].symbol.as_str(), found[0].currency.as_str()), ("BP.L", "GBX"));
}
