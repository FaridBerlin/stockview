# Stock View

A fast desktop charting app for stocks, and only stocks. It runs on Linux, needs no account, and keeps your data on your computer.

The app starts with sample data: invented companies, with time running ten times faster than in a real market. For real US prices, connect a free Alpaca account as described below.

## Features

- Candlestick charts with volume on 5m, 15m, 1h, 1D and 1W, updated live
- 20-bar and 50-bar moving averages, and VWAP on intraday charts
- Lines, price levels, boxes and text in green, red or black, which you can move, change and undo, saved per stock
- Auto levels and auto trend: draw support, resistance and trend lines from past turning points, calculated on your computer
- Ten well-known trading methods, shown on the chart with one click
- A stock search that lists matches as you type, best known first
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

Only regular trading hours are shown, 9:30 to 16:00 in New York. On the few days when the market closes early, that is until 13:00.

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

## Trading methods

Click a method at the left to see its lines, where its rules would have entered, and the stop and target of each setup. A panel explains the rules and sums up the setups on this chart. Click it again to hide it. If the method does not work on the current timeframe, the chart switches to one that does.

| Method | Candles | Enters when |
| --- | --- | --- |
| Opening range (ORB) | 5m, 15m | The price closes outside the range of the first 15 minutes |
| VWAP | 5m, 15m | The price returns to VWAP in a trend and turns |
| Gap trading | 5m, 15m | The stock opened at least 0.5% away from the last close, and the move continues or reverses |
| Scalping | 5m, 15m | The 9-bar average crosses the 21-bar average on the same side as VWAP |
| Momentum | 5m, 15m | The price breaks a 20-bar high on twice the usual volume |
| Mean reversion | 5m, 15m | The price comes back inside the Bollinger bands after an extreme RSI |
| Trend pullback | 1D | The price dips to the 20-day average in an uptrend |
| 20-day breakout | 1D | The price closes above its 20-day high |
| Average crossover | 1D | The 20-day average crosses above the 50-day average |
| Dip buying (RSI 2) | 1D | The 2-day RSI falls below 10 above the 200-day average |

These are common methods in no particular order, each with one simple set of rules. Traders use many variations. The rules only look at finished candles, and when a candle reaches both the stop and the target, the stop counts. Costs are left out. The exact rules are in `crates/engine/src/methods/rules.rs`.

This shows how rules would have worked on past prices. It does not predict anything, and the app places no orders.

## Drawing

| Key | Action |
| --- | --- |
| `T` | Sloped line |
| `L` | Horizontal line in the current color |
| `R` | Rectangle |
| `N` | Text |
| `V` or `Esc` | Select and move |
| `Delete` | Delete the selected drawing |
| `Ctrl+Z` | Undo |

Click twice to place a sloped line or rectangle, or press and drag. Double-click a text to change it.

## Commands for an assistant

The app has commands to search and open stocks, change the timeframe, show a trading method, measure a period, and draw or remove lines and text. They are meant for an AI assistant, which is planned. The app does the calculations. No command can place orders, or read your Alpaca keys or positions.

While the app runs with `npm run dev`, other programs of yours on the same computer can use them:

```bash
npm run -s command
npm run -s command -- open_stock '{"symbol":"HALO"}'
npm run -s command -- mark_high_and_low '{"from":"2026-12-01"}'
```

The first line lists all commands. They go through a private socket that only your user account can open, not through the network. Installed versions do not listen at all.

## How it is built

| Folder | Contents |
| --- | --- |
| `crates/engine` | The Rust engine: price feeds, candles, indicators and trading methods. It has no interface code, so other platforms can reuse it. |
| `src-tauri` | The desktop app. It runs the engine and streams price changes to the window with [Tauri](https://tauri.app/). |
| `src` | The window: charts, drawing tools and lists, in TypeScript. |

To add a price source, implement the `Feed` trait in `crates/engine/src/feed.rs` and use it in `src-tauri/src/main.rs`. Keep API keys out of the repository: `.env` files are already ignored by Git.

## Credits

Charts are drawn with [Lightweight Charts™](https://github.com/tradingview/lightweight-charts) by [TradingView](https://www.tradingview.com/), under the Apache 2.0 license. Stock View is not affiliated with TradingView.

Alpaca is a trademark of its owner. Each user needs their own Alpaca account and must follow its terms, which restrict sharing the data with others.

Nothing in this app is financial advice.

## License

[MIT](LICENSE)
