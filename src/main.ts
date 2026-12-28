import '@fontsource-variable/public-sans';
import './style.css';
import { commandRunner, createCommands } from './assistant';
import { StockChart } from './chart';
import { $, el, setText } from './dom';
import { DrawingTools, type Palette, type Tool } from './drawing-tools';
import { engine } from './engine';
import { compact, direction, money, price, signed } from './format';
import type { MethodPalette } from './method-layer';
import { Methods } from './methods';
import { positionResult, totalResult, type Result } from './positions';
import { CANDLE_NAMES, RANGES, candlesFor, rangeFor } from './ranges';
import { StockSearch } from './stock-search';
import { savedFor } from './storage';
import {
  DRAWING_COLORS, isIntraday, type DrawingColor, type MarketUpdate, type OverlayId, type Position, type Quote, type Range, type Source,
  type StockInfo, type Timeframe,
} from './types';

const stocks = new Map<string, StockInfo>();
let source: Source;
let saved = savedFor('');
let watchlist: string[] = [];
let positions: Position[] = [];
const quotes = new Map<string, Quote>();
let symbol = '';
let range: Range = '4h';
let timeframe: Timeframe = candlesFor(range, null);
let request = 0;
let chartId = 0;
/** Updates that arrived for a chart the window has not received yet. */
let early: MarketUpdate[] = [];
let hoverTime: number | undefined;

const chart = new StockChart($('chart'));
const cssVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const readPalette = (): Palette => ({
  green: cssVar('--draw-green'),
  red: cssVar('--draw-red'),
  black: cssVar('--ink'),
  surface: cssVar('--surface'),
});
const readMethodPalette = (): MethodPalette => ({
  fast: cssVar('--sma20'),
  slow: cssVar('--sma50'),
  edge: cssVar('--vwap'),
  good: cssVar('--draw-green'),
  bad: cssVar('--draw-red'),
  ink: cssVar('--ink'),
  surface: cssVar('--surface'),
});
let palette = readPalette();
let methodPalette = readMethodPalette();
// Before the drawing tools, so the user's drawings are painted on top.
const methods = new Methods(chart, () => methodPalette, {
  chartId: () => chartId,
  timeframe: () => timeframe,
  fitChart: async () => {
    const method = methods.active;
    const wanted = method ? rangeFor(method, range) : range;
    // Opening a chart tells the methods about it, unless it failed.
    if (wanted === range && candlesFor(wanted, method) === timeframe) await methods.chartChanged();
    else if (await showStock(symbol, wanted)) await methods.chartChanged();
  },
  sourceId: () => source.id,
  turnedOff: (method) => showNote(`${method.name} was turned off, because it ${method.timeframes.includes('1D') ? 'needs daily candles. Use it with 6M.' : 'does not work with daily candles. Use it with 1W or less.'}`),
  change: () => renderOverlays(),
  error: (reason) => showMessage(`Could not apply this method. ${describe(reason)}`),
});
const drawings = new DrawingTools($('chart'), chart, () => palette, {
  change: (list) => saved.saveDrawings(symbol, list),
  state: () => renderTools(),
});

let noteTimer = 0;

/** Something worth knowing that is not a problem. It goes away by itself. */
function showNote(text: string): void {
  showMessage(text);
  $('message').classList.add('note');
  noteTimer = window.setTimeout(() => showMessage(''), 7000);
}

function showMessage(text: string): void {
  clearTimeout(noteTimer);
  $('message').classList.remove('note');
  $('message').textContent = text;
  $('message').hidden = !text;
}

const describe = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Tells the engine which stocks matter most, because the live stream has a limit. */
function watchStocks(): void {
  const symbols = [symbol, ...watchlist, ...positions.map((p) => p.symbol)].filter(Boolean);
  void engine.watch([...new Set(symbols)]);
}

const REPLACED = 'Another chart was opened at the same time.';

/** Opens a chart and waits until it is shown. Problems are shown to the user and returned. */
async function showStock(nextSymbol: string, nextRange = range): Promise<string | null> {
  const nextTimeframe = candlesFor(nextRange, methods.active);
  const mine = ++request;
  $('chart').classList.add('loading');
  try {
    const data = await engine.openChart(nextSymbol, nextTimeframe, nextRange);
    if (mine !== request) return REPLACED;
    const changed = nextSymbol !== symbol;
    symbol = nextSymbol;
    range = nextRange;
    timeframe = nextTimeframe;
    chartId = data.id;
    chart.setData(data, timeframe);
    const missed = early;
    early = [];
    missed.forEach(applyUpdate);
    if (changed) {
      drawings.load(saved.drawings(symbol));
      watchStocks();
    }
    showMessage('');
    renderAll();
    await methods.chartChanged();
    return mine === request ? null : REPLACED;
  } catch (error) {
    if (mine !== request) return REPLACED;
    const problem = `Could not load ${nextSymbol}. ${describe(error)}`;
    showMessage(problem);
    return problem;
  } finally {
    if (mine === request) $('chart').classList.remove('loading');
  }
}

async function loadQuotes(symbols: string[]): Promise<void> {
  for (const quote of await engine.quotes(symbols)) quotes.set(quote.symbol, quote);
  refreshFigures.forEach((refresh) => refresh());
}

async function loadNames(symbols: string[]): Promise<void> {
  for (const stock of await engine.describe(symbols)) stocks.set(stock.symbol, stock);
}

function applyUpdate(update: MarketUpdate): void {
  for (const quote of update.quotes) quotes.set(quote.symbol, quote);
  if (!update.chart) return;
  if (update.chart.id === chartId) {
    // A new candle means that the one before it is finished.
    if (chart.update(update.chart)) void methods.refresh();
  } else if (update.chart.id > chartId) early.push({ ...update, quotes: [] });
}

let framePending = false;

/** Applies a price change now and refreshes the numbers once per screen frame at most. */
function onUpdate(update: MarketUpdate): void {
  setText($('status'), update.problem ? `Live prices are paused, reconnecting. ${update.problem}` : '');
  applyUpdate(update);
  if (framePending) return;
  framePending = true;
  requestAnimationFrame(() => {
    framePending = false;
    if (symbol) renderReadout(hoverTime);
    refreshFigures.forEach((refresh) => refresh());
  });
}

function renderAll(): void {
  renderRanges();
  renderOverlays();
  renderReadout();
  renderWatchlist();
  renderPositions();
}

function renderRanges(): void {
  $('ranges').replaceChildren(...RANGES.map(({ id, label }) => {
    const button = el('button', { type: 'button', textContent: id, title: label, onclick: () => void showStock(symbol, id) });
    button.setAttribute('aria-pressed', String(id === range));
    return button;
  }));
}

/** Methods bring their own lines, so these start hidden there. Each choice is kept for next time. */
const overlays: { id: OverlayId; label: string; alone: boolean; withMethod: boolean }[] = [
  { id: 'sma20', label: '20-bar average', alone: true, withMethod: false },
  { id: 'sma50', label: '50-bar average', alone: true, withMethod: false },
  { id: 'vwap', label: 'VWAP', alone: true, withMethod: false },
];

function renderOverlays(): void {
  const choice = methods.active ? 'withMethod' : 'alone';
  $('overlays').replaceChildren(...overlays.map((o) => {
    const unavailable = o.id === 'vwap' && !isIntraday(timeframe);
    chart.showOverlay(o.id, o[choice]);
    const box = el('input', {
      type: 'checkbox', checked: o[choice] && !unavailable, disabled: unavailable,
      onchange: () => { o[choice] = box.checked; chart.showOverlay(o.id, box.checked); },
    });
    const swatch = el('span', { className: `swatch ${o.id}` });
    return el('label', { title: unavailable ? 'VWAP starts anew every day, so it needs a range up to 1W' : '' }, box, swatch, o.label);
  }));
}

function renderReadout(time?: number): void {
  $('stock-title').replaceChildren(el('strong', { textContent: symbol }), ` ${stocks.get(symbol)?.name ?? ''}`,
    el('small', { textContent: CANDLE_NAMES[timeframe] }));
  const found = chart.barAt(time);
  if (!found) return;
  const { bar, previous } = found;
  const change = previous ? bar.close - previous.close : 0;
  const percent = previous ? (change / previous.close) * 100 : 0;
  const item = (label: string, value: string) => el('span', {}, `${label} `, el('b', { textContent: value }));
  $('readout').replaceChildren(
    el('span', { textContent: chart.formatBarTime(bar.time) }),
    item('Open', price.format(bar.open)),
    item('High', price.format(bar.high)),
    item('Low', price.format(bar.low)),
    item('Close', price.format(bar.close)),
    el('span', { className: direction(change), textContent: `${signed(change)} (${signed(percent)}%)` }),
    item('Volume', compact.format(bar.volume)),
  );
}

chart.api.subscribeCrosshairMove((e) => {
  hoverTime = e.time as number | undefined;
  if (symbol) renderReadout(hoverTime);
});

const ICONS: Record<Tool | 'find' | 'findTrend' | 'undo' | 'delete' | 'clear', string> = {
  select: 'M5 3l12 8-6 1-3 6z',
  trend: 'M4 17L16 5M4 17m-1.8 0a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0M16 5m-1.8 0a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0',
  level: 'M2 10h16',
  rect: 'M3 5h14v10H3z',
  text: 'M4 6V4h12v2M10 4v12M8 16h4',
  find: 'M2 4h16M2 16h16M3 13l4-6 4 5 3-5 3 4',
  findTrend: 'M2 13L17 4M3 18L18 9M4 14l4 0 3-5 4 2',
  undo: 'M7 4L3 8l4 4M3 8h9a5 5 0 0 1 0 10H9',
  delete: 'M4 6h12M8 6V4h4v2M6 6l1 11h6l1-11',
  clear: 'M4 4l12 12M16 4L4 16',
};

function renderTools(): void {
  type State = { pressed?: boolean; disabled?: boolean };
  const button = (icon: keyof typeof ICONS, name: string, hint: string, action: () => void, state: State = {}) => {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 20 20');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('d', ICONS[icon]);
    svg.append(path);
    const b = el('button', { type: 'button', title: hint, disabled: state.disabled ?? false, onclick: action }, svg, name);
    b.dataset.tool = icon;
    if (state.pressed !== undefined) b.setAttribute('aria-pressed', String(state.pressed));
    return b;
  };
  const tool = (id: Tool, name: string, hint: string) =>
    button(id, name, hint, () => drawings.setTool(id), { pressed: drawings.activeTool === id });
  /** One click chooses both the line and its color. */
  const line = (color: DrawingColor) => {
    const b = button('level', `${color[0]!.toUpperCase()}${color.slice(1)} line`, `Horizontal line in ${color}${color === drawings.activeColor ? ' (L)' : ''}`, () => {
      drawings.setTool('level');
      drawings.setColor(color);
    }, { pressed: drawings.activeTool === 'level' && drawings.activeColor === color });
    b.dataset.tool = `${color}-line`;
    b.classList.add(color);
    return b;
  };
  const colors = el('div', { className: 'colors' }, 'Color', ...DRAWING_COLORS.map((color) => {
    const b = el('button', { type: 'button', title: `Draw in ${color}, or change the selected drawing`, className: color, onclick: () => drawings.setColor(color) });
    b.dataset.tool = color;
    b.setAttribute('aria-label', `Draw in ${color}`);
    b.setAttribute('aria-pressed', String(drawings.activeColor === color));
    return b;
  }));
  colors.setAttribute('role', 'group');
  colors.setAttribute('aria-label', 'Drawing color');

  // Rebuilding the buttons would drop the keyboard focus, so it is put back.
  const active = document.activeElement;
  const focused = active instanceof HTMLElement && active.closest('#tools') ? active.dataset.tool : undefined;
  $('tools').replaceChildren(
    ...DRAWING_COLORS.map(line),
    tool('select', 'Select', 'Select and move (V)'),
    tool('trend', 'Slope', 'Line between two points (T)'),
    tool('rect', 'Box', 'Rectangle (R)'),
    tool('text', 'Text', 'Write on the chart (N)'),
    button('find', 'Auto levels', 'Draw support and resistance where the price has turned around before', () => void findLevels()),
    button('findTrend', 'Auto trend', 'Draw trend lines along the lows and highs', () => void findTrendLines()),
    colors,
    button('undo', 'Undo', 'Undo (Ctrl+Z)', () => drawings.undo(), { disabled: !drawings.canUndo }),
    button('delete', 'Delete', 'Delete the selected drawing (Delete)', () => drawings.removeSelected(), { disabled: !drawings.hasSelection }),
    button('clear', 'Clear all', 'Remove all drawings on this stock', () => drawings.clear(), { disabled: !drawings.count }),
  );
  if (focused) $('tools').querySelector<HTMLElement>(`[data-tool="${focused}"]`)?.focus();
}

async function findLevels(): Promise<void> {
  try {
    const levels = await engine.findLevels(chartId);
    if (levels) drawings.showLevels(levels);
  } catch (error) {
    showMessage(`Could not find levels. ${describe(error)}`);
  }
}

async function findTrendLines(): Promise<void> {
  try {
    const lines = await engine.findTrendLines(chartId);
    if (!lines) return;
    drawings.showTrendLines(lines);
    showMessage(lines.length ? '' : 'No trend line fits this chart: every line through its turning points has been broken.');
  } catch (error) {
    showMessage(`Could not find trend lines. ${describe(error)}`);
  }
}

const TOOL_KEYS: Record<string, Tool> = { v: 'select', t: 'trend', l: 'level', r: 'rect', n: 'text' };

window.addEventListener('keydown', (e) => {
  if ((e.target as HTMLElement).closest?.('input, textarea, select')) return;
  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 'z') {
    e.preventDefault();
    drawings.undo();
  } else if (e.ctrlKey || e.metaKey || e.altKey) {
    return;
  } else if (e.key === 'Delete' || e.key === 'Backspace') {
    drawings.removeSelected();
  } else if (e.key === 'Escape') {
    drawings.setTool('select');
  } else {
    const tool = TOOL_KEYS[e.key.toLowerCase()];
    if (!tool) return;
    // Otherwise the letter would also be typed into a text box that opens now.
    e.preventDefault();
    drawings.setTool(tool);
  }
});

/** Updates the numbers in a list in place, so live prices never disturb a click or keyboard focus. */
const refreshFigures = new Map<'watchlist' | 'positions', () => void>();

function renderWatchlist(): void {
  refreshFigures.delete('watchlist');
  if (!watchlist.length) {
    $('watchlist').replaceChildren(el('li', { className: 'empty', textContent: 'Search for a stock above to follow it here.' }));
    return;
  }
  const refreshers: (() => void)[] = [];
  $('watchlist').replaceChildren(...watchlist.map((s) => {
    const last = el('span');
    const change = el('small');
    refreshers.push(() => {
      const quote = quotes.get(s);
      const percent = quote ? ((quote.price - quote.previousClose) / quote.previousClose) * 100 : 0;
      setText(last, quote ? price.format(quote.price) : 'No price');
      setText(change, quote ? `${signed(percent)}%` : '', direction(percent));
    });
    const open = el('button', { type: 'button', className: 'row', onclick: () => void showStock(s) },
      el('span', { className: 'name' }, el('strong', { textContent: s }), el('small', { textContent: stocks.get(s)?.name ?? '' })),
      el('span', { className: 'figures' }, last, change),
    );
    if (s === symbol) open.setAttribute('aria-current', 'true');
    const remove = el('button', {
      type: 'button', className: 'remove', title: `Remove ${s} from watchlist`, textContent: '×',
      onclick: () => {
        watchlist = watchlist.filter((x) => x !== s);
        saved.saveWatchlist(watchlist);
        watchStocks();
        renderWatchlist();
      },
    });
    remove.setAttribute('aria-label', `Remove ${s} from watchlist`);
    return el('li', {}, open, remove);
  }));
  const refresh = () => refreshers.forEach((r) => r());
  refreshFigures.set('watchlist', refresh);
  refresh();
}

/** Finds one stock by its exact symbol, or if there is only one query, by name. */
async function findStock(query: string, exact: boolean): Promise<StockInfo | undefined> {
  const matches = await engine.search(query);
  return matches.find((m) => m.symbol.toLowerCase() === query.toLowerCase()) ?? (exact ? undefined : matches[0]);
}

const notFound = (missing: string[]) => source.id === 'sample'
  ? `No sample stock matches ${missing.join(', ')}. Real stocks need the Alpaca connection.`
  : `No stock found for ${missing.join(', ')}. Only stocks on US exchanges are available.`;

/** Adds stocks to the watchlist, and opens the chart if it is a single one. */
async function addStocks(added: StockInfo[]): Promise<void> {
  added.forEach((s) => stocks.set(s.symbol, s));
  watchlist = [...new Set([...watchlist, ...added.map((s) => s.symbol)])];
  saved.saveWatchlist(watchlist);
  watchStocks();
  renderWatchlist();
  await Promise.all([
    loadQuotes(added.map((s) => s.symbol)),
    added.length === 1 ? showStock(added[0]!.symbol) : undefined,
  ]);
}

const stockSearch = new StockSearch({
  find: engine.search,
  listed: (s) => watchlist.includes(s),
  note: () => source.id === 'sample'
    ? el('span', {}, 'These companies are invented. ',
      el('button', { type: 'button', textContent: 'Connect Alpaca', onclick: () => { stockSearch.close(); $('source').click(); } }),
      ' to find real ones, such as Broadcom or Visa. It is free.')
    : null,
  pick: (stock) => addStocks([stock]),
  submit: async (text) => {
    const queries = text.split(',').map((q) => q.trim()).filter(Boolean);
    const found = await Promise.all(queries.map((q) => findStock(q, queries.length > 1)));
    const added = found.filter((s) => s !== undefined);
    const missing = queries.filter((_, i) => !found[i]);
    if (added.length) await addStocks(added);
    return { left: missing.join(', '), problem: missing.length ? notFound(missing) : '' };
  },
});

function renderPositions(): void {
  refreshFigures.delete('positions');
  $('add-position-button').textContent = `Add ${symbol} position`;
  if (!positions.length) {
    $('positions').replaceChildren(el('p', { className: 'empty', textContent: 'Enter what you bought to track profit and loss.' }));
    return;
  }
  const refreshers: (() => void)[] = [];
  /** The value and profit cells of one row, filled in by `result` on every refresh. */
  const cells = (result: () => Result | undefined) => {
    const value = el('td');
    const profit = el('span');
    const percent = el('small');
    refreshers.push(() => {
      const r = result();
      setText(value, r ? money.format(r.value) : 'No price');
      setText(profit, r ? signed(r.profit) : '', direction(r?.profit ?? 0));
      setText(percent, r ? `${signed(r.percent)}%` : '', direction(r?.profit ?? 0));
    });
    return [value, el('td', {}, profit, percent)];
  };
  const row = (p: Position) => {
    const remove = el('button', {
      type: 'button', className: 'remove', textContent: '×', title: `Remove ${p.symbol} position`,
      onclick: () => savePositions(positions.filter((x) => x.id !== p.id)),
    });
    remove.setAttribute('aria-label', `Remove ${p.symbol} position`);
    return el('tr', {},
      el('td', {}, el('strong', { textContent: p.symbol }),
        el('small', { textContent: `${p.shares.toLocaleString('en-US')} at ${price.format(p.buyPrice)}` })),
      ...cells(() => {
        const quote = quotes.get(p.symbol);
        return quote && positionResult(p, quote.price);
      }),
      el('td', {}, remove));
  };
  const total = () => totalResult(positions, new Map([...quotes].map(([s, q]) => [s, q.price])));
  $('positions').replaceChildren(el('table', {},
    el('thead', {}, el('tr', {},
      el('th', { textContent: 'Stock' }), el('th', { textContent: 'Value' }),
      el('th', { textContent: 'Profit' }), el('th', {}, el('span', { className: 'sr-only', textContent: 'Remove' })))),
    el('tbody', {}, ...positions.map(row)),
    el('tfoot', {}, el('tr', {}, el('td', { textContent: 'Total' }), ...cells(total), el('td'))),
  ));
  const refresh = () => refreshers.forEach((r) => r());
  refreshFigures.set('positions', refresh);
  refresh();
}

function savePositions(next: Position[]): void {
  positions = next;
  saved.savePositions(positions);
  watchStocks();
  renderPositions();
}

$<HTMLFormElement>('add-position').addEventListener('submit', async (e) => {
  e.preventDefault();
  const form = e.currentTarget as HTMLFormElement;
  const data = new FormData(form);
  const shares = Number(data.get('shares'));
  const buyPrice = Number(data.get('buyPrice'));
  if (!(shares > 0) || !(buyPrice > 0)) return;
  const position = { id: crypto.randomUUID(), symbol, shares, buyPrice };
  savePositions([...positions, position]);
  form.reset();
  if (!quotes.has(position.symbol)) await loadQuotes([position.symbol]).catch(() => {});
});

matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
  palette = readPalette();
  methodPalette = readMethodPalette();
  chart.applyTheme();
});

/** Loads the lists that belong to a price source and shows its first stock. */
async function useSource(next: Source): Promise<void> {
  source = next;
  saved = savedFor(source.id);
  watchlist = saved.watchlist() ?? source.starterSymbols;
  positions = saved.positions();
  symbol = '';
  quotes.clear();
  setText($('status'), '');
  stockSearch.clear();
  $('source').textContent = source.label;
  $('source').title = 'Change the price source';
  $('source').classList.toggle('is-sample', source.id === 'sample');

  const listed = [...new Set([...watchlist, ...positions.map((p) => p.symbol)])];
  await loadNames(listed);
  renderWatchlist();
  watchStocks();
  const first = listed[0] ?? source.starterSymbols[0];
  await Promise.all([
    first ? showStock(first) : undefined,
    loadQuotes(listed).catch((error) => showMessage(`Could not load prices. ${describe(error)}`)),
  ]);
  if (source.warning) showMessage(source.warning);
}

$('about').addEventListener('click', () => $<HTMLDialogElement>('about-dialog').showModal());

const dialog = $<HTMLDialogElement>('source-dialog');
const keyBox = $<HTMLInputElement>('alpaca-key');
const secretBox = $<HTMLInputElement>('alpaca-secret');

$('source').addEventListener('click', () => {
  const connected = source.id === 'alpaca';
  setText($('source-description'), `Now in use: ${source.label}. ${source.description}`);
  setText($('alpaca-error'), '');
  $('alpaca-connect').hidden = connected;
  $('alpaca-submit').hidden = connected;
  $('alpaca-disconnect').hidden = !connected;
  dialog.showModal();
});

$('source-close').addEventListener('click', () => dialog.close());
dialog.addEventListener('close', () => {
  keyBox.value = '';
  secretBox.value = '';
});

/** Runs a change of price source with the dialog's buttons locked, and closes it if that worked. */
async function changeSource(change: () => Promise<Source>): Promise<void> {
  const buttons = [$<HTMLButtonElement>('alpaca-submit'), $<HTMLButtonElement>('alpaca-disconnect')];
  buttons.forEach((b) => { b.disabled = true; });
  setText($('alpaca-error'), '');
  try {
    const next = await change();
    dialog.close();
    await useSource(next);
  } catch (error) {
    setText($('alpaca-error'), describe(error));
  } finally {
    buttons.forEach((b) => { b.disabled = false; });
  }
}

$('alpaca-form').addEventListener('submit', (e) => {
  e.preventDefault();
  if (!keyBox.value.trim() || !secretBox.value.trim()) {
    setText($('alpaca-error'), 'Enter both the key and the secret.');
    return;
  }
  void changeSource(() => engine.connectAlpaca(keyBox.value, secretBox.value));
});

$('alpaca-disconnect').addEventListener('click', () => void changeSource(engine.disconnectAlpaca));

/** The sample data, for when the saved connection does not work. Nothing pretends to be real. */
const SAMPLE: Source = {
  id: 'sample',
  label: 'Sample data',
  description: 'Invented companies and prices.',
  starterSymbols: ['NRDV', 'HALO', 'KEST', 'BRUN', 'TILT'],
  warning: null,
};

/** Lets an assistant work with the app. So far only development builds pass on commands. */
const runCommand = () => commandRunner(createCommands({
  chart, drawings, methods,
  state: () => ({
    symbol, range, timeframe, chartId, watchlist, name: stocks.get(symbol)?.name ?? '', source: source.label,
  }),
  quote: (s) => quotes.get(s),
  open: async (nextSymbol, nextRange) => {
    if (!stocks.has(nextSymbol)) await loadNames([nextSymbol]);
    const problem = await showStock(nextSymbol, nextRange);
    if (problem) throw new Error(problem);
  },
  addToWatchlist: async (stock) => {
    await addStocks([stock]);
    if (symbol !== stock.symbol) throw new Error(`${stock.symbol} is on the watchlist, but its chart could not be opened.`);
  },
}));

async function start(): Promise<void> {
  renderTools();
  await methods.load();
  let first: Source;
  try {
    first = await engine.start();
  } catch (error) {
    first = { ...SAMPLE, warning: `Could not connect to Alpaca, so this is sample data. ${describe(error)} Restart the app to try again.` };
  }
  await useSource(first);
  await engine.subscribe(onUpdate);
  await engine.serveCommands(runCommand());
}

start().catch((error) => showMessage(`Stock View could not start. ${describe(error)}`));
