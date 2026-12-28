import {
  CandlestickSeries, HistogramSeries, LineSeries, LineStyle, TickMarkType, createChart,
  type IChartApi, type ISeriesApi, type Logical, type Time, type UTCTimestamp,
} from 'lightweight-charts';
import { indexToTime, timeToIndex, type XY } from './geometry';
import { formatDate, formatDateTime, formatDay, formatMonth, formatTime, formatYear } from './market-time';
import {
  isIntraday, type Bar, type ChartData, type ChartTail, type LinePoint, type OverlayId, type Point,
  type Timeframe,
} from './types';

const cssColor = (name: string) =>
  getComputedStyle(document.documentElement).getPropertyValue(name).trim();

const toLine = (points: LinePoint[]) =>
  points.map((p) => ({ time: p.time as UTCTimestamp, value: p.value }));

const toCandle = ({ time, open, high, low, close }: Bar) =>
  ({ time: time as UTCTimestamp, open, high, low, close });

const toVolume = (b: Bar) => ({ time: b.time as UTCTimestamp, value: b.volume });

/** Owns the price chart and converts between screen positions and prices/times. */
export class StockChart {
  readonly api: IChartApi;
  readonly candles: ISeriesApi<'Candlestick'>;
  private readonly volume: ISeriesApi<'Histogram'>;
  private readonly overlays: Record<OverlayId, ISeriesApi<'Line'>>;
  private bars: Bar[] = [];
  private times: number[] = [];
  private timeframe: Timeframe = '1D';

  constructor(container: HTMLElement) {
    this.api = createChart(container, {
      autoSize: true,
      // The license asks for a visible link to TradingView. It is in the About window instead.
      layout: { attributionLogo: false },
      crosshair: { mode: 0 },
      timeScale: {
        rightOffset: 8,
        // A chart keeps showing the same period when it gets smaller or larger.
        lockVisibleTimeRangeOnResize: true,
        tickMarkFormatter: (time: Time, type: TickMarkType) => {
          const t = time as number;
          if (type === TickMarkType.Year) return formatYear(t);
          if (type === TickMarkType.Month) return formatMonth(t);
          if (type === TickMarkType.DayOfMonth) return formatDay(t);
          return formatTime(t);
        },
      },
      localization: {
        timeFormatter: (time: Time) => this.formatBarTime(time as number),
      },
    });
    this.candles = this.api.addSeries(CandlestickSeries, {});
    const line = { lineWidth: 2, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false } as const;
    this.overlays = {
      sma20: this.api.addSeries(LineSeries, line),
      sma50: this.api.addSeries(LineSeries, line),
      vwap: this.api.addSeries(LineSeries, { ...line, lineStyle: LineStyle.Dashed }),
    };
    this.volume = this.api.addSeries(
      HistogramSeries,
      { priceFormat: { type: 'volume' }, priceLineVisible: false, lastValueVisible: false },
      1,
    );
    this.api.panes()[0]?.setStretchFactor(5);
    this.api.panes()[1]?.setStretchFactor(1);
    this.applyTheme();
  }

  applyTheme(): void {
    const surface = cssColor('--surface');
    const up = cssColor('--candle-up');
    const down = cssColor('--candle-down');
    const grid = { color: cssColor('--grid') };
    this.api.applyOptions({
      layout: {
        background: { color: surface },
        textColor: cssColor('--ink-soft'),
        fontFamily: getComputedStyle(document.body).fontFamily,
        fontSize: 12,
        panes: { separatorColor: cssColor('--line') },
      },
      grid: { vertLines: grid, horzLines: grid },
      timeScale: { borderColor: cssColor('--line') },
      rightPriceScale: { borderColor: cssColor('--line') },
    });
    this.candles.applyOptions({
      upColor: up, borderUpColor: up, wickUpColor: up,
      downColor: down, borderDownColor: down, wickDownColor: down,
      priceLineColor: cssColor('--ink-soft'),
    });
    this.overlays.sma20.applyOptions({ color: cssColor('--sma20') });
    this.overlays.sma50.applyOptions({ color: cssColor('--sma50') });
    this.overlays.vwap.applyOptions({ color: cssColor('--vwap') });
    this.volume.applyOptions({ color: cssColor('--volume') });
  }

  setData({ bars, sma20, sma50, vwap, shown_from: from }: ChartData, timeframe: Timeframe): void {
    this.bars = bars;
    this.times = bars.map((b) => b.time);
    this.timeframe = timeframe;
    this.api.applyOptions({ timeScale: { timeVisible: isIntraday(timeframe) } });
    this.candles.setData(bars.map(toCandle));
    this.volume.setData(bars.map(toVolume));
    this.overlays.sma20.setData(toLine(sma20));
    this.overlays.sma50.setData(toLine(sma50));
    this.overlays.vwap.setData(toLine(vwap));
    this.candles.priceScale().applyOptions({ autoScale: true });
    if (!bars.length) return;
    const first = bars.findIndex((b) => b.time >= (from ?? 0));
    const count = bars.length - Math.max(first, 0);
    // On the right is room for new candles.
    const room = Math.max(1, count * 0.05);
    this.api.timeScale().setVisibleLogicalRange({ from: bars.length - count, to: bars.length - 1 + room });
  }

  /** Redraws only the newest bar, or adds one. Returns whether it added one. */
  update(tail: ChartTail): boolean {
    const { bar } = tail;
    const last = this.times.length - 1;
    if (last >= 0 && bar.time < this.times[last]!) return false;
    const added = bar.time !== this.times[last];
    if (!added) {
      this.bars[last] = bar;
    } else {
      this.bars.push(bar);
      this.times.push(bar.time);
    }
    this.candles.update(toCandle(bar));
    this.volume.update(toVolume(bar));
    for (const id of ['sma20', 'sma50', 'vwap'] as const) {
      const value = tail[id];
      if (value !== null) this.overlays[id].update({ time: bar.time as UTCTimestamp, value });
    }
    return added;
  }

  showOverlay(id: OverlayId, visible: boolean): void {
    this.overlays[id].applyOptions({ visible });
  }

  setPanning(enabled: boolean): void {
    this.api.applyOptions({
      handleScroll: { pressedMouseMove: enabled, horzTouchDrag: enabled, vertTouchDrag: enabled },
    });
  }

  /** The bar under the crosshair, or the latest one, together with the bar before it. */
  barAt(time: number | undefined): { bar: Bar; previous: Bar | undefined } | undefined {
    const i = time === undefined ? this.bars.length - 1 : Math.round(timeToIndex(this.times, time));
    const bar = this.bars[i];
    return bar && { bar, previous: this.bars[i - 1] };
  }

  formatBarTime(time: number): string {
    return isIntraday(this.timeframe) ? formatDateTime(time) : formatDate(time);
  }

  /** The price pane's size, leaving out the axes and the volume pane. */
  plotSize(): { width: number; height: number } {
    return { width: this.api.timeScale().width(), height: this.api.panes()[0]?.getHeight() ?? 0 };
  }

  toScreen(point: Point): XY | null {
    const y = this.priceToY(point.price);
    const index = timeToIndex(this.times, point.time);
    // The library only converts whole bar positions, so blend the two neighbours.
    const i = Math.floor(index);
    const scale = this.api.timeScale();
    const x0 = scale.logicalToCoordinate(i as Logical);
    const x1 = scale.logicalToCoordinate((i + 1) as Logical);
    if (y === null || x0 === null || x1 === null) return null;
    return { x: x0 + (index - i) * (x1 - x0), y };
  }

  /** Converts a screen position to a point, snapped to the nearest bar. */
  toPoint(at: XY): Point | null {
    const index = this.api.timeScale().coordinateToLogical(at.x);
    const price = this.candles.coordinateToPrice(at.y);
    if (index === null || price === null) return null;
    return { time: indexToTime(this.times, index), price: Math.round(price * 100) / 100 };
  }

  priceToY(price: number): number | null {
    return this.candles.priceToCoordinate(price);
  }

  indexOf(time: number): number {
    return timeToIndex(this.times, time);
  }

  /** The times at the left and right edge, with some bars to spare on each side. */
  visibleTimes(spare = 1): [number, number] {
    const range = this.api.timeScale().getVisibleLogicalRange();
    if (!range) return [0, 0];
    return [indexToTime(this.times, range.from - spare), indexToTime(this.times, range.to + spare)];
  }

  /** The opening times of the first and last bar. */
  period(): [number, number] {
    return [this.times[0] ?? 0, this.times.at(-1) ?? 0];
  }

  /** The first bar at or after a time. Times after the last bar stay as they are. */
  nearestTime(time: number): number {
    return this.times.find((t) => t >= time) ?? time;
  }

  /** Scrolls and zooms to a period, and waits until the chart shows it. */
  async showPeriod(from: number, to: number): Promise<void> {
    const [first, last] = [this.indexOf(from), this.indexOf(to)];
    // At least ten bars wide, so a single day still looks like a chart.
    const margin = Math.max(1, (10 - (last - first)) / 2);
    const scale = this.api.timeScale();
    scale.setVisibleLogicalRange({ from: first - margin, to: last + margin });
    // The chart moves with its next drawing. It may stop short where bars cannot get any narrower.
    for (let waited = 0; waited < 1000; waited += 20) {
      const shown = scale.getVisibleLogicalRange();
      if (shown && Math.abs(shown.from - (first - margin)) < 1 && Math.abs(shown.to - (last + margin)) < 1) return;
      await new Promise((done) => setTimeout(done, 20));
    }
  }

  /** Scrolls to a period, unless it is in view already. */
  reveal(from: number, to: number): void {
    const range = this.api.timeScale().getVisibleLogicalRange();
    if (!range) return;
    const [first, last] = [this.indexOf(from), this.indexOf(to)];
    if (first >= range.from && last <= range.to) return;
    const width = Math.max(range.to - range.from, (last - first) * 1.5);
    const middle = (first + last) / 2;
    this.api.timeScale().setVisibleLogicalRange({ from: middle - width / 2, to: middle + width / 2 });
  }

  /** Moves a time sideways by a number of bars. */
  shiftTime(time: number, bars: number): number {
    return indexToTime(this.times, timeToIndex(this.times, time) + bars);
  }

  /** How many whole bars lie between two horizontal positions. */
  barsBetween(fromX: number, toX: number): number {
    const scale = this.api.timeScale();
    const from = scale.coordinateToLogical(fromX);
    const to = scale.coordinateToLogical(toX);
    return from === null || to === null ? 0 : to - from;
  }
}
