import type { AutoscaleInfo, IPrimitivePaneRenderer, ISeriesPrimitive, Logical, SeriesAttachedParameter, Time } from 'lightweight-charts';
import type { StockChart } from './chart';
import { bestPlace, includeNear, partAt, placeColumn, type Box, type XY } from './geometry';
import type { LinePoint, MethodInfo, MethodLine, Setup } from './types';

type Look = MethodLine['look'];

export interface MethodPalette extends Record<Look, string> {
  good: string;
  bad: string;
  ink: string;
  surface: string;
}

const DASHES: Partial<Record<Look, number[]>> = { edge: [6, 4], vwap: [6, 4], stop: [10, 3, 2, 3], guide: [3, 4] };
/** Lines are 2 pixels wide, except for these. */
const WIDTHS: Partial<Record<Look, number>> = { fast: 1.5, slow: 2.5, guide: 1.5, cloud: 1 };
const MARKER = 6;
const LABEL_HEIGHT = 16;
const NAME_HEIGHT = 14;
/** Space to the left and right of a label's text. */
const PADDING = 3;
/** An open setup is drawn a few bars into the empty space on the right. */
const OPEN_BARS = 6;

/** Paints a method's lines, its past entries and one setup in detail, below the user's drawings. */
export class MethodLayer {
  private lines: MethodLine[] = [];
  private setups: Setup[] = [];
  private detail: Setup | undefined;
  private parts: number[] = [];
  private method: MethodInfo | null = null;
  /** On which side of the setup its labels were painted last. */
  private side: 'left' | 'right' | undefined;
  /** Where the name of each level was painted last. */
  private places = new Map<string, number>();
  private repaint: () => void = () => {};

  constructor(private readonly chart: StockChart, private readonly palette: () => MethodPalette) {
    chart.candles.attachPrimitive(this.primitive());
  }

  /** Shows a method, or nothing without one. */
  show(method: MethodInfo | null, lines: MethodLine[] = [], setups: Setup[] = [], detail?: Setup, parts: number[] = []): void {
    if (method !== this.method || detail?.time !== this.detail?.time) {
      this.places.clear();
      this.side = undefined;
    }
    this.method = method;
    this.parts = parts;
    const palette = this.palette();
    this.chart.showLower(lines.filter((l) => l.own_scale).map((l) => ({ points: l.pieces.flat(), color: palette[l.look] })));
    this.lines = lines.filter((l) => !l.own_scale);
    this.setups = setups;
    this.detail = detail;
    this.repaint();
  }

  private primitive(): ISeriesPrimitive<Time> {
    const renderer: IPrimitivePaneRenderer = {
      draw: (target) => target.useMediaCoordinateSpace(({ context }) => this.paint(context)),
    };
    const views = [{ zOrder: () => 'normal' as const, renderer: () => renderer }];
    return {
      attached: (p: SeriesAttachedParameter<Time>) => { this.repaint = p.requestUpdate; },
      paneViews: () => views,
      autoscaleInfo: (from: Logical, to: Logical) => this.priceRange(from, to),
    };
  }

  /** Keeps the entry, stop and target in view while the setup itself is, unless that would flatten the candles. */
  private priceRange(from: Logical, to: Logical): AutoscaleInfo | null {
    if (!this.detail) return null;
    const { time, until, entry, stop, target } = this.detail;
    if (this.chart.indexOf(until) < from || this.chart.indexOf(time) > to) return null;
    const candles = this.chart.priceRange(from, to);
    if (!candles) return null;
    const [minValue, maxValue] = includeNear(...candles, [entry, stop, target ?? entry]);
    return { priceRange: { minValue, maxValue } };
  }

  private paint(ctx: CanvasRenderingContext2D): void {
    const { method } = this;
    if (!method) return;
    const palette = this.palette();
    const [from, to] = this.chart.visibleTimes();
    const inView = (setup: Setup) => setup.until >= from && setup.time <= to;
    const detail = this.detail && inView(this.detail) ? this.detail : undefined;
    const labels = detail && this.paintSetup(ctx, detail, method, palette);

    // The lines that a setup came from, or else the newest ones in view.
    const lines = this.shownLines(detail?.time ?? to);
    this.paintCloud(ctx, palette, from, to);
    ctx.save();
    ctx.lineJoin = 'round';
    for (const line of lines) {
      ctx.lineWidth = WIDTHS[line.look] ?? 2;
      ctx.strokeStyle = palette[line.look];
      ctx.setLineDash(DASHES[line.look] ?? []);
      for (const piece of line.pieces) {
        ctx.beginPath();
        for (const point of piece) {
          // A straight line has only its two ends, which may both be out of view.
          if (piece.length > 2 && (point.time < from || point.time > to)) continue;
          const at = this.chart.toScreen({ time: point.time, price: point.value });
          if (at) ctx.lineTo(at.x, at.y);
        }
        ctx.stroke();
      }
    }
    ctx.restore();

    for (const setup of this.setups) {
      if (setup.time >= from && setup.time <= to) this.paintMarker(ctx, setup, palette);
    }
    const candles = [...this.chart.candleBoxes(), ...this.markerBoxes(from, to)];
    const taken = labels?.(candles) ?? [];
    if (!this.setups.some(inView)) taken.push(this.paintNote(ctx, palette, method, to));
    this.paintNames(ctx, lines, palette, from, to, candles, taken);
  }

  /** The lines, with only one piece each if the method shows one part at a time. */
  private shownLines(time: number): MethodLine[] {
    if (!this.parts.length) return this.lines;
    const part = partAt(this.parts, time);
    return this.lines.map((line) => ({ ...line, pieces: line.pieces.slice(part, part + 1) }));
  }

  /** Shades the space between a line's two pieces. */
  private paintCloud(ctx: CanvasRenderingContext2D, palette: MethodPalette, from: number, to: number): void {
    const [first, second] = this.lines.find((l) => l.look === 'cloud')?.pieces ?? [];
    if (!first || !second) return;
    const visible = (piece: LinePoint[]) => piece
      .filter((p) => p.time >= from && p.time <= to && p.time >= second[0]!.time)
      .map((p) => this.chart.toScreen({ time: p.time, price: p.value }))
      .filter((p) => p !== null);
    ctx.save();
    ctx.globalAlpha = 0.16;
    ctx.fillStyle = palette.cloud;
    ctx.beginPath();
    for (const { x, y } of [...visible(first), ...visible(second).reverse()]) ctx.lineTo(x, y);
    ctx.fill();
    ctx.restore();
  }

  /** Says that no setup is in view, and what the method needs for the next one. Returns where. */
  private paintNote(ctx: CanvasRenderingContext2D, palette: MethodPalette, method: MethodInfo, to: number): Box {
    const newest = this.setups.at(-1);
    const lines = [newest ? `No setup in view. Last one: ${this.chart.formatBarTime(newest.time)}` : 'No setup on this chart yet'];
    if (to >= this.chart.period()[1]) lines.push(`Waiting for ${method.waitingFor}`);
    ctx.save();
    ctx.font = labelFont(12);
    const box = { x: 8, y: 8, width: Math.max(...lines.map((l) => ctx.measureText(l).width)) + 16, height: lines.length * 17 + 9 };
    ctx.globalAlpha = 0.94;
    ctx.fillStyle = palette.surface;
    ctx.strokeStyle = palette.cloud;
    ctx.beginPath();
    ctx.roundRect(box.x, box.y, box.width, box.height, 5);
    ctx.fill();
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.fillStyle = palette.ink;
    ctx.textBaseline = 'middle';
    lines.forEach((text, i) => ctx.fillText(text, box.x + 8, box.y + 13 + i * 17));
    ctx.restore();
    return box;
  }

  /** Writes the name and price of each level next to its newest visible piece, where there is room. */
  private paintNames(ctx: CanvasRenderingContext2D, lines: MethodLine[], palette: MethodPalette, from: number, to: number, candles: Box[], taken: Box[]): void {
    const { width, height } = this.chart.plotSize();
    ctx.save();
    ctx.font = labelFont(11);
    for (const line of lines) {
      const piece = line.pieces.filter((p) => p.length && p[0]!.time <= to && p.at(-1)!.time >= from).at(-1);
      if (!piece || piece.length < 2 || piece.some((p) => p.value !== piece[0]!.value)) continue;
      const value = piece[0]!.value;
      const start = this.chart.toScreen({ time: Math.max(piece[0]!.time, from), price: value });
      const end = this.chart.toScreen({ time: Math.min(piece.at(-1)!.time, to), price: value });
      if (!start || !end || start.y < 0 || start.y > height) continue;
      const text = `${line.name}  ${this.chart.formatPrice(value)}`;
      const size = { width: ctx.measureText(text).width + 2 * PADDING, height: NAME_HEIGHT };
      const inside = (x: number) => Math.max(0, Math.min(x, width - size.width));
      const [left, right] = [inside(start.x), inside(end.x - size.width)];
      const [above, below] = [start.y - NAME_HEIGHT - 2, start.y + 2];
      const middle = (left + right) / 2;
      const places = [left, right, middle].flatMap((x, i) => [above, below].map((y, j) => ({ x, y, ...size, penalty: i * 0.4 + j * 0.2 })));
      const best = bestPlace(places, candles, taken, this.places.get(line.name));
      if (!best) continue;
      this.places.set(line.name, best.index);
      taken.push(places[best.index]!);
      paintLabel(ctx, places[best.index]!, text, palette[line.look], palette.surface, best.covered > 0);
    }
    ctx.restore();
  }

  private markerBoxes(from: number, to: number): Box[] {
    return this.setups.filter((s) => s.time >= from && s.time <= to).flatMap((setup) => {
      const at = this.markerTip(setup);
      if (!at) return [];
      const height = MARKER * 1.7;
      return [{ x: at.x - MARKER, y: setup.side === 'buy' ? at.y : at.y - height, width: 2 * MARKER, height }];
    });
  }

  /** The point of a setup's triangle, a little away from its candle. */
  private markerTip(setup: Setup): XY | null {
    const bar = this.chart.barAt(setup.time)?.bar;
    const buy = setup.side === 'buy';
    const at = bar && this.chart.toScreen({ time: setup.time, price: buy ? bar.low : bar.high });
    return at ? { x: at.x, y: at.y + (buy ? 5 : -5) } : null;
  }

  /** A triangle below the candle for buying, or above it for going short. */
  private paintMarker(ctx: CanvasRenderingContext2D, setup: Setup, palette: MethodPalette): void {
    const buy = setup.side === 'buy';
    const at = this.markerTip(setup);
    if (!at) return;
    const away = buy ? 1 : -1;
    const tip = at.y;
    ctx.beginPath();
    ctx.moveTo(at.x, tip);
    ctx.lineTo(at.x - MARKER, tip + away * MARKER * 1.7);
    ctx.lineTo(at.x + MARKER, tip + away * MARKER * 1.7);
    ctx.closePath();
    ctx.fillStyle = buy ? palette.good : palette.bad;
    ctx.strokeStyle = palette.surface;
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.fill();
  }

  /**
   * Paints a setup's risk and reward, and how it ended. Returns a function that adds the labels on
   * top of everything else and says where they are.
   */
  private paintSetup(ctx: CanvasRenderingContext2D, setup: Setup, method: MethodInfo, palette: MethodPalette): ((candles: Box[]) => Box[]) | undefined {
    const open = setup.outcome === 'open';
    const end = open ? this.chart.shiftTime(setup.until, OPEN_BARS) : setup.until;
    const start = this.chart.toScreen({ time: setup.time, price: setup.entry });
    const exit = this.chart.toScreen({ time: setup.until, price: setup.exit });
    const right = this.chart.toScreen({ time: end, price: setup.entry });
    if (!start || !exit || !right) return undefined;
    const width = Math.max(right.x - start.x, 24);
    const won = setup.result > 0;
    const levels = setupLevels(setup, method, palette, (value) => this.chart.formatPrice(value))
      .map((level) => ({ ...level, y: this.chart.priceToY(level.price) ?? start.y }))
      .sort((a, b) => a.y - b.y);

    const stop = this.chart.priceToY(setup.stop) ?? start.y;
    // Without a target, the green area shows the profit so far, or the one that was made.
    const reward = this.chart.priceToY(setup.target ?? (won ? setup.exit : setup.entry)) ?? start.y;
    ctx.save();
    ctx.globalAlpha = 0.14;
    for (const [y, color] of [[stop, palette.bad], [reward, palette.good]] as const) {
      ctx.fillStyle = color;
      ctx.fillRect(start.x, Math.min(start.y, y), width, Math.abs(y - start.y));
    }
    ctx.globalAlpha = 1;
    ctx.lineWidth = 1.5;
    for (const { y, color } of levels.filter((l) => l.line)) {
      ctx.strokeStyle = color;
      ctx.beginPath();
      ctx.moveTo(start.x, y);
      ctx.lineTo(start.x + width, y);
      ctx.stroke();
    }
    if (!open) {
      ctx.fillStyle = won ? palette.good : palette.bad;
      ctx.strokeStyle = palette.surface;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(exit.x, exit.y, 5, 0, 2 * Math.PI);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();

    return (candles) => {
      ctx.save();
      ctx.font = labelFont(12);
      const size = this.chart.plotSize();
      const measure = (text: string) => ctx.measureText(text).width + 2 * PADDING;
      const small = Math.max(...levels.map((l) => measure(l.text))) > size.width * 0.45;
      // An arrow shows where a price is that is above or below the visible part.
      const arrow = (y: number) => (y < 0 ? '↑ ' : y > size.height ? '↓ ' : '');
      const versions = levels.map(({ y, text, short }) => (small || short === text ? [short] : [text, short]).map((t) => arrow(y) + t));
      const column = placeColumn(
        levels.map(({ y }, i) => ({ y, widths: versions[i]!.map(measure) })),
        LABEL_HEIGHT, { left: start.x, right: start.x + width }, candles, size, this.side);
      this.side = column.side;
      column.labels.forEach(({ box, version, covered }, i) => paintLabel(ctx, box, versions[i]![version]!, levels[i]!.color, palette.surface, covered > 0));
      ctx.restore();
      return column.labels.map((l) => l.box);
    };
  }
}

interface SetupLevel {
  price: number;
  color: string;
  text: string;
  /** For small charts. */
  short: string;
  /** Whether a line marks the price. */
  line: boolean;
}

/** The prices that matter for a setup, and what happened at them. */
function setupLevels(setup: Setup, method: MethodInfo, palette: MethodPalette, format: (price: number) => string): SetupLevel[] {
  const { entry, stop, target, exit, outcome, reason } = setup;
  const at = (value: number, color: string, text: string, { more = '', line = true } = {}): SetupLevel => {
    const short = `${text} ${format(value)}`;
    return { price: value, color, text: short + more, short, line };
  };
  const levels = [
    at(entry, palette.ink, 'Entry', { more: reason && `, ${reason}` }),
    outcome === 'stop' && exit !== stop
      // The price jumped past the stop.
      ? { ...at(stop, palette.bad, 'Stopped out'), text: `Stopped out at ${format(exit)}`, short: `Stopped out ${format(exit)}` }
      : at(stop, palette.bad, outcome === 'stop' ? 'Stopped out' : 'Stop'),
  ];
  if (target !== null) levels.push(at(target, palette.good, outcome === 'target' ? 'Target reached' : 'Target'));
  const result = setup.result > 0 ? palette.good : palette.bad;
  if (outcome === 'rule') levels.push(at(exit, result, 'Sold by rule', { line: false }));
  if (outcome === 'dayEnd') levels.push(at(exit, result, 'Closed at day end', { line: false }));
  if (outcome === 'open' && method.leave) {
    const known = setup.leaveAt !== null;
    const level = at(setup.leaveAt ?? exit, palette.cloud, method.leave, { line: known });
    levels.push(known ? { ...level, short: `Sell at ${format(setup.leaveAt!)}` } : { ...level, text: method.leave, short: 'Sell by rule' });
  }
  return levels;
}

const labelFont = (size: number) => `600 ${size}px ${getComputedStyle(document.body).fontFamily}`;

/** Text on a solid background, so that lines and candles do not run through it. */
function paintLabel(ctx: CanvasRenderingContext2D, box: Box, text: string, color: string, surface: string, covers: boolean): void {
  // Candles stay visible behind a label that has no free place.
  ctx.globalAlpha = covers ? 0.5 : 1;
  ctx.textBaseline = 'middle';
  ctx.fillStyle = surface;
  ctx.beginPath();
  ctx.roundRect(box.x, box.y, box.width, box.height, 3);
  ctx.fill();
  ctx.globalAlpha = 1;
  if (covers) {
    ctx.strokeStyle = surface;
    ctx.lineJoin = 'round';
    ctx.lineWidth = 4;
    ctx.strokeText(text, box.x + PADDING, box.y + box.height / 2 + 0.5);
  }
  ctx.fillStyle = color;
  ctx.fillText(text, box.x + PADDING, box.y + box.height / 2 + 0.5);
}
