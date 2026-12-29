//! Runs the Alpaca feed against a small stand-in for Alpaca's servers.

use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use stock_view_engine::{
    Alpaca, AlpacaOptions, Changes, Chart, Credentials, Feed, FeedError, Market, Method, Outcome, Timeframe,
};
use tungstenite::{Message, WebSocket};

/// Wednesday, 23 December 2026, 11:47 in New York.
const NOW: i64 = 1_798_044_420;

fn credentials(secret: &str) -> Credentials {
    Credentials { key_id: "PKTEST".into(), secret: secret.into() }
}

fn bar(time: &str, close: f64) -> Value {
    json!({ "t": time, "o": close - 1.0, "h": close + 1.0, "l": close - 2.0, "c": close, "v": 1000, "n": 5, "vw": close })
}

fn answer(path: &str) -> (u16, Value) {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    let has = |part: &str| query.split('&').any(|p| p == part);
    match route {
        "/v2/assets" => (
            200,
            json!([
                { "symbol": "AAPL", "name": "Apple Inc. Common Stock", "status": "active" },
                { "symbol": "AAP", "name": "Advance Auto Parts", "status": "active" },
                { "symbol": "GAP", "name": "Gap, Inc.", "status": "active" },
                { "symbol": "BE", "name": "Bloom Energy", "status": "active" },
                { "symbol": "APPLF", "name": "Apple Over The Counter", "status": "active", "exchange": "OTC" },
            ]),
        ),
        "/v2/stocks/trades/latest" => (
            200,
            json!({ "trades": {
                "AAPL": { "t": "2026-12-23T16:46:58.123456789Z", "x": "V", "p": 105.5, "s": 10, "c": ["@"] },
                "GAP": { "t": "2026-12-22T15:00:00Z", "x": "V", "p": 1.0, "s": 10, "c": ["@"] },
            }}),
        ),
        "/v2/stocks/bars" if has("timeframe=1Day") && has("feed=sip") => {
            // Two pages, to prove that every page is read.
            if has("page_token=two") {
                (
                    200,
                    json!({ "bars": { "GAP": [bar("2026-12-22T05:00:00Z", 20.0), bar("2026-12-23T05:00:00Z", 21.0)] }, "next_page_token": null }),
                )
            } else {
                (
                    200,
                    json!({ "bars": { "AAPL": [bar("2026-12-22T05:00:00Z", 100.0), bar("2026-12-23T05:00:00Z", 104.0)] }, "next_page_token": "two" }),
                )
            }
        }
        // 24 December, when trading ended at 13:00 but went on after hours.
        "/v2/stocks/bars" if has("symbols=BE") && has("feed=sip") => (
            200,
            json!({ "bars": { "BE": [
                bar("2026-12-24T14:30:00Z", 100.0),
                bar("2026-12-24T14:35:00Z", 100.0),
                bar("2026-12-24T14:40:00Z", 100.0),
                bar("2026-12-24T16:05:00Z", 97.0),
                bar("2026-12-24T17:55:00Z", 96.0),
                bar("2026-12-24T18:00:00Z", 93.0),
                bar("2026-12-24T20:55:00Z", 92.0),
            ]}, "next_page_token": null }),
        ),
        "/v2/stocks/bars" if has("symbols=BE") => (200, json!({ "bars": {}, "next_page_token": null })),
        "/v2/stocks/bars" if has("feed=sip") => (
            200,
            json!({ "bars": { "AAPL": [
                bar("2026-12-23T14:25:00Z", 90.0), // 9:25, before the open
                bar("2026-12-23T14:30:00Z", 101.0),
                bar("2026-12-23T16:25:00Z", 103.0),
            ]}, "next_page_token": null }),
        ),
        "/v2/stocks/bars" if has("feed=iex") => (
            200,
            json!({ "bars": { "AAPL": [bar("2026-12-23T16:45:00Z", 105.0)] }, "next_page_token": null }),
        ),
        _ => (404, json!({ "message": format!("unexpected request {path}") })),
    }
}

fn serve(mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut accepted = false;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        accepted |= line.trim().eq_ignore_ascii_case("apca-api-secret-key: right");
        if line.trim().is_empty() {
            break;
        }
    }
    let path = first.split(' ').nth(1).unwrap().replace("%2C", ",").replace("%3A", ":");
    let (status, body) = if accepted { answer(&path) } else { (403, json!({ "message": "forbidden." })) };
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

type Live = WebSocket<TcpStream>;

/// Starts both servers. Each live connection is handed over once it is signed in.
fn start() -> (AlpacaOptions, mpsc::Receiver<Live>) {
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let live = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", http.local_addr().unwrap());
    let options = AlpacaOptions {
        trading_url: url.clone(),
        data_url: url,
        stream_url: format!("ws://{}", live.local_addr().unwrap()),
        clock: || NOW,
    };
    thread::spawn(move || http.incoming().for_each(|s| drop(thread::spawn(|| serve(s.unwrap())))));
    let (send, connections) = mpsc::channel();
    thread::spawn(move || {
        for stream in live.incoming() {
            let mut socket = tungstenite::accept(stream.unwrap()).unwrap();
            say(&mut socket, json!([{ "T": "success", "msg": "connected" }]));
            let auth = hear(&mut socket);
            assert_eq!(auth, json!({ "action": "auth", "key": "PKTEST", "secret": "right" }));
            say(&mut socket, json!([{ "T": "success", "msg": "authenticated" }]));
            if send.send(socket).is_err() {
                return;
            }
        }
    });
    (options, connections)
}

fn say(socket: &mut Live, message: Value) {
    socket.send(Message::text(message.to_string())).unwrap();
}

fn hear(socket: &mut Live) -> Value {
    loop {
        if let Message::Text(text) = socket.read().unwrap() {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

fn trade(symbol: &str, time: &str, price: f64) -> Value {
    json!({ "T": "t", "S": symbol, "i": 1, "x": "V", "p": price, "s": 50, "c": ["@"], "t": time, "z": "C" })
}

/// Polls until something that matches arrives.
fn wait_for(feed: &Alpaca, wanted: impl Fn(&Changes) -> bool) -> Changes {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        let changes = feed.poll();
        if wanted(&changes) {
            return changes;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing arrived in time");
}

#[test]
fn refuses_wrong_keys() {
    let (options, _live) = start();
    let error = Alpaca::connect(credentials("wrong"), options).err();
    assert_eq!(error, Some(FeedError::KeysRejected));
}

#[test]
fn explains_when_alpaca_cannot_be_reached() {
    let options = AlpacaOptions { trading_url: "http://127.0.0.1:1".into(), ..start().0 };
    let error = Alpaca::connect(credentials("right"), options).err();
    assert!(matches!(error, Some(FeedError::Unreachable { .. })), "{error:?}");
}

#[test]
fn never_prints_the_secret() {
    assert_eq!(format!("{:?}", credentials("right")), "Credentials { .. }");
}

#[test]
fn finds_stocks_with_the_best_match_first() {
    let (options, _live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let symbols = |q| feed.search(q).unwrap().into_iter().map(|s| s.symbol).collect::<Vec<_>>();
    assert_eq!(symbols("aap"), ["AAP", "AAPL"]);
    assert_eq!(symbols("apple"), ["AAPL"]);
    assert_eq!(symbols("gap"), ["GAP"]);
}

#[test]
fn lists_the_most_traded_stock_first() {
    let (options, _live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    // The ranking is loaded in the background.
    while feed.search("a").unwrap()[0].symbol != "AAPL" {
        assert!(Instant::now() < until, "AAPL never came first");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(feed.search("").unwrap()[0].symbol, "AAPL");
}

#[test]
fn joins_older_and_live_prices_into_one_chart() {
    let (options, _live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let closes = |tf| feed.history("AAPL", tf).unwrap().iter().map(|b| b.close).collect::<Vec<_>>();
    // The bar from before the open is left out.
    assert_eq!(closes(Timeframe::FiveMinutes), [101.0, 103.0, 105.0]);
    // Today's official bar is replaced by its intraday bars, which reach further.
    assert_eq!(closes(Timeframe::Day), [100.0, 101.0, 103.0, 105.0]);
    assert_eq!(feed.history("NOPE", Timeframe::Day), Err(FeedError::UnknownSymbol("NOPE".into())));
    assert_eq!(feed.history("AAP", Timeframe::Hour), Err(FeedError::NoPrices("AAP".into())));
}

#[test]
fn ignores_trading_after_an_early_close() {
    // Monday, 28 December 2026, 8:00 in New York.
    let monday = || 1_798_462_800;
    let options = AlpacaOptions { clock: monday, ..start().0 };
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let bars = feed.history("BE", Timeframe::FiveMinutes).unwrap();
    assert_eq!(bars.last().unwrap().close, 96.0);

    let chart = Chart::new(Market::NewYork, Timeframe::FiveMinutes, &bars);
    let result = Method::OpeningRange.apply(&chart, monday()).unwrap();
    let setup = &result.setups[0];
    assert_eq!((setup.entry, setup.stop, setup.outcome), (97.0, 101.0, Outcome::DayEnd));
    assert_eq!(setup.result, 0.25);
    assert_eq!(result.summary.closed, 1);
}

#[test]
fn quotes_use_the_newest_price_and_the_last_close() {
    let (options, _live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let quotes = feed.quotes(&["AAPL".into(), "GAP".into(), "NOPE".into()]).unwrap();
    let numbers: Vec<_> = quotes.iter().map(|q| (q.symbol.as_str(), q.price, q.previous_close)).collect();
    // GAP's last trade is from the day before, so today's official price wins.
    assert_eq!(numbers, [("AAPL", 105.5, 100.0), ("GAP", 21.0, 20.0)]);
}

#[test]
fn streams_trades_and_recovers_from_a_lost_connection() {
    let (options, live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    feed.quotes(&["AAPL".into()]).unwrap();
    feed.watch(&["AAPL".into(), "NOPE".into()]);

    let mut socket = live.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(hear(&mut socket), json!({ "action": "subscribe", "trades": ["AAPL"] }));
    say(&mut socket, json!([{ "T": "subscription", "trades": ["AAPL"], "quotes": [], "bars": [] }]));
    say(
        &mut socket,
        json!([
            trade("AAPL", "2026-12-23T16:47:10.5Z", 106.0),
            trade("AAPL", "2026-12-23T22:00:00Z", 999.0), // after the close
        ]),
    );
    let changes = wait_for(&feed, |c| !c.trades.is_empty());
    assert_eq!(changes.trades.len(), 1);
    assert_eq!((changes.trades[0].1.price, changes.trades[0].1.size), (106.0, 50.0));
    assert_eq!((changes.quotes[0].price, changes.quotes[0].previous_close), (106.0, 100.0));
    assert_eq!(feed.problem(), None);

    feed.watch(&["GAP".into()]);
    assert_eq!(hear(&mut socket), json!({ "action": "unsubscribe", "trades": ["AAPL"] }));
    assert_eq!(hear(&mut socket), json!({ "action": "subscribe", "trades": ["GAP"] }));

    drop(socket);
    let mut socket = live.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(hear(&mut socket), json!({ "action": "subscribe", "trades": ["GAP"] }));

    say(&mut socket, json!([{ "T": "error", "code": 406, "msg": "connection limit exceeded" }]));
    wait_for(&feed, |_| feed.problem().is_some());
    assert_eq!(feed.problem().unwrap(), "Another app is already using your Alpaca live prices");
}

#[test]
fn closes_the_live_connection_when_the_feed_is_dropped() {
    let (options, live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    let mut socket = live.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(feed);
    socket.get_ref().set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    match socket.read() {
        Err(tungstenite::Error::Io(e)) => assert_ne!(e.kind(), std::io::ErrorKind::WouldBlock),
        other => assert!(other.is_err(), "{other:?}"),
    }
}

#[test]
fn a_new_day_starts_from_the_last_price() {
    let (options, live) = start();
    let feed = Alpaca::connect(credentials("right"), options).unwrap();
    feed.quotes(&["AAPL".into()]).unwrap();
    feed.watch(&["AAPL".into()]);
    let mut socket = live.recv_timeout(Duration::from_secs(5)).unwrap();
    say(&mut socket, json!([trade("AAPL", "2026-12-24T14:31:00Z", 110.0)]));
    let changes = wait_for(&feed, |c| !c.trades.is_empty());
    assert_eq!((changes.quotes[0].price, changes.quotes[0].previous_close), (110.0, 105.5));
}
