import '@fontsource-variable/public-sans';
import './style.css';
import { StockChart } from './chart';
import { DrawingTools, type Tool } from './drawing-tools';
import { engine } from './engine';
import { positionResult, totalResult, type Result } from './positions';
import { storage } from './storage';
import {
  TIMEFRAMES, isIntraday, type MarketUpdate, type OverlayId, type Position, type Quote, type StockInfo,
  type Timeframe,
} from './types';

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** Builds an element. Text is always set as text, never parsed as HTML. */
function el<K extends keyof HTMLElementTagNameMap>(
  tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

const money = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });
const price = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });
const signed = (n: number, digits = 2) =>
  `${n < 0 ? '−' : '+'}${Math.abs(n).toLocaleString('en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits })}`;
const direction = (n: number) => (n < 0 ? 'down' : 'up');

let stocks = new Map<string, StockInfo>();
let watchlist = storage.watchlist();
let positions = storage.positions();
const quotes = new Map<string, Quote>();
let symbol = '';
let timeframe: Timeframe = '1D';
let request = 0;
let chartId = 0;
/** Updates that arrived for a chart the window has not received yet. */
let early: MarketUpdate[] = [];
let hoverTime: number | undefined;

const chart = new StockChart($('chart'));
const cssVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
let drawingColors = { line: cssVar('--accent'), surface: cssVar('--surface') };
const drawings = new DrawingTools($('chart'), chart, () => drawingColors, {
  change: (list) => storage.saveDrawings(symbol, list),
  state: () => renderTools(),
});

function showMessage(text: string): void {
  $('message').textContent = text;
  $('message').hidden = !text;
}

const describe = (error: unknown) => (error instanceof Error ? error.message : String(error));

async function showStock(nextSymbol: string, nextTimeframe = timeframe): Promise<void> {
  const mine = ++request;
  try {
    const data = await engine.openChart(nextSymbol, nextTimeframe);
    if (mine !== request) return; // a newer choice was made while this one loaded
    const changed = nextSymbol !== symbol;
    symbol = nextSymbol;
    timeframe = nextTimeframe;
    chartId = data.id;
    chart.setData(data, timeframe);
    const missed = early;
    early = [];
    missed.forEach(applyUpdate);
    if (changed) drawings.load(storage.drawings(symbol));
    showMessage('');
    renderAll();
  } catch (error) {
    if (mine === request) showMessage(`Could not load ${nextSymbol}. ${describe(error)}`);
  }
}

async function loadQuotes(symbols: string[]): Promise<void> {
  for (const quote of await engine.quotes(symbols)) quotes.set(quote.symbol, quote);
}

function applyUpdate(update: MarketUpdate): void {
  for (const quote of update.quotes) quotes.set(quote.symbol, quote);
  if (!update.chart) return;
  if (update.chart.id === chartId) chart.update(update.chart);
  else if (update.chart.id > chartId) early.push({ quotes: [], chart: update.chart });
}

let framePending = false;

/** Applies a price change now and refreshes the numbers once per screen frame at most. */
function onUpdate(update: MarketUpdate): void {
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
  renderTimeframes();
  renderOverlays();
  renderReadout();
  renderWatchlist();
  renderPositions();
}

function renderTimeframes(): void {
  $('timeframes').replaceChildren(...TIMEFRAMES.map((tf) => {
    const button = el('button', { type: 'button', textContent: tf, onclick: () => void showStock(symbol, tf) });
    button.setAttribute('aria-pressed', String(tf === timeframe));
    return button;
  }));
}

const overlays: { id: OverlayId; label: string; on: boolean }[] = [
  { id: 'sma20', label: '20-bar average', on: true },
  { id: 'sma50', label: '50-bar average', on: true },
  { id: 'vwap', label: 'VWAP', on: true },
];

function renderOverlays(): void {
  $('overlays').replaceChildren(...overlays.map((o) => {
    const unavailable = o.id === 'vwap' && !isIntraday(timeframe);
    const box = el('input', {
      type: 'checkbox', checked: o.on, disabled: unavailable,
      onchange: () => { o.on = box.checked; chart.showOverlay(o.id, o.on); },
    });
    const swatch = el('span', { className: `swatch ${o.id}` });
    return el('label', { title: unavailable ? 'VWAP is available on 5m, 15m and 1h' : '' }, box, swatch, o.label);
  }));
}

function renderReadout(time?: number): void {
  $('stock-title').replaceChildren(el('strong', { textContent: symbol }), ` ${stocks.get(symbol)?.name ?? ''}`);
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

const ICONS: Record<Tool | 'undo' | 'delete' | 'clear', string> = {
  select: 'M5 3l12 8-6 1-3 6z',
  trend: 'M4 17L16 5M4 17m-1.8 0a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0M16 5m-1.8 0a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0',
  level: 'M2 10h16M2 5h3M2 15h3',
  rect: 'M3 5h14v10H3z',
  undo: 'M7 4L3 8l4 4M3 8h9a5 5 0 0 1 0 10H9',
  delete: 'M4 6h12M8 6V4h4v2M6 6l1 11h6l1-11',
  clear: 'M4 4l12 12M16 4L4 16',
};

function renderTools(): void {
  const button = (icon: keyof typeof ICONS, label: string, action: () => void, state: { pressed?: boolean; disabled?: boolean }) => {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 20 20');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('d', ICONS[icon]);
    svg.append(path);
    const b = el('button', { type: 'button', title: label, disabled: state.disabled ?? false, onclick: action }, svg);
    b.setAttribute('aria-label', label);
    if (state.pressed !== undefined) b.setAttribute('aria-pressed', String(state.pressed));
    return b;
  };
  const tool = (id: Tool, label: string) =>
    button(id, label, () => drawings.setTool(id), { pressed: drawings.activeTool === id });
  const focused = document.activeElement?.closest('#tools') ? document.activeElement.getAttribute('aria-label') : null;
  $('tools').replaceChildren(
    tool('select', 'Select and move (V)'),
    tool('trend', 'Trend line (T)'),
    tool('level', 'Price level (L)'),
    tool('rect', 'Rectangle (R)'),
    el('hr'),
    button('undo', 'Undo (Ctrl+Z)', () => drawings.undo(), { disabled: !drawings.canUndo }),
    button('delete', 'Delete selected drawing (Delete)', () => drawings.removeSelected(), { disabled: !drawings.hasSelection }),
    button('clear', 'Remove all drawings on this stock', () => drawings.clear(), { disabled: !drawings.count }),
  );
  if (focused) $('tools').querySelector<HTMLElement>(`[aria-label="${focused}"]`)?.focus();
}

const TOOL_KEYS: Record<string, Tool> = { v: 'select', t: 'trend', l: 'level', r: 'rect' };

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
    if (tool) drawings.setTool(tool);
  }
});

/** Updates the numbers in a list in place, so live prices never disturb a click or keyboard focus. */
const refreshFigures = new Map<'watchlist' | 'positions', () => void>();

const setText = (node: HTMLElement, text: string, className?: string) => {
  if (node.textContent !== text) node.textContent = text;
  if (className !== undefined && node.className !== className) node.className = className;
};

function renderWatchlist(): void {
  refreshFigures.delete('watchlist');
  if (!watchlist.length) {
    $('watchlist').replaceChildren(el('li', { className: 'empty', textContent: 'Add a stock below to follow it here.' }));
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
        storage.saveWatchlist(watchlist);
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

$('add-stock').addEventListener('submit', async (e) => {
  e.preventDefault();
  const input = $<HTMLInputElement>('stock-search');
  const query = input.value.trim();
  if (!query) return;
  try {
    const matches = await engine.search(query);
    const match = matches.find((m) => m.symbol.toLowerCase() === query.toLowerCase()) ?? matches[0];
    if (!match) {
      $('add-stock-error').textContent = `No stock matches “${query}”. Try a symbol such as ${[...stocks.keys()][0] ?? 'AAPL'}.`;
      return;
    }
    $('add-stock-error').textContent = '';
    stocks.set(match.symbol, match);
    if (!watchlist.includes(match.symbol)) {
      watchlist = [...watchlist, match.symbol];
      storage.saveWatchlist(watchlist);
      await loadQuotes([match.symbol]);
    }
    input.value = '';
    await showStock(match.symbol);
  } catch (error) {
    $('add-stock-error').textContent = `Search failed. ${describe(error)}`;
  }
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
  storage.savePositions(positions);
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
  if (!quotes.has(position.symbol)) await loadQuotes([position.symbol]);
  savePositions([...positions, position]);
  form.reset();
});

matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
  drawingColors = { line: cssVar('--accent'), surface: cssVar('--surface') };
  chart.applyTheme();
});

async function start(): Promise<void> {
  $('source').textContent = await engine.feedLabel();
  $('source').title = 'Invented companies and prices. Time runs ten times faster than in a real market.';
  renderTools();
  const all = await engine.search('');
  stocks = new Map(all.map((s) => [s.symbol, s]));
  $('stock-options').replaceChildren(...all.map((s) => el('option', { value: s.symbol, textContent: s.name })));
  await loadQuotes([...new Set([...watchlist, ...positions.map((p) => p.symbol)])]);
  const first = watchlist[0] ?? all[0]?.symbol;
  if (first) await showStock(first);
  await engine.subscribe(onUpdate);
}

start().catch((error) => showMessage(`Stock View could not start. ${describe(error)}`));
