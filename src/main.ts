import '@fontsource-variable/public-sans';
import './style.css';
import { commandRunner, createCommands } from './assistant';
import { $, el, setText } from './dom';
import { startDrag } from './drag';
import type { Palette, Tool } from './drawing-tools';
import { engine } from './engine';
import { describe, direction, inWholeCurrency, money, quoted, signed, wholeCurrency } from './format';
import type { MethodPalette } from './method-layer';
import { MethodList } from './methods';
import { Pane } from './pane';
import { positionResult, totalResult, type Result } from './positions';
import { CANDLE_NAMES, RANGES } from './ranges';
import { StockSearch } from './stock-search';
import { savedFor, type Layout } from './storage';
import {
  DRAWING_COLORS, type DrawingColor, type MarketUpdate, type MethodInfo, type OverlayId, type Position, type Quote,
  type Range, type Source, type StockInfo,
} from './types';

const stocks = new Map<string, StockInfo>();
const currencyOf = (symbol: string) => stocks.get(symbol)?.currency ?? 'USD';
let source: Source;
let saved = savedFor('');
let watchlist: string[] = [];
let positions: Position[] = [];
const quotes = new Map<string, Quote>();
/** Methods bring their own lines, so these start hidden there. Each choice counts for all charts. */
const defaultOverlays = (): Layout['overlays'] => ({
  sma20: { alone: true, withMethod: false },
  sma50: { alone: true, withMethod: false },
  vwap: { alone: true, withMethod: false },
});
const OVERLAY_NAMES: Record<OverlayId, string> = { sma20: '20-bar average', sma50: '50-bar average', vwap: 'VWAP' };

let overlays = defaultOverlays();
/** Method lines that are switched off. */
const hidden = new Set<string>();

const cssVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const readPalette = (): Palette => ({
  green: cssVar('--draw-green'),
  red: cssVar('--draw-red'),
  black: cssVar('--ink'),
  surface: cssVar('--surface'),
});
const readMethodPalette = (): MethodPalette => ({
  fast: cssVar('--fast'),
  slow: cssVar('--slow'),
  edge: cssVar('--vwap'),
  average20: cssVar('--sma20'),
  average50: cssVar('--sma50'),
  vwap: cssVar('--vwap'),
  end: cssVar('--ink'),
  stop: cssVar('--draw-red'),
  guide: cssVar('--ink-soft'),
  cloud: cssVar('--ink-soft'),
  good: cssVar('--draw-green'),
  bad: cssVar('--draw-red'),
  ink: cssVar('--ink'),
  surface: cssVar('--surface'),
});
let palette = readPalette();
let methodPalette = readMethodPalette();
/** One chart alone, or all four in a two by two grid. */
let count: Layout['count'] = 1;
/** Whether the four charts share one period and method. */
let alike = false;

/** In the order they are shown: top left, top right, bottom left, bottom right. */
let panes: readonly Pane[] = [0, 1, 2, 3].map((slot) => new Pane(slot, {
  palette: () => palette,
  methodPalette: () => methodPalette,
  sourceId: () => source.id,
  stockName: (s) => stocks.get(s)?.name ?? '',
  currency: currencyOf,
  quote: (s) => quotes.get(s),
  drawings: (s) => saved.drawings(s),
  saveDrawings: (pane, list) => {
    saved.saveDrawings(pane.symbol, list);
    panes.filter((p) => p !== pane && p.symbol === pane.symbol).forEach((p) => p.drawings.load(list));
  },
  overlay: (id, withMethod) => overlays[id][withMethod ? 'withMethod' : 'alone'],
  hidden,
  hiddenChanged: () => {
    panes.forEach((p) => p.methods.renderPanel());
    saveLayout();
  },
  opened: async (pane) => {
    if (pane === active) renderAll();
    watchStocks();
    saveLayout();
    const { symbol } = pane;
    if (!quotes.has(symbol)) void loadQuotes([symbol]).catch(() => {});
    if (stocks.has(symbol)) return;
    await loadNames([symbol]);
    pane.renderTitle();
  },
  methodChanged: (pane) => {
    if (pane === active) renderMethod();
    saveLayout();
  },
  toolsChanged: (pane) => { if (pane === active) renderTools(); },
  used: activate,
  enlarge: (pane) => {
    if (count === 1) return;
    activate(pane);
    void setCount(1);
  },
  grabbed: (pane, e) => {
    if (count === 1) return;
    startDrag(e, shown, {
      label: pane.target,
      describe: (other) => (other === pane ? null : `Swap ${pane.target} and ${other.target}`),
      drop: (other) => swapCharts(pane, other),
    });
  },
  closeMethod: (pane) => void showMethod(null, pane),
}));
/** The chart that the buttons, tools and lists work on. */
let active: Pane = panes[0]!;
$('charts').replaceChildren(...panes.map((p) => p.element));

const shown = () => (count === 4 ? panes : [active]);

/** The charts that a new period or method is meant for. */
const affected = (pane: Pane) => (alike ? shown() : [pane]);

function activate(pane: Pane): void {
  if (pane === active) return;
  const before = active;
  active = pane;
  pane.drawings.takeOver(before.drawings);
  renderLayout();
  renderAll();
  saveLayout();
}

/** Two charts change places, and keep everything they show. */
function swapCharts(a: Pane, b: Pane): void {
  if (a === b) return;
  panes = panes.map((p) => (p === a ? b : p === b ? a : p));
  panes.forEach((p, place) => { p.place = place; });
  $('charts').replaceChildren(...panes.map((p) => p.element));
  // A chart that moves away from under the mouse does not notice that the mouse has left.
  panes.forEach((p) => p.clearHover());
  saveLayout();
}

/** Lets a stock from a list be dropped on a chart. */
function dragStock(e: PointerEvent, stock: string, show: (pane: Pane) => void): void {
  // A stock that is visible already moves instead of being shown twice.
  const at = () => shown().find((p) => p.target === stock);
  startDrag(e, shown, {
    label: stock,
    describe: (pane) => {
      if (pane.target === stock) return null;
      return at() ? `Swap ${stock} and ${pane.target}` : `Show ${stock} here`;
    },
    drop: (pane) => {
      const from = at();
      if (from) swapCharts(from, pane);
      activate(from ?? pane);
      if (!from) show(pane);
    },
  });
}

async function showRange(range: Range, pane = active): Promise<void> {
  await Promise.all(affected(pane).map((p) => p.target && p.open(p.target, range)));
}

async function showMethod(method: MethodInfo | null, pane = active): Promise<void> {
  await Promise.all(affected(pane).map((p) => p.methods.show(method)));
}

const methodList = new MethodList((method) => void showMethod(method === active.methods.active ? null : method));

/** Gives the other charts the period and method of the one in use. */
async function matchCharts(): Promise<void> {
  const { range, methods: { active: method } } = active;
  await Promise.all(shown().map(async (p) => {
    if (p === active || (p.range === range && p.methods.active === method)) return;
    p.methods.prepare(method);
    await p.open(p.target, range);
  }));
}

async function setAlike(on: boolean): Promise<void> {
  alike = on;
  renderLayout();
  saveLayout();
  if (on) await matchCharts();
}

/** Switches between one chart and four, and waits until all of them are shown. */
async function setCount(next: Layout['count']): Promise<void> {
  count = next;
  renderLayout();
  saveLayout();
  if (count === 1) return;
  const free = [...watchlist, ...source.starterSymbols].filter((s) => !panes.some((p) => p.target === s));
  for (const pane of panes) {
    // The first time, the next stocks on the watchlist fill the empty places.
    if (!pane.target) pane.prepare(free.shift() ?? active.target, active.range, active.methods.active);
  }
  await openCharts();
  if (alike) await matchCharts();
}

/** Loads the charts that are visible but not open yet. */
async function openCharts(): Promise<void> {
  const waiting = shown().filter((p) => p.target && !p.symbol);
  const symbols = waiting.map((p) => p.target);
  await loadNames(symbols.filter((s) => !stocks.has(s)));
  waiting.forEach((p) => p.renderTitle());
  watchStocks();
  await Promise.all(waiting.map(async (p) => {
    await p.visible();
    await p.open(p.target);
  }));
}

function saveLayout(): void {
  saved.saveLayout({
    count, alike, overlays,
    active: active.place,
    charts: panes.map((p) => ({ symbol: p.target, range: p.range, method: p.methods.currentId })),
    hidden: [...hidden],
  });
}

function renderLayout(): void {
  $('charts').classList.toggle('four', count === 4);
  const visible = shown();
  for (const pane of panes) {
    pane.element.hidden = !visible.includes(pane);
    pane.element.classList.toggle('active', pane === active);
  }
  $('layout').replaceChildren(...([1, 4] as const).map((n) => {
    const button = el('button', {
      type: 'button', textContent: n === 1 ? '1 chart' : '4 charts', onclick: () => { if (n !== count) void setCount(n); },
      title: n === 1 ? 'Show only the chart in use' : 'Show four charts side by side',
    });
    button.setAttribute('aria-pressed', String(n === count));
    return button;
  }));
  $('alike-choice').hidden = count === 1;
  $<HTMLInputElement>('alike').checked = alike;
}

$('alike').addEventListener('change', () => void setAlike($<HTMLInputElement>('alike').checked));

const showMessage = (text: string) => active.showMessage(text);

/** Tells the engine which stocks matter most, because the live stream has a limit. */
function watchStocks(): void {
  const symbols = [active, ...panes].map((p) => p.target);
  symbols.push(...watchlist, ...positions.map((p) => p.symbol));
  void engine.watch([...new Set(symbols.filter(Boolean))]);
}

async function loadQuotes(symbols: string[]): Promise<void> {
  for (const quote of await engine.quotes(symbols)) quotes.set(quote.symbol, quote);
  refreshFigures.forEach((refresh) => refresh());
  shown().forEach((p) => p.renderFigures());
}

async function loadNames(symbols: string[]): Promise<void> {
  for (const stock of await engine.describe(symbols)) stocks.set(stock.symbol, stock);
}

function applyUpdate(update: MarketUpdate): void {
  for (const quote of update.quotes) quotes.set(quote.symbol, quote);
  for (const tail of update.charts) panes.find((p) => p.slot === tail.slot)?.update(tail);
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
    shown().forEach((p) => p.renderFigures());
    refreshFigures.forEach((refresh) => refresh());
  });
}

function renderAll(): void {
  renderRanges();
  renderMethod();
  renderWatchlist();
  renderPositions();
}

function renderRanges(): void {
  $('ranges').replaceChildren(...RANGES.map(({ id, label }) => {
    const button = el('button', { type: 'button', textContent: id, title: label, onclick: () => void showRange(id) });
    button.setAttribute('aria-pressed', String(id === active.range));
    return button;
  }));
}

function overlaysChanged(): void {
  panes.forEach((p) => p.showOverlays());
  saveLayout();
}

/** Shows or hides lines on every chart, with a method and without one. */
function setOverlays(ids: readonly OverlayId[], on: boolean): void {
  for (const id of ids) overlays[id] = { alone: on, withMethod: on };
  overlaysChanged();
  renderMethod();
}

/** The parts outside the charts that depend on the method of the chart in use. */
function renderMethod(): void {
  methodList.mark(active.methods.active);
  const choice = active.methods.active ? 'withMethod' : 'alone';
  $('overlays').replaceChildren(...(Object.keys(OVERLAY_NAMES) as OverlayId[]).map((id) => {
    const unavailable = id === 'vwap' && !active.hasVwap;
    const box = el('input', {
      type: 'checkbox', checked: overlays[id][choice] && !unavailable, disabled: unavailable,
      onchange: () => {
        overlays[id][choice] = box.checked;
        overlaysChanged();
      },
    });
    const swatch = el('span', { className: `swatch ${id}` });
    return el('label', { title: unavailable ? 'VWAP starts anew every day, so it needs a range up to 1W' : `Calculated from ${CANDLE_NAMES[active.timeframe].toLowerCase()}` }, box, swatch, OVERLAY_NAMES[id]);
  }));
}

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
  const { drawings } = active;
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
  const focus = document.activeElement;
  const focused = focus instanceof HTMLElement && focus.closest('#tools') ? focus.dataset.tool : undefined;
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
  const pane = active;
  try {
    const levels = await engine.findLevels(pane.chartId);
    if (levels) pane.drawings.showLevels(levels);
  } catch (error) {
    pane.showMessage(`Could not find levels. ${describe(error)}`);
  }
}

async function findTrendLines(): Promise<void> {
  const pane = active;
  try {
    const lines = await engine.findTrendLines(pane.chartId);
    if (!lines) return;
    pane.drawings.showTrendLines(lines);
    pane.showMessage(lines.length ? '' : 'No trend line fits this chart: every line through its turning points has been broken.');
  } catch (error) {
    pane.showMessage(`Could not find trend lines. ${describe(error)}`);
  }
}

const TOOL_KEYS: Record<string, Tool> = { v: 'select', t: 'trend', l: 'level', r: 'rect', n: 'text' };

window.addEventListener('keydown', (e) => {
  if ((e.target as HTMLElement).closest?.('input, textarea, select')) return;
  const { drawings } = active;
  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 'z') {
    e.preventDefault();
    drawings.undo();
  } else if (e.ctrlKey || e.metaKey || e.altKey) {
    return;
  } else if (e.key === 'Delete' || e.key === 'Backspace') {
    drawings.removeSelected();
  } else if (e.key === 'Escape') {
    drawings.setTool('select');
  } else if (count === 4 && /^[1-4]$/.test(e.key)) {
    activate(panes[Number(e.key) - 1]!);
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
      setText(last, quote ? quoted(quote.price, currencyOf(s), quote.decimals) : 'No price');
      setText(change, quote ? `${signed(percent)}%` : '', direction(percent));
    });
    const open = el('button', { type: 'button', className: 'row', title: 'Click to show it on the chart in use, or drag it onto a chart',
      onclick: () => void active.open(s) },
      el('span', { className: 'name' }, el('strong', { textContent: s }), el('small', { textContent: stocks.get(s)?.name ?? '' })),
      el('span', { className: 'figures' }, last, change),
    );
    open.addEventListener('pointerdown', (e) => dragStock(e, s, (pane) => void pane.open(s)));
    if (s === active.symbol) open.setAttribute('aria-current', 'true');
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

const NOT_COVERED = 'Swiss stocks, such as Nestlé, are not available.';

const notFound = (missing: string[]) => source.id === 'sample'
  ? `No sample stock matches ${missing.join(', ')}. Real stocks need the Alpaca connection.`
  : `No stock found for ${missing.join(', ')}.${source.europe ? ` ${NOT_COVERED}` : ' Only US stocks are available. For European ones, click Alpaca at the top right.'}`;

/** Adds stocks to the watchlist, and opens the chart if it is a single one. */
async function addStocks(added: StockInfo[], pane = active): Promise<void> {
  added.forEach((s) => stocks.set(s.symbol, s));
  watchlist = [...new Set([...watchlist, ...added.map((s) => s.symbol)])];
  saved.saveWatchlist(watchlist);
  watchStocks();
  renderWatchlist();
  await Promise.all([
    loadQuotes(added.map((s) => s.symbol)),
    added.length === 1 ? pane.open(added[0]!.symbol) : undefined,
  ]);
}

const stockSearch = new StockSearch({
  find: engine.search,
  listed: (s) => watchlist.includes(s),
  note: (found) => source.id === 'sample'
    ? el('span', {}, 'These companies are invented. ',
      el('button', { type: 'button', textContent: 'Connect Alpaca', onclick: () => { stockSearch.close(); $('source').click(); } }),
      ' to find real ones, such as Broadcom or Visa. It is free.')
    : source.europe ? (found ? null : el('span', { textContent: NOT_COVERED })) : el('span', {}, 'These are US stocks. ',
      el('button', { type: 'button', textContent: 'Add European ones', onclick: () => { stockSearch.close(); $('source').click(); } }),
      ', such as Siemens or E.ON. It is free.'),
  pick: (stock) => addStocks([stock]),
  drag: (stock, e) => dragStock(e, stock.symbol, (pane) => {
    stockSearch.clear();
    void addStocks([stock], pane);
  }),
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
  $('add-position-button').textContent = `Add ${active.symbol} position`;
  if (!positions.length) {
    $('positions').replaceChildren(el('p', { className: 'empty', textContent: 'Enter what you bought to track profit and loss.' }));
    return;
  }
  const refreshers: (() => void)[] = [];
  /** The value and profit cells of one row, filled in by `result` on every refresh. */
  const cells = (currency: string, result: () => Result | undefined) => {
    const value = el('td');
    const profit = el('span');
    const percent = el('small');
    refreshers.push(() => {
      const r = result();
      setText(value, r ? money(r.value, currency) : 'No price');
      setText(profit, r ? signed(inWholeCurrency(r.profit, currency)) : '', direction(r?.profit ?? 0));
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
        el('small', { textContent: `${p.shares.toLocaleString('en-US')} at ${quoted(p.buyPrice, currencyOf(p.symbol), quotes.get(p.symbol)?.decimals)}` })),
      ...cells(currencyOf(p.symbol), () => {
        const quote = quotes.get(p.symbol);
        return quote && positionResult(p, quote.price);
      }),
      el('td', {}, remove));
  };
  /** Different currencies are not added up, because that would need exchange rates. */
  const currencies = [...new Set(positions.map((p) => wholeCurrency(currencyOf(p.symbol))))];
  const total = (currency: string) => () => totalResult(
    positions.filter((p) => wholeCurrency(currencyOf(p.symbol)) === currency)
      .map((p) => ({ ...p, buyPrice: inWholeCurrency(p.buyPrice, currencyOf(p.symbol)) })),
    new Map([...quotes].map(([s, q]) => [s, inWholeCurrency(q.price, currencyOf(s))])),
  );
  $('positions').replaceChildren(el('table', {},
    el('thead', {}, el('tr', {},
      el('th', { textContent: 'Stock' }), el('th', { textContent: 'Value' }),
      el('th', { textContent: 'Profit' }), el('th', {}, el('span', { className: 'sr-only', textContent: 'Remove' })))),
    el('tbody', {}, ...positions.map(row)),
    el('tfoot', {}, ...currencies.map((c) => el('tr', {},
      el('td', { textContent: currencies.length > 1 ? `Total ${c}` : 'Total' }), ...cells(c, total(c)), el('td')))),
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
  if (!active.symbol) return;
  const position = { id: crypto.randomUUID(), symbol: active.symbol, shares, buyPrice };
  savePositions([...positions, position]);
  form.reset();
  if (!quotes.has(position.symbol)) await loadQuotes([position.symbol]).catch(() => {});
});

matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
  palette = readPalette();
  methodPalette = readMethodPalette();
  panes.forEach((p) => { p.chart.applyTheme(); p.methods.renderPanel(); });
});

/** Brings back what the window showed last time. Charts that were never used stay empty. */
function restoreLayout(): void {
  const layout = saved.layout();
  count = layout.count === 4 ? 4 : 1;
  alike = layout.alike === true;
  overlays = { ...defaultOverlays(), ...layout.overlays };
  hidden.clear();
  layout.hidden?.forEach((name) => hidden.add(name));
  active = panes[layout.active ?? 0] ?? panes[0]!;
  for (const pane of panes) {
    const { symbol = '', range, method = null } = layout.charts?.[pane.place] ?? {};
    pane.prepare(symbol, RANGES.find((r) => r.id === range)?.id ?? '4h', methodList.find(method));
  }
  if (!active.target) active.prepare(watchlist[0] ?? positions[0]?.symbol ?? source.starterSymbols[0] ?? '', '4h', null);
  renderLayout();
}

/** Loads the lists that belong to a price source, and shows the charts used there last. */
async function useSource(next: Source): Promise<void> {
  source = next;
  saved = savedFor(source.id);
  watchlist = saved.watchlist() ?? source.starterSymbols;
  positions = saved.positions();
  quotes.clear();
  setText($('status'), '');
  stockSearch.clear();
  $('source').textContent = source.label;
  $('source').title = 'Change the price source';
  $('source').classList.toggle('is-sample', source.id === 'sample');
  $('europe-credit').hidden = !source.europe;

  const listed = [...new Set([...watchlist, ...positions.map((p) => p.symbol)])];
  await loadNames(listed);
  restoreLayout();
  renderAll();
  await Promise.all([
    openCharts(),
    loadQuotes(listed).catch((error) => showMessage(`Could not load prices. ${describe(error)}`)),
  ]);
  if (source.warning) showMessage(source.warning);
}

$('about').addEventListener('click', () => $<HTMLDialogElement>('about-dialog').showModal());

const dialog = $<HTMLDialogElement>('source-dialog');
const keyBox = $<HTMLInputElement>('alpaca-key');
const secretBox = $<HTMLInputElement>('alpaca-secret');
const europeKeyBox = $<HTMLInputElement>('europe-key');

$('source').addEventListener('click', () => {
  const connected = source.id === 'alpaca';
  setText($('source-description'), `Now in use: ${source.label}. ${source.description}`);
  setText($('alpaca-error'), '');
  $('alpaca-connect').hidden = connected;
  $('alpaca-submit').hidden = connected;
  $('alpaca-disconnect').hidden = !connected;
  $('europe').hidden = !connected;
  $('europe-connect').hidden = source.europe;
  $('europe-submit').hidden = source.europe;
  $('europe-disconnect').hidden = !source.europe;
  dialog.showModal();
});

$('source-close').addEventListener('click', () => dialog.close());
dialog.addEventListener('close', () => {
  keyBox.value = '';
  secretBox.value = '';
  europeKeyBox.value = '';
});

/** Runs a change of price source with the dialog's buttons locked, and closes it if that worked. */
async function changeSource(change: () => Promise<Source>): Promise<void> {
  const buttons = ['alpaca-submit', 'alpaca-disconnect', 'europe-submit', 'europe-disconnect'].map((id) => $<HTMLButtonElement>(id));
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
  if (source.id === 'alpaca') {
    if (source.europe) return;
    if (!europeKeyBox.value.trim()) return setText($('alpaca-error'), 'Enter your Sparcero token.');
    return void changeSource(() => engine.connectEurope(europeKeyBox.value));
  }
  if (!keyBox.value.trim() || !secretBox.value.trim()) {
    setText($('alpaca-error'), 'Enter both the key and the secret.');
    return;
  }
  void changeSource(() => engine.connectAlpaca(keyBox.value, secretBox.value));
});

$('alpaca-disconnect').addEventListener('click', () => void changeSource(engine.disconnectAlpaca));
$('europe-disconnect').addEventListener('click', () => void changeSource(engine.disconnectEurope));

/** The sample data, for when the saved connection does not work. Nothing pretends to be real. */
const SAMPLE: Source = {
  id: 'sample',
  label: 'Sample data',
  description: 'Invented companies and prices.',
  starterSymbols: ['NRDV', 'HALO', 'KEST', 'BRUN', 'TILT'],
  europe: false,
  warning: null,
};

/** Lets an assistant work with the app. So far only development builds pass on commands. */
const runCommand = () => commandRunner(createCommands({
  active: () => active,
  shown,
  state: () => ({ source: source.label, watchlist, alike: alike && count === 4 }),
  stockName: (s) => stocks.get(s)?.name ?? '',
  currency: currencyOf,
  quote: (s) => quotes.get(s),
  methodIds: methodList.ids,
  method: (id) => methodList.find(id),
  setLayout: async (next) => { if (next !== count) await setCount(next); },
  setAlike,
  setOverlays,
  swapCharts,
  addToWatchlist: (stock, pane) => addStocks([stock], pane),
}));

async function start(): Promise<void> {
  renderLayout();
  renderTools();
  await methodList.load();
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
