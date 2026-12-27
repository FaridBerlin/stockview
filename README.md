# Stock View

A fast desktop charting app for stocks, and only stocks. It runs on Linux, needs no account, and keeps your data on your computer.

The app starts with sample data: invented companies, with time running ten times faster than in a real market. For real US prices, connect a free Alpaca account as described below.

## Features

- Candlestick charts with volume on 5m, 15m, 1h, 1D and 1W, updated live
- 20-bar and 50-bar moving averages, and VWAP on intraday charts
- Lines, price levels, boxes and text in green, red or black, which you can move, change and undo, saved per stock
- Auto levels: draws support and resistance where the price has turned around before, calculated on your computer
- A watchlist, and your positions with profit and loss
- Light and dark themes that follow your system

## Real prices

Stock View can show US stocks through [Alpaca](https://alpaca.markets/). A free paper account is enough, and it needs no card.

1. Sign in to Alpaca, choose your **paper** account and create API keys.
2. In Stock View, click **Sample data** at the top right and enter the keys.

The keys are kept in your system's password store and sent only to Alpaca. Keys for a real-money account are refused.

What the free plan includes:

- Prices from all US exchanges, once they are 15 minutes old.
- Live trades from one exchange, IEX, for 30 stocks at a time. Further stocks are refreshed every 15 seconds. Live volume is therefore lower than the full market's.
- One connection at a time, so other apps that use the same live prices get in the way.

Only regular trading hours are shown, 9:30 to 16:00 in New York.

## Run it from source

You need [Node.js](https://nodejs.org/) 22 or newer, [Rust](https://rustup.rs/) 1.88 or newer, and on Ubuntu or Debian these packages:

```bash
sudo apt install build-essential curl file libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev pkg-config
```

Then:

```bash
npm install
npm run dev
```

The first start takes a few minutes, because it compiles everything once.

| Command | What it does |
| --- | --- |
| `npm test` | Runs all tests |
| `npm run build` | Builds the app and a `.deb` package in `target/release/bundle/deb/` |
| `cargo run --release -p stock-view-engine --example speed` | Measures the engine |

## Drawing

| Key | Action |
| --- | --- |
| `T` | Trend line |
| `L` | Price level |
| `R` | Rectangle |
| `N` | Text |
| `V` or `Esc` | Select and move |
| `Delete` | Delete the selected drawing |
| `Ctrl+Z` | Undo |

Click twice to place a trend line or rectangle, or press and drag. Double-click a text to change it.

## How it is built

| Folder | Contents |
| --- | --- |
| `crates/engine` | The Rust engine: price feeds, candles and indicators. It has no interface code, so other platforms can reuse it. |
| `src-tauri` | The desktop app. It runs the engine and streams price changes to the window with [Tauri](https://tauri.app/). |
| `src` | The window: charts, drawing tools and lists, in TypeScript. |

To add a price source, implement the `Feed` trait in `crates/engine/src/feed.rs` and use it in `src-tauri/src/main.rs`. Keep API keys out of the repository: `.env` files are already ignored by Git.

## Credits

Charts are drawn with [Lightweight Charts™](https://github.com/tradingview/lightweight-charts) by [TradingView](https://www.tradingview.com/), under the Apache 2.0 license. Stock View is not affiliated with TradingView.

Alpaca is a trademark of its owner. Each user needs their own Alpaca account and must follow its terms, which restrict sharing the data with others.

Nothing in this app is financial advice.

## License

[MIT](LICENSE)
