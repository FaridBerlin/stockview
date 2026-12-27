use std::{
    io,
    net::TcpStream,
    sync::{Arc, Mutex, Weak, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

use super::{Credentials, lock, rest::RawTrade};
use crate::Trade;

/// How many stocks the free plan can stream at once.
const LIMIT: usize = 30;
/// How long to wait for a message before looking at changed settings.
const TICK: Duration = Duration::from_millis(200);
const PING_EVERY: Duration = Duration::from_secs(20);
/// Without any sign of life for this long, the connection counts as lost.
const SILENCE: Duration = Duration::from_secs(60);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(30);

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// Alpaca's live trades. Runs in its own thread and reconnects by itself.
/// The thread ends when this value is dropped.
pub struct Stream(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    watched: Vec<String>,
    connected: bool,
    problem: Option<String>,
}

impl State {
    fn wanted(&self) -> &[String] {
        &self.watched[..self.watched.len().min(LIMIT)]
    }
}

#[derive(Deserialize)]
struct Incoming {
    #[serde(rename = "T")]
    kind: String,
    #[serde(rename = "S")]
    symbol: Option<String>,
    code: Option<u16>,
    msg: Option<String>,
    #[serde(flatten)]
    rest: Value,
}

enum Ended {
    /// The app no longer needs the stream.
    Stopped,
    Failed(String),
}

impl<E: std::error::Error> From<E> for Ended {
    fn from(error: E) -> Self {
        Self::Failed(error.to_string())
    }
}

impl Stream {
    pub fn start(url: String, credentials: Credentials, trades: Sender<(String, Trade)>) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let weak = Arc::downgrade(&state);
        thread::spawn(move || run(&url, &credentials, &weak, &trades));
        Self(state)
    }

    pub fn watch(&self, symbols: Vec<String>) {
        lock(&self.0).watched = symbols;
    }

    pub fn watched(&self) -> Vec<String> {
        lock(&self.0).watched.clone()
    }

    /// Watched stocks that get no live trades right now.
    pub fn not_streamed(&self) -> Vec<String> {
        let state = lock(&self.0);
        let from = if state.connected { state.wanted().len() } else { 0 };
        state.watched[from..].to_vec()
    }

    pub fn problem(&self) -> Option<String> {
        lock(&self.0).problem.clone()
    }
}

fn run(url: &str, credentials: &Credentials, state: &Weak<Mutex<State>>, trades: &Sender<(String, Trade)>) {
    let mut retry = FIRST_RETRY;
    loop {
        let started = Instant::now();
        let Err(Ended::Failed(reason)) = session(url, credentials, state, trades) else { return };
        {
            let Some(state) = state.upgrade() else { return };
            let mut state = lock(&state);
            state.connected = false;
            state.problem = Some(reason);
        }
        // A connection that held for a while was fine, so try again quickly.
        if started.elapsed() > LONGEST_RETRY {
            retry = FIRST_RETRY;
        }
        let until = Instant::now() + retry;
        while Instant::now() < until {
            if state.strong_count() == 0 {
                return;
            }
            thread::sleep(TICK);
        }
        retry = (retry * 2).min(LONGEST_RETRY);
    }
}

/// One connection, from sign-in until it breaks or is no longer needed.
fn session(
    url: &str,
    credentials: &Credentials,
    state: &Weak<Mutex<State>>,
    trades: &Sender<(String, Trade)>,
) -> Result<(), Ended> {
    let (mut socket, _) = tungstenite::connect(url)?;
    set_read_timeout(&socket, TICK)?;
    socket.send(text(&json!({
        "action": "auth", "key": credentials.key_id, "secret": credentials.secret,
    })))?;

    let mut signed_in = false;
    let mut subscribed: Vec<String> = Vec::new();
    let mut last_heard = Instant::now();
    let mut last_ping = Instant::now();
    loop {
        let wanted = {
            let state = state.upgrade().ok_or(Ended::Stopped)?;
            let mut state = lock(&state);
            state.connected = signed_in;
            if signed_in {
                state.problem = None;
            }
            state.wanted().to_vec()
        };
        if signed_in && wanted != subscribed {
            for (action, from, to) in
                [("unsubscribe", &subscribed, &wanted), ("subscribe", &wanted, &subscribed)]
            {
                let symbols: Vec<_> = from.iter().filter(|s| !to.contains(s)).collect();
                if !symbols.is_empty() {
                    socket.send(text(&json!({ "action": action, "trades": symbols })))?;
                }
            }
            subscribed = wanted;
        }
        if last_ping.elapsed() > PING_EVERY {
            socket.send(Message::Ping(Default::default()))?;
            last_ping = Instant::now();
        }

        let message = match socket.read() {
            Ok(message) => message,
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) =>
            {
                if last_heard.elapsed() > SILENCE {
                    return Err(Ended::Failed("No answer from Alpaca".into()));
                }
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        last_heard = Instant::now();
        let Message::Text(body) = message else { continue };
        for item in serde_json::from_str::<Vec<Incoming>>(&body)? {
            match item.kind.as_str() {
                "t" => {
                    let trade = serde_json::from_value::<RawTrade>(item.rest).ok().and_then(|t| t.parse());
                    if let (Some(symbol), Some(trade)) = (item.symbol, trade) {
                        // Fails only when the app has already let go of this feed.
                        let _ = trades.send((symbol, trade));
                    }
                }
                "success" if item.msg.as_deref() == Some("authenticated") => signed_in = true,
                "error" => return Err(Ended::Failed(explain(item.code, item.msg))),
                _ => {}
            }
        }
    }
}

fn explain(code: Option<u16>, message: Option<String>) -> String {
    match code {
        Some(402) => "Alpaca did not accept the keys".into(),
        Some(406) => "Another app is already using your Alpaca live prices".into(),
        _ => message.unwrap_or_else(|| "Alpaca closed the connection".into()),
    }
}

fn text(value: &Value) -> Message {
    Message::text(value.to_string())
}

fn set_read_timeout(socket: &Socket, timeout: Duration) -> io::Result<()> {
    match socket.get_ref() {
        MaybeTlsStream::Plain(tcp) => tcp.set_read_timeout(Some(timeout)),
        MaybeTlsStream::Rustls(tls) => tls.get_ref().set_read_timeout(Some(timeout)),
        _ => Ok(()),
    }
}
