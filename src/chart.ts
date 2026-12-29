import {
  LineSeries, LineStyle, TickMarkType, createChart,
  type IChartApi, type CustomSeriesWhitespaceData, type ISeriesApi, type Logical, type Time, type UTCTimestamp,
} from 'lightweight-charts';
import { CandleView, VolumeView, type BarItem, type CandleOptions } from './candles';
import { fixed } from './format';
import { bodyWidth, indexToTime, timeToIndex, type Box, type XY } from './geometry';
import { NEW_YORK, formatDate, formatDateTime, formatDay, formatMonth, formatTime, formatYear } from './market-time';
import {
  isIntraday, type Bar, type ChartData, type ChartTail, type LinePoint, type OverlayId, type Point,
  type Timeframe,
} from './types';

const cssColor = (name: string) =>
  getComputedStyle(document.documentElement).getPropertyValue(name).trim();

const toItem = (bar: Bar): BarItem => ({ ...bar, time: bar.time as UTCTimestamp });

/** A line whose values are not prices. */
export interface LowerLine {
  points: LinePoint[];
  color: string;
}

/** Owns the price chart and converts between screen positions and prices/times. */
export class StockChart {
  readonly api: IChartApi;
  readonly candles: ISeriesApi<'Custom', Time, BarItem | CustomSeriesWhitespaceData<Time>, CandleOptions, Partial<CandleOptions>>;
  private readonly volume: ISeriesApi<'Custom', Time, BarItem | CustomSeriesWhitespaceData<Time>>;
  private readonly overlays: Record<OverlayId, ISeriesApi<'Line'>>;
  /** Lines in their own pane below the volume. The library removes the pane with its last line. */
  private lower: ISeriesApi<'Line'>[] = [];
  /** The time zone that all times are shown in. */
  zone = NEW_YORK;
  /** How many decimals prices are shown with. */
  decimals = 2;
  private bars: Bar[] = [];
  private times: number[] = [];
  private timeframe: Timeframe = '1D';
  /** When the newest calculated bar opened. */
  private newest = 0;
  /** The width of the range that was opened, and the free space on its right, in bars. */
  private home = { width: 0, room: 0 };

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
          if (type === TickMarkType.Year) return formatYear(t, this.zone);
          if (type === TickMarkType.Month) return formatMonth(t, this.zone);
          if (type === TickMarkType.DayOfMonth) return formatDay(t, this.zone);
          return formatTime(t, this.zone);
        },
      },
      localization: {
        timeFormatter: (time: Time) => this.formatBarTime(time as number),
      },
    });
    this.candles = this.api.addCustomSeries(new CandleView(), {});
    this.candles.priceScale().applyOptions({ scaleMargins: { top: 0.1, bottom: 0.08 } });
    const line = { lineWidth: 2, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false } as const;
    this.overlays = {
      sma20: this.api.addSeries(LineSeries, line),
      sma50: this.api.addSeries(LineSeries, line),
      vwap: this.api.addSeries(LineSeries, { ...line, lineStyle: LineStyle.Dashed }),
    };
    this.volume = this.api.addCustomSeries(
      new VolumeView(),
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
      up, down,
      priceLineColor: cssColor('--ink-soft'),
    });
    this.overlays.sma20.applyOptions({ color: cssColor('--sma20') });
    this.overlays.sma50.applyOptions({ color: cssColor('--sma50') });
    this.overlays.vwap.applyOptions({ color: cssColor('--vwap') });
    this.volume.applyOptions({ color: cssColor('--volume') });
  }

  setData({ zone, decimals, bars, finer, sma20, sma50, vwap, shown_from: from }: ChartData, timeframe: Timeframe): void {
    // Their times belong to the chart before.
    this.showLower([]);
    this.zone = zone;
    this.decimals = decimals;
    // The axis follows the candles.
    this.candles.applyOptions({ priceFormat: { type: 'price', precision: decimals, minMove: 10 ** -decimals } });
    this.bars = finer?.bars ?? bars;
    this.times = this.bars.map((b) => b.time);
    this.timeframe = finer?.timeframe ?? timeframe;
    this.newest = bars.at(-1)?.time ?? 0;
    this.api.applyOptions({ timeScale: { timeVisible: isIntraday(timeframe) } });
    const items = this.bars.map(toItem);
    this.candles.setData(items);
    this.volume.setData(items);
    this.overlays.sma20.setData(this.toLine(sma20));
    this.overlays.sma50.setData(this.toLine(sma50));
    this.overlays.vwap.setData(this.toLine(vwap));
    this.candles.priceScale().applyOptions({ autoScale: true });
    if (!this.bars.length) return;
    const first = this.times.findIndex((time) => time >= (from ?? 0));
    const count = this.bars.length - Math.max(first, 0);
    // On the right is room for new candles.
    const room = Math.max(1, count * 0.05);
    this.home = { width: count - 1 + room, room };
    this.api.timeScale().setVisibleLogicalRange({ from: this.bars.length - count, to: this.bars.length - 1 + room });
  }

  /** Whether the user has not scrolled or zoomed since the chart was opened. */
  get isHome(): boolean {
    const range = this.api.timeScale().getVisibleLogicalRange();
    if (!range) return true;
    return Math.abs(range.to - range.from - this.home.width) < 1 && Math.abs(range.to - (this.bars.length - 1) - this.home.room) < 1;
  }

  /** Scrolls and zooms to where another chart of the same stock was. */
  showTimes(from: number, to: number): void {
    this.api.timeScale().setVisibleLogicalRange({ from: this.indexOf(from), to: this.indexOf(to) });
  }

  /**
   * Lines have a value for each calculated bar. The library would make room for a candle at every
   * time it is given, so each value goes to the first candle shown for its bar.
   */
  private toLine(points: LinePoint[]): { time: UTCTimestamp; value: number }[] {
    const line: { time: UTCTimestamp; value: number }[] = [];
    let i = 0;
    for (const { time, value } of points) {
      while (i < this.times.length && this.times[i]! < time) i++;
      const at = this.times[i];
      if (at === undefined) break;
      if (line.at(-1)?.time === at) line.pop();
      line.push({ time: at as UTCTimestamp, value });
    }
    return line;
  }

  /** Redraws only the newest candle, or adds one. Returns whether a new calculated bar has started. */
  update(tail: ChartTail): boolean {
    const bar = tail.finer ?? tail.bar;
    const last = this.times.length - 1;
    if (last >= 0 && bar.time < this.times[last]!) return false;
    if (bar.time === this.times[last]) {
      this.bars[last] = bar;
    } else {
      this.bars.push(bar);
      this.times.push(bar.time);
    }
    this.candles.update(toItem(bar));
    this.volume.update(toItem(bar));
    let first = this.times.length - 1;
    while (first > 0 && this.times[first - 1]! >= tail.bar.time) first--;
    for (const id of ['sma20', 'sma50', 'vwap'] as const) {
      const value = tail[id];
      if (value !== null) this.overlays[id].update({ time: this.times[first] as UTCTimestamp, value });
    }
    const added = tail.bar.time > this.newest;
    this.newest = tail.bar.time;
    return added;
  }

  /** The lowest and highest price between two bar positions, or null without any bars there. */
  priceRange(from: number, to: number): [number, number] | null {
    const bars = this.bars.slice(Math.max(0, Math.ceil(from)), Math.floor(to) + 1);
    if (!bars.length) return null;
    return [Math.min(...bars.map((b) => b.low)), Math.max(...bars.map((b) => b.high))];
  }

  showOverlay(id: OverlayId, visible: boolean): void {
    this.overlays[id].applyOptions({ visible });
  }

  /** Shows lines below the volume, on a scale of their own with a mark at zero. */
  showLower(lines: LowerLine[]): void {
    while (this.lower.length > lines.length) this.api.removeSeries(this.lower.pop()!);
    lines.forEach(({ points, color }, i) => {
      let series = this.lower[i];
      if (!series) {
        series = this.api.addSeries(LineSeries, { lineWidth: 2, priceLineVisible: false, crosshairMarkerVisible: false }, 2);
        if (i === 0) {
          series.createPriceLine({ price: 0, color: cssColor('--ink-soft'), lineWidth: 1, lineStyle: LineStyle.Dotted, axisLabelVisible: false, title: '' });
          this.api.panes()[2]?.setStretchFactor(1.4);
        }
        this.lower.push(series);
      }
      series.applyOptions({ color });
      series.setData(this.toLine(points));
    });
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

  /** The length of the candles shown. */
  get candleLength(): Timeframe { return this.timeframe; }

  formatBarTime(time: number): string {
    return isIntraday(this.timeframe) ? formatDateTime(time, this.zone) : formatDate(time, this.zone);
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
    return { time: indexToTime(this.times, index), price: this.round(price) };
  }

  /** A price as exact as the chart shows it. */
  round(price: number): number {
    return Number(price.toFixed(this.decimals));
  }

  formatPrice(price: number): string {
    return fixed(price, this.decimals);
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

  /** Where the visible candles are, wicks included. */
  candleBoxes(): Box[] {
    const scale = this.api.timeScale();
    const range = scale.getVisibleLogicalRange();
    if (!range) return [];
    const width = bodyWidth(scale.options().barSpacing);
    const first = Math.max(0, Math.floor(range.from));
    return this.bars.slice(first, Math.ceil(range.to) + 1).flatMap(({ high, low }, i) => {
      const x = scale.logicalToCoordinate((first + i) as Logical);
      const [top, bottom] = [this.priceToY(high), this.priceToY(low)];
      return x === null || top === null || bottom === null ? [] : [{ x: x - width / 2, y: top, width, height: Math.max(bottom - top, 1) }];
    });
  }

  /** Scrolls to a period, and zooms in if it would be too narrow to see. */
  focus(from: number, to: number): void {
    const range = this.api.timeScale().getVisibleLogicalRange();
    if (!range) return;
    const [first, last] = [this.indexOf(from), this.indexOf(to)];
    const width = Math.max((last - first) * 5, 40);
    if (width >= range.to - range.from) return this.reveal(from, to);
    const middle = (first + last) / 2;
    this.api.timeScale().setVisibleLogicalRange({ from: middle - width / 2, to: middle + width / 2 });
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
