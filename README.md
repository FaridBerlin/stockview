# Stock View

A fast desktop charting app for stocks, and only stocks. It runs on Linux, needs no account, and keeps your data on your computer.

The app starts with sample data: invented companies, with time running ten times faster than in a real market. For real prices, connect a free Alpaca account for US stocks, and a free Sparcero account for European ones, as described below.

## Features

- Candlestick charts with volume, updated live, for the last 1, 4 or 8 hours, day, week or 6 months
- One chart, or four side by side, each with its own stock, period and trading method
- 20-bar and 50-bar moving averages, and VWAP up to one week
- Lines, price levels, boxes and text in green, red or black, which you can move, change and undo, saved per stock
- Auto levels and auto trend: draw support, resistance and trend lines from past turning points, calculated on your computer
- Fifteen well-known trading methods, shown on the chart with one click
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
- Live trades from one exchange, IEX, for 30 stocks at a time, those on your charts first. Further stocks are refreshed every 15 seconds. Live volume is therefore lower than the full market's.
- One connection at a time, so other apps that use the same live prices get in the way.

Only regular trading hours are shown, 9:30 to 16:00 in New York. On the few days when the market closes early, that is until 13:00.

### European stocks

Alpaca's free plan has US stocks only. European ones come from [Sparcero](https://sparcero.com/), which collects the trades that European exchanges have to publish. A free account needs only an email address.

1. Create a Sparcero account and copy the API token from its dashboard.
2. In Stock View, connect Alpaca first. Then click **Alpaca** at the top right, enter the Sparcero token and click **Add European stocks**.

The search then finds stocks on Xetra, London, Paris, Amsterdam, Milan, Madrid, Stockholm, Copenhagen, Helsinki, Oslo, Brussels, Lisbon, Dublin and Vienna. Their symbols end with the exchange, as in `SIE.DE`, `EOAN.DE` or `SSE.L`.

- Prices are about 15 to 20 minutes late, and charts are updated every minute.
- Swiss companies such as Nestlé are missing, because Sparcero does not have the Swiss exchange.
- The history mostly starts in September or October 2025, so methods that need a 200-day average have little to work with.
- Prices are not adjusted for stock splits.
- Charts use the opening hours and local time of each exchange. Short trading days are known for Xetra, London and Euronext only.
- London quotes most prices in pence, shown as `1,890.00p`. Positions are added up per currency.
- A search by name lists at most 100 instruments, so for companies with many bonds the shares can be missing. The app knows about 130 large companies itself. For others, search for the ticker.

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

## Periods

The buttons above the chart set how much time it shows. The app picks the candles.

| Button | Shows | Calculated from | Candles on a wide chart |
| --- | --- | --- | --- |
| `1h` | The last hour | 1 minute, or 5 with a trading method | 1 minute |
| `4h` | The last 4 hours | 5 minutes | 2 or 1 minute |
| `8h` | The last 8 hours | 5 minutes | 2 or 1 minute |
| `1D` | The last trading day once the market is closed, or since the same time the day before | 5 minutes | 2 or 1 minute |
| `1W` | The last 7 days | 15 minutes | 5 minutes |
| `6M` | The last 6 months | 1 day | 1 day |

On a large screen, a few 5-minute candles would be stretched into blocks. The app therefore shows shorter candles there, for the same period. Averages, methods, levels and measurements are still calculated from the bars in the third column, so they do not depend on the size of the window. Shorter candles cover the last few days. Further back, the chart goes on with the longer ones.

A method's entry, stop and target count for the height of the chart only if they are near the candles. An arrow shows where the others are.

Hours count only while the market is open. A US trading day has 6.5 of them and most European ones 8.5, so in the US `8h` reaches into the day before, and `4h` does so too shortly after the open. Older prices are to the left: drag the chart, or zoom out with the mouse wheel.

## Four charts

Click `4 charts` at the top to track four stocks at once. The first time, the next stocks on your watchlist fill the empty places.

- Click a chart, or press `1` to `4`, to use it. It gets a blue frame. The watchlist, the search, the period buttons, the methods and the drawing tools then work on that chart.
- Drag a stock from the watchlist or the search onto a chart to show it there. The chart keeps its period and method. If the stock is on another chart already, the two change places.
- Drag a chart by its title onto another one to swap them. `Esc` cancels.
- Tick `Same period and method in all` to change all four together. It starts with the period and method of the chart in use.
- The arrows at the top right of a chart show it alone. `4 charts` brings the others back.

The app remembers the charts, their periods and methods for next time, separately for sample data and real prices.

## Trading methods

Click a method at the left to see its lines, where its rules would have entered, and the stop and target of each setup. Click it again to hide it. The chart keeps its size.

The method's name appears above the chart, next to the stock. Click the name to open a panel that explains the rules and sums up the setups on this chart, and click it again, or press `Esc`, to close it. The panel lies over the chart and starts closed. `Show on chart` closes it too, so that it does not cover the setup. If the method does not work on the current range, the chart switches to one that does. The checkboxes in the panel hide single lines.

The chart says why a setup was entered and how it ended, with a dot at the exit. The area below or above the entry is red up to the stop and green up to the target. Methods that leave by a rule have no target, so their green area shows the profit instead. `Show on chart` moves to a setup, and zooms in on a short one. The period buttons zoom out again. If no setup is in view, a note says when the last one was and what the method is waiting for.

| Method | Candles | Enters when |
| --- | --- | --- |
| Opening range (ORB) | 5 or 15 minutes | The price closes outside the range of the first 15 minutes |
| VWAP | 5 or 15 minutes | The price returns to VWAP in a trend and turns |
| Gap trading | 5 or 15 minutes | The stock opened at least 0.5% away from the last close, and the move continues or reverses |
| Scalping | 5 or 15 minutes | The 9-bar average crosses the 21-bar average on the same side as VWAP |
| Momentum | 5 or 15 minutes | The price breaks a 20-bar high on twice the usual volume |
| Mean reversion | 5 or 15 minutes | The price comes back inside the Bollinger bands after an extreme RSI |
| Trend pullback | 1 day | The price dips to the 20-day average in an uptrend |
| 20-day breakout | 1 day | The price closes above its 20-day high |
| Average crossover | 1 day | The 20-day average crosses above the 50-day average |
| Dip buying (RSI 2) | 1 day | The 2-day RSI falls below 10 above the 200-day average |
| Pivot points | 5 or 15 minutes | The price touches one of the levels from yesterday's prices and turns |
| MACD | 1 day | MACD crosses above its signal line, below zero and above the 200-day average |
| Ichimoku cloud | 1 day | The price ends a dip above the cloud |
| Fibonacci | 5 or 15 minutes, or 1 day | The price gives back half of a strong move and turns |
| Support & resistance | 5 or 15 minutes, or 1 day | The price touches a level where it turned at least twice before, and turns again |

Fibonacci shows one move at a time: the one that the setup came from, or without a setup the newest one in view. Its levels appear once a move's end is confirmed, four candles after its high or low, because nobody could have drawn them earlier. The same goes for support and resistance. MACD is drawn in its own area below the volume. The Ichimoku cloud ends at the newest candle.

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

The app has commands to search and open stocks, change the period, show a trading method, show or hide the averages and VWAP, measure a period, and draw or remove lines and text. With four charts, `chart` says which one a command is for. They are meant for an AI assistant, which is planned. The app does the calculations. No command can place orders, or read your Alpaca keys or positions.

While the app runs with `npm run dev`, other programs of yours on the same computer can use them:

```bash
npm run -s command
npm run -s command -- open_stock '{"symbol":"HALO"}'
npm run -s command -- set_layout '{"charts":4}'
npm run -s command -- show_method '{"method":"openingRange","chart":"all"}'
npm run -s command -- show_line '{"line":"all","show":"no"}'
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
