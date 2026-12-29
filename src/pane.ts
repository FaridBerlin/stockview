import { StockChart } from './chart';
import { el, setText } from './dom';
import { DrawingTools, type Palette } from './drawing-tools';
import { engine } from './engine';
import { compact, describe, direction, quoted, signed } from './format';
import type { MethodPalette } from './method-layer';
import { Methods } from './methods';
import { CANDLE_NAMES, candlesFor, rangeFor, shownCandles } from './ranges';
import {
  isIntraday, type ChartData, type ChartTail, type Drawing, type MethodInfo, type OverlayId, type Quote, type Range, type Timeframe,
} from './types';

const REPLACED = 'Another chart was opened at the same time.';
const NOTE_TIME = 7000;
/** How long a size has to stay the same before the candles are chosen for it. */
const SETTLE_TIME = 250;

/** What a chart needs from the window around it. */
export interface Surroundings {
  palette(): Palette;
  methodPalette(): MethodPalette;
  sourceId(): string;
  stockName(symbol: string): string;
  currency(symbol: string): string;
  quote(symbol: string): Quote | undefined;
  drawings(symbol: string): Drawing[];
  saveDrawings(pane: Pane, drawings: Drawing[]): void;
  overlay(id: OverlayId, withMethod: boolean): boolean;
  /** Method lines that are switched off. */
  hidden: Set<string>;
  hiddenChanged(): void;
  /** A chart shows another stock or period. */
  opened(pane: Pane): Promise<void>;
  /** The method of a chart, or what it found, has changed. */
  methodChanged(pane: Pane): void;
  /** The drawing tools of a chart have changed. */
  toolsChanged(pane: Pane): void;
  /** The user pressed or focused something in this chart. */
  used(pane: Pane): void;
  enlarge(pane: Pane): void;
  /** The user pressed the mouse on the title of a chart, perhaps to drag it. */
  grabbed(pane: Pane, e: PointerEvent): void;
}

function enlargeButton(onclick: () => void): HTMLButtonElement {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', 'M12 3h5v5M17 3l-6 6M8 17H3v-5M3 17l6-6');
  svg.append(path);
  const button = el('button', { type: 'button', className: 'enlarge', title: 'Show only this chart', onclick }, svg);
  button.setAttribute('aria-label', 'Show only this chart');
  return button;
}

/** One chart with its own stock, period, trading method and drawing tools. */
export class Pane {
  readonly element: HTMLElement;
  readonly chart: StockChart;
  readonly drawings: DrawingTools;
  readonly methods: Methods;
  /** Empty until a chart is open. */
  symbol = '';
  range: Range = '4h';
  /** What indicators and methods are calculated from. The candles shown may be shorter. */
  timeframe: Timeframe = candlesFor(this.range, null);
  chartId = 0;
  /** The stock to show, also while it is loading or could not be loaded. */
  private wanted = '';
  private request = 0;
  /** Price changes that arrived for a chart the window has not received yet. */
  private early: ChartTail[] = [];
  private hoverTime: number | undefined;
  private loading = false;
  /** The length of candles that was chosen for the size of the chart. */
  private fitted: Timeframe | null = null;
  private stale = false;
  private noteTimer = 0;
  private sizeTimer = 0;

  /** Counts from 0: top left, top right, bottom left, bottom right. */
  private position = 0;

  private readonly title = el('h2', { className: 'stock-title' });
  private readonly last = el('strong');
  private readonly today = el('span');
  private readonly readout = el('p', { className: 'readout' });
  private readonly canvas = el('div', { className: 'chart' });
  private readonly message = el('p', { className: 'message', hidden: true });

  /** The engine knows the chart by its slot, wherever it is shown. */
  constructor(readonly slot: number, private readonly app: Surroundings) {
    const panel = el('section', { className: 'method-panel', hidden: true });
    const methodName = el('button', {
      type: 'button', className: 'method-name', hidden: true, title: 'Rules and setups of this method',
      ondblclick: (e) => e.stopPropagation(),
    });
    panel.setAttribute('aria-label', 'Trading method');
    this.message.setAttribute('role', 'alert');
    const legend = el('header', { className: 'legend', ondblclick: () => app.enlarge(this) },
      el('div', { className: 'heading' }, this.title, methodName), el('p', { className: 'price' }, this.last, this.today), enlargeButton(() => app.enlarge(this)), this.readout);
    legend.addEventListener('pointerdown', (e) => {
      if (!(e.target as HTMLElement).closest('button')) app.grabbed(this, e);
    });
    this.element = el('section', { className: 'pane' }, legend, this.canvas, panel, this.message);
    this.place = slot;
    // Capture phase, so the drawing tools of this chart are ready before it sees the press.
    this.element.addEventListener('pointerdown', () => app.used(this), { capture: true });
    this.element.addEventListener('focusin', () => app.used(this));

    this.chart = new StockChart(this.canvas);
    // Before the drawing tools, so the user's drawings are painted on top.
    this.methods = new Methods(this.chart, methodName, panel, app.methodPalette, {
      chartId: () => this.chartId,
      timeframe: () => this.timeframe,
      fitChart: async () => {
        this.showMessage('');
        const method = this.methods.active;
        const range = method ? rangeFor(method, this.range) : this.range;
        // Opening a chart tells the methods about it, unless it failed.
        if (this.symbol && range === this.range && candlesFor(range, method) === this.timeframe) await this.methods.chartChanged();
        else if (await this.open(this.target, range)) await this.methods.chartChanged();
      },
      sourceId: app.sourceId,
      turnedOff: (method) => this.showNote(`${method.name} was turned off, because it ${method.timeframes.includes('1D') ? 'needs daily candles. Use it with 6M.' : 'does not work with daily candles. Use it with 1W or less.'}`),
      change: () => {
        this.showOverlays();
        app.methodChanged(this);
      },
      hidden: app.hidden,
      hiddenChanged: app.hiddenChanged,
      error: (reason) => this.showMessage(`Could not apply this method. ${describe(reason)}`),
    });
    this.drawings = new DrawingTools(this.canvas, this.chart, app.palette, {
      change: (list) => app.saveDrawings(this, list),
      state: () => app.toolsChanged(this),
    });
    new ResizeObserver(() => this.resized()).observe(this.canvas);
    this.chart.api.subscribeCrosshairMove((e) => {
      this.hoverTime = e.time as number | undefined;
      this.renderReadout();
    });
  }

  get place(): number { return this.position; }
  set place(place: number) {
    this.position = place;
    this.element.setAttribute('aria-label', `Chart ${place + 1}`);
  }

  get target(): string { return this.wanted || this.symbol; }

  /** Empties the chart, and chooses what it shows when it is loaded next. */
  prepare(symbol: string, range: Range, method: MethodInfo | null): void {
    this.request++;
    this.setLoading(false);
    this.wanted = symbol;
    this.symbol = '';
    this.chartId = 0;
    this.early = [];
    this.range = method ? rangeFor(method, range) : range;
    this.timeframe = candlesFor(this.range, method);
    this.methods.prepare(method);
    this.methods.renderPanel();
    this.drawings.load([]);
    this.chart.setData({ id: 0, zone: this.chart.zone, decimals: this.chart.decimals, shown_from: null, bars: [], finer: null, sma20: [], sma50: [], vwap: [] }, this.timeframe);
    this.readout.replaceChildren();
    this.showMessage('');
    this.renderTitle();
    this.renderPrice();
  }

  /** Waits until the chart has a size, which it needs to show an exact period. */
  async visible(): Promise<void> {
    for (let waited = 0; waited < 1000 && !this.chart.plotSize().width; waited += 20) {
      await new Promise((done) => setTimeout(done, 20));
    }
  }

  private candles(range: Range, timeframe: Timeframe): Timeframe {
    return shownCandles(range, timeframe, this.chart.plotSize().width);
  }

  private resized(): void {
    clearTimeout(this.sizeTimer);
    this.sizeTimer = window.setTimeout(() => void this.fitCandles(), SETTLE_TIME);
  }

  /** Changes the length of the candles if the chart has become much wider or narrower. */
  private async fitCandles(): Promise<void> {
    if (!this.symbol || this.loading || !this.chart.plotSize().width) return;
    const { symbol, range, timeframe, chart } = this;
    const candles = this.candles(range, timeframe);
    if (candles === this.fitted) return;
    const mine = ++this.request;
    this.setLoading(true);
    try {
      const data = await engine.openChart(this.slot, symbol, timeframe, candles, range);
      if (mine !== this.request) return;
      const place = chart.isHome ? null : chart.visibleTimes(0);
      this.show(data, timeframe, candles);
      if (place) chart.showTimes(...place);
      await this.methods.refresh();
    } catch {
      // The chart is still there, only with candles of another length.
    } finally {
      if (mine === this.request) this.setLoading(false);
    }
  }

  private show(data: ChartData, timeframe: Timeframe, candles: Timeframe): void {
    this.timeframe = timeframe;
    this.fitted = candles;
    this.chartId = data.id;
    this.chart.setData(data, timeframe);
    const missed = this.early;
    this.early = [];
    missed.forEach((tail) => this.update(tail));
    this.renderTitle();
    this.renderReadout();
  }

  /** Opens a stock and waits until it is shown. Problems are shown to the user and returned. */
  async open(symbol: string, range = this.range): Promise<string | null> {
    const timeframe = candlesFor(range, this.methods.active);
    const mine = ++this.request;
    this.wanted = symbol;
    this.setLoading(true);
    try {
      const candles = this.candles(range, timeframe);
      const data = await engine.openChart(this.slot, symbol, timeframe, candles, range);
      if (mine !== this.request) return REPLACED;
      const changed = symbol !== this.symbol;
      this.symbol = symbol;
      this.range = range;
      this.show(data, timeframe, candles);
      if (changed) this.drawings.load(this.app.drawings(symbol));
      this.showMessage('');
      this.renderPrice();
      await Promise.all([this.app.opened(this), this.methods.chartChanged()]);
      return mine === this.request ? null : REPLACED;
    } catch (error) {
      if (mine !== this.request) return REPLACED;
      // Without any chart, the stock is kept for the next try.
      if (this.symbol) this.wanted = this.symbol;
      const problem = `Could not load ${symbol}. ${describe(error)}`;
      this.showMessage(problem);
      return problem;
    } finally {
      if (mine === this.request) {
        this.setLoading(false);
        // The size may have changed while the chart was loading.
        this.resized();
      }
    }
  }

  private setLoading(loading: boolean): void {
    this.loading = loading;
    this.canvas.classList.toggle('loading', loading);
  }

  update(tail: ChartTail): void {
    if (tail.id === this.chartId) {
      this.stale = true;
      // A new candle means that the one before it is finished.
      if (this.chart.update(tail)) void this.methods.refresh();
    } else if (this.loading && tail.id > this.chartId) {
      this.early.push(tail);
    }
  }

  showOverlays(): void {
    const withMethod = this.methods.active !== null;
    for (const id of ['sma20', 'sma50', 'vwap'] as const) this.chart.showOverlay(id, this.app.overlay(id, withMethod));
  }

  /** Whether a line is on, and the chart has it. */
  showsOverlay(id: OverlayId): boolean {
    return this.app.overlay(id, this.methods.active !== null) && (id !== 'vwap' || this.hasVwap);
  }

  get hasVwap(): boolean { return isIntraday(this.timeframe); }

  /** Something worth knowing that is not a problem. It goes away by itself. */
  showNote(text: string): void {
    this.showMessage(text);
    this.message.classList.add('note');
    this.noteTimer = window.setTimeout(() => this.showMessage(''), NOTE_TIME);
  }

  showMessage(text: string): void {
    clearTimeout(this.noteTimer);
    this.message.classList.remove('note');
    this.message.textContent = text;
    this.message.hidden = !text;
  }

  /** Brings the numbers above the chart up to date. */
  renderFigures(): void {
    this.renderPrice();
    if (this.stale) this.renderReadout();
  }

  renderTitle(): void {
    this.title.replaceChildren(el('strong', { textContent: this.target }), ` ${this.app.stockName(this.target)}`,
      el('small', { textContent: CANDLE_NAMES[this.chart.candleLength] }));
  }

  /** Removes the crosshair and shows the newest candle's numbers again. */
  clearHover(): void {
    this.chart.api.clearCrosshairPosition();
    // The library does not report this change.
    this.hoverTime = undefined;
    this.renderReadout();
  }

  private renderPrice(): void {
    const quote = this.app.quote(this.target);
    const change = quote ? quote.price - quote.previousClose : 0;
    setText(this.last, quote ? quoted(quote.price, this.app.currency(this.target), quote.decimals) : '');
    setText(this.today, quote ? `${signed((change / quote.previousClose) * 100)}%` : '', direction(change));
    this.today.title = 'Change since the previous close';
  }

  private renderReadout(): void {
    this.stale = false;
    const found = this.chart.barAt(this.hoverTime);
    if (!found) return;
    const { bar, previous } = found;
    const change = previous ? bar.close - previous.close : 0;
    const percent = previous ? (change / previous.close) * 100 : 0;
    const item = (label: string, value: string) => el('span', {}, `${label} `, el('b', { textContent: value }));
    this.readout.replaceChildren(
      el('span', { textContent: this.chart.formatBarTime(bar.time) }),
      item('Open', this.chart.formatPrice(bar.open)),
      item('High', this.chart.formatPrice(bar.high)),
      item('Low', this.chart.formatPrice(bar.low)),
      item('Close', this.chart.formatPrice(bar.close)),
      el('span', { className: direction(change), textContent: `${signed(change, this.chart.decimals)} (${signed(percent)}%)` }),
      item('Volume', compact.format(bar.volume)),
    );
  }
}
