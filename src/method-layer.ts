import type { AutoscaleInfo, IPrimitivePaneRenderer, ISeriesPrimitive, Logical, SeriesAttachedParameter, Time } from 'lightweight-charts';
import type { StockChart } from './chart';
import { price } from './format';
import { besideBox, includeNear, partAt, spreadWithin } from './geometry';
import type { MethodLine, Setup } from './types';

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
/** The least distance between the names of two levels. */
const NAME_HEIGHT = 13;
/** An open setup is drawn a few bars into the empty space on the right. */
const OPEN_BARS = 6;

/** Paints a method's lines, its past entries and one setup in detail, below the user's drawings. */
export class MethodLayer {
  private lines: MethodLine[] = [];
  private setups: Setup[] = [];
  private detail: Setup | undefined;
  private parts: number[] = [];
  /** The part to show. Left out: the newest one in view. */
  private part: number | undefined;
  private repaint: () => void = () => {};

  constructor(private readonly chart: StockChart, private readonly palette: () => MethodPalette) {
    chart.candles.attachPrimitive(this.primitive());
  }

  show(lines: MethodLine[], setups: Setup[], detail: Setup | undefined, parts: number[] = [], part?: number): void {
    this.parts = parts;
    this.part = part;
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
    if (!this.lines.length && !this.setups.length) return;
    const palette = this.palette();
    const [from, to] = this.chart.visibleTimes();
    const labels = this.detail && this.detail.until >= from ? this.paintSetup(ctx, this.detail, palette) : undefined;

    const lines = this.shownLines(to);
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
          if (point.time < from || point.time > to) continue;
          const at = this.chart.toScreen({ time: point.time, price: point.value });
          if (at) ctx.lineTo(at.x, at.y);
        }
        ctx.stroke();
      }
    }
    ctx.restore();
    this.paintNames(ctx, lines, palette, from, to);

    for (const setup of this.setups) {
      if (setup.time >= from && setup.time <= to) this.paintMarker(ctx, setup, palette);
    }
    labels?.();
  }

  /** The lines, with only one piece each if the method shows one part at a time. */
  private shownLines(to: number): MethodLine[] {
    if (!this.parts.length) return this.lines;
    const part = this.part ?? partAt(this.parts, to);
    return this.lines.map((line) => ({ ...line, pieces: line.pieces.slice(part, part + 1) }));
  }

  /** Shades the space between the two cloud lines, green where the first is the higher one. */
  private paintCloud(ctx: CanvasRenderingContext2D, palette: MethodPalette, from: number, to: number): void {
    const [first, second] = this.lines.filter((l) => l.look === 'cloud').map((l) => l.pieces.flat());
    if (!first || !second) return;
    const others = new Map(second.map((p) => [p.time, p.value]));
    const columns = first.flatMap(({ time, value }) => {
      const other = others.get(time);
      if (other === undefined || time < from || time > to) return [];
      const a = this.chart.toScreen({ time, price: value });
      const b = this.chart.toScreen({ time, price: other });
      return a && b ? [{ x: a.x, a: a.y, b: b.y }] : [];
    });
    const fill = (rising: boolean) => {
      ctx.fillStyle = rising ? palette.good : palette.bad;
      ctx.beginPath();
      for (const [i, right] of columns.entries()) {
        const left = columns[i - 1];
        if (!left) continue;
        // Where the lines cross between two bars, each side of the crossing has its own color.
        const [before, after] = [left.b - left.a, right.b - right.a];
        const mine = (gap: number) => (rising ? gap > 0 : gap < 0);
        if (!mine(before) && !mine(after)) continue;
        const share = before / (before - after);
        const cross = { x: left.x + share * (right.x - left.x), a: left.a + share * (right.a - left.a) };
        const [l, r] = [mine(before) ? left : { ...cross, b: cross.a }, mine(after) ? right : { ...cross, b: cross.a }];
        ctx.moveTo(l.x, l.a);
        ctx.lineTo(r.x, r.a);
        ctx.lineTo(r.x, r.b);
        ctx.lineTo(l.x, l.b);
        ctx.closePath();
      }
      ctx.fill();
    };
    ctx.save();
    ctx.globalAlpha = 0.16;
    fill(true);
    fill(false);
    ctx.restore();
  }

  /** Writes the name and price of each level above the start of its newest visible piece. */
  private paintNames(ctx: CanvasRenderingContext2D, lines: MethodLine[], palette: MethodPalette, from: number, to: number): void {
    const names = lines.flatMap((line) => {
      const piece = line.pieces.filter((p) => p.length && p[0]!.time <= to && p.at(-1)!.time >= from).at(-1);
      if (!piece || piece.length < 2 || piece.some((p) => p.value !== piece[0]!.value)) return [];
      const start = this.chart.toScreen({ time: Math.max(piece[0]!.time, from), price: piece[0]!.value });
      return start ? [{ x: Math.max(start.x, 0) + 4, y: start.y - 8, text: `${line.name}  ${price.format(piece[0]!.value)}`, color: palette[line.look] }] : [];
    }).sort((a, b) => a.y - b.y);
    ctx.save();
    ctx.font = `600 11px ${getComputedStyle(document.body).fontFamily}`;
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    ctx.lineWidth = 3;
    ctx.strokeStyle = palette.surface;
    let last = -Infinity;
    const { width } = this.chart.plotSize();
    for (const { x: start, y, text, color } of names) {
      // On a small chart, levels can be too close together to name them all.
      if (y - last < NAME_HEIGHT) continue;
      last = y;
      const x = Math.min(start, width - ctx.measureText(text).width - 4);
      ctx.strokeText(text, x, y);
      ctx.fillStyle = color;
      ctx.fillText(text, x, y);
    }
    ctx.restore();
  }

  /** A triangle below the candle for buying, or above it for going short. */
  private paintMarker(ctx: CanvasRenderingContext2D, setup: Setup, palette: MethodPalette): void {
    const bar = this.chart.barAt(setup.time)?.bar;
    const buy = setup.side === 'buy';
    const at = bar && this.chart.toScreen({ time: setup.time, price: buy ? bar.low : bar.high });
    if (!at) return;
    const away = buy ? 1 : -1;
    const tip = at.y + away * 5;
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

  /** Paints a setup's risk and reward, and returns a function that adds the labels on top of everything else. */
  private paintSetup(ctx: CanvasRenderingContext2D, setup: Setup, palette: MethodPalette): (() => void) | undefined {
    const end = setup.outcome === 'open' ? this.chart.shiftTime(setup.until, OPEN_BARS) : setup.until;
    const start = this.chart.toScreen({ time: setup.time, price: setup.entry });
    const stop = this.chart.toScreen({ time: end, price: setup.stop });
    const target = setup.target === null ? null : this.chart.toScreen({ time: end, price: setup.target });
    if (!start || !stop) return undefined;
    const width = Math.max(stop.x - start.x, 24);

    const levels = [
      { y: start.y, color: palette.ink, text: `Entry ${price.format(setup.entry)}` },
      { y: stop.y, color: palette.bad, text: `Stop ${price.format(setup.stop)}` },
      ...(target ? [{ y: target.y, color: palette.good, text: `Target ${price.format(setup.target!)}` }] : []),
    ].sort((a, b) => a.y - b.y);

    ctx.save();
    ctx.globalAlpha = 0.14;
    for (const [y, color] of [[stop.y, palette.bad], [target?.y ?? start.y, palette.good]] as const) {
      ctx.fillStyle = color;
      ctx.fillRect(start.x, Math.min(start.y, y), width, Math.abs(y - start.y));
    }
    ctx.globalAlpha = 1;
    ctx.lineWidth = 1.5;
    for (const { y, color } of levels) {
      ctx.strokeStyle = color;
      ctx.beginPath();
      ctx.moveTo(start.x, y);
      ctx.lineTo(start.x + width, y);
      ctx.stroke();
    }
    ctx.restore();

    return () => {
      ctx.save();
      ctx.font = `600 12px ${getComputedStyle(document.body).fontFamily}`;
      ctx.textBaseline = 'middle';
      ctx.lineJoin = 'round';
      ctx.lineWidth = 4;
      ctx.strokeStyle = palette.surface;
      const { width: chartWidth, height } = this.chart.plotSize();
      const positions = spreadWithin(levels.map((l) => l.y), LABEL_HEIGHT, height);
      // An arrow shows where a price is that is above or below the visible part.
      const texts = levels.map(({ y, text }) => (y < 0 ? `↑ ${text}` : y > height ? `↓ ${text}` : text));
      const longest = Math.max(...texts.map((text) => ctx.measureText(text).width));
      const x = besideBox(start.x, start.x + width, longest, chartWidth);
      levels.forEach(({ color }, i) => {
        ctx.strokeText(texts[i]!, x, positions[i]!);
        ctx.fillStyle = color;
        ctx.fillText(texts[i]!, x, positions[i]!);
      });
      ctx.restore();
    };
  }
}
