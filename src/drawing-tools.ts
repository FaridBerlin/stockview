import type {
  IPrimitivePaneRenderer, IPrimitivePaneView, ISeriesPrimitive, ISeriesPrimitiveAxisView,
  SeriesAttachedParameter, Time,
} from 'lightweight-charts';
import type { StockChart } from './chart';
import { distanceToRect, distanceToSegment, type XY } from './geometry';
import type { Drawing, Point } from './types';

export type Tool = 'select' | Drawing['kind'];
type Part = 'a' | 'b' | 'body';

const HIT_RADIUS = 7;
const UNDO_LIMIT = 100;

interface Drag {
  original: Drawing;
  before: Drawing[];
  part: Part;
  from: XY;
  moved: boolean;
}

/** Lets the user create, select, move and delete drawings on the price chart. */
export class DrawingTools {
  private drawings: Drawing[] = [];
  private undoStack: Drawing[][] = [];
  private tool: Tool = 'select';
  private selected: string | null = null;
  /** The shape being placed: its first corner is set and the second follows the pointer. */
  private draft: Extract<Drawing, { a: Point }> | null = null;
  private drag: Drag | null = null;
  private pressedAt: XY | null = null;
  private repaint: () => void = () => {};

  constructor(
    private readonly container: HTMLElement,
    private readonly chart: StockChart,
    private readonly colors: () => { line: string; surface: string },
    private readonly on: { change(drawings: Drawing[]): void; state(): void },
  ) {
    chart.candles.attachPrimitive(this.primitive());
    // Capture phase, so panning can be switched off before the chart sees the press.
    container.addEventListener('pointerdown', this.onDown, { capture: true });
    container.addEventListener('pointermove', this.onMove);
    window.addEventListener('pointerup', this.onUp);
    window.addEventListener('pointercancel', this.onCancel);
  }

  get activeTool(): Tool { return this.tool; }
  get hasSelection(): boolean { return this.selected !== null; }
  get canUndo(): boolean { return this.undoStack.length > 0; }
  get count(): number { return this.drawings.length; }

  load(drawings: Drawing[]): void {
    this.drawings = drawings;
    this.undoStack = [];
    this.selected = null;
    this.draft = null;
    this.drag = null;
    this.refresh();
  }

  setTool(tool: Tool): void {
    this.tool = tool;
    this.draft = null;
    if (tool !== 'select') this.selected = null;
    this.container.style.cursor = '';
    this.chart.setPanning(tool === 'select');
    this.refresh();
  }

  removeSelected(): void {
    if (!this.selected) return;
    const id = this.selected;
    this.selected = null;
    this.commit(this.drawings.filter((d) => d.id !== id));
  }

  clear(): void {
    if (!this.drawings.length) return;
    this.selected = null;
    this.commit([]);
  }

  undo(): void {
    const previous = this.undoStack.pop();
    if (!previous) return;
    this.drawings = previous;
    this.selected = null;
    this.on.change(this.drawings);
    this.refresh();
  }

  private commit(next: Drawing[], before = this.drawings): void {
    this.undoStack.push(before);
    if (this.undoStack.length > UNDO_LIMIT) this.undoStack.shift();
    this.drawings = next;
    this.on.change(next);
    this.refresh();
  }

  private refresh(): void {
    this.repaint();
    this.on.state();
  }

  private position(e: PointerEvent): XY {
    const box = this.container.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  }

  private inPlot(p: XY): boolean {
    const { width, height } = this.chart.plotSize();
    return p.x >= 0 && p.x < width && p.y >= 0 && p.y < height;
  }

  private hit(p: XY): { drawing: Drawing; part: Part } | null {
    // The selected drawing wins where several overlap, then the newest.
    const order = [...this.drawings].reverse()
      .sort((a, b) => Number(b.id === this.selected) - Number(a.id === this.selected));
    for (const drawing of order) {
      if (drawing.kind === 'level') {
        const y = this.chart.priceToY(drawing.price);
        if (y !== null && Math.abs(p.y - y) <= HIT_RADIUS) return { drawing, part: 'body' };
        continue;
      }
      const a = this.chart.toScreen(drawing.a);
      const b = this.chart.toScreen(drawing.b);
      if (!a || !b) continue;
      if (drawing.id === this.selected) {
        if (Math.hypot(p.x - a.x, p.y - a.y) <= HIT_RADIUS + 3) return { drawing, part: 'a' };
        if (Math.hypot(p.x - b.x, p.y - b.y) <= HIT_RADIUS + 3) return { drawing, part: 'b' };
      }
      const distance = drawing.kind === 'rect' ? distanceToRect(p, a, b) : distanceToSegment(p, a, b);
      if (distance <= HIT_RADIUS) return { drawing, part: 'body' };
    }
    return null;
  }

  private readonly onDown = (e: PointerEvent): void => {
    const at = this.position(e);
    if (e.button !== 0 || !this.inPlot(at)) return;
    this.pressedAt = at;

    if (this.tool === 'select') {
      const hit = this.hit(at);
      this.selected = hit?.drawing.id ?? null;
      if (hit) {
        this.drag = { original: hit.drawing, before: this.drawings, part: hit.part, from: at, moved: false };
        this.chart.setPanning(false);
      }
      this.refresh();
      return;
    }

    const point = this.chart.toPoint(at);
    if (!point) return;
    if (this.tool === 'level') {
      this.place({ id: crypto.randomUUID(), kind: 'level', price: point.price });
    } else if (this.draft) {
      this.place({ ...this.draft, b: point });
    } else {
      this.draft = { id: crypto.randomUUID(), kind: this.tool, a: point, b: point };
      this.refresh();
    }
  };

  private readonly onMove = (e: PointerEvent): void => {
    const at = this.position(e);
    if (this.draft) {
      const point = this.chart.toPoint(at);
      if (point) this.draft = { ...this.draft, b: point };
      this.repaint();
    } else if (this.drag) {
      if (Math.hypot(at.x - this.drag.from.x, at.y - this.drag.from.y) > 2) this.drag.moved = true;
      if (this.drag.moved) this.dragTo(at);
    } else if (this.tool === 'select') {
      this.container.style.cursor = this.inPlot(at) && this.hit(at) ? 'pointer' : '';
    }
  };

  private readonly onUp = (e: PointerEvent): void => {
    const at = this.position(e);
    // Pressing, dragging and releasing also finishes a shape, as well as two clicks.
    if (this.draft && this.pressedAt && Math.hypot(at.x - this.pressedAt.x, at.y - this.pressedAt.y) > 8) {
      this.place(this.draft);
    }
    if (this.drag) {
      const { moved, before } = this.drag;
      this.drag = null;
      this.chart.setPanning(true);
      if (moved) this.commit(this.drawings, before);
    }
    this.pressedAt = null;
  };

  private readonly onCancel = (): void => {
    if (this.drag) {
      this.drawings = this.drag.before;
      this.drag = null;
      this.chart.setPanning(this.tool === 'select');
    }
    this.pressedAt = null;
    this.refresh();
  };

  private place(drawing: Drawing): void {
    this.draft = null;
    this.setTool('select');
    this.selected = drawing.id;
    this.commit([...this.drawings, drawing]);
  }

  private dragTo(at: XY): void {
    const { original, part, from } = this.drag!;
    const target = this.chart.toPoint(at);
    const start = this.chart.toPoint(from);
    if (!target || !start) return;
    const dPrice = target.price - start.price;
    let next: Drawing;
    if (original.kind === 'level') {
      next = { ...original, price: round(original.price + dPrice) };
    } else if (part !== 'body') {
      next = { ...original, [part]: target };
    } else {
      const bars = this.chart.barsBetween(from.x, at.x);
      const move = (p: Point): Point => ({
        time: this.chart.shiftTime(p.time, bars),
        price: round(p.price + dPrice),
      });
      next = { ...original, a: move(original.a), b: move(original.b) };
    }
    this.drawings = this.drawings.map((d) => (d.id === next.id ? next : d));
    this.repaint();
  }

  /** The object the chart library calls to paint drawings together with the candles. */
  private primitive(): ISeriesPrimitive<Time> {
    const renderer: IPrimitivePaneRenderer = {
      draw: (target) => target.useMediaCoordinateSpace(({ context, mediaSize }) => {
        const { line, surface } = this.colors();
        const all = this.draft ? [...this.drawings, this.draft] : this.drawings;
        for (const d of all) this.paint(context, d, mediaSize.width, line, surface);
      }),
    };
    const views: IPrimitivePaneView[] = [{ zOrder: () => 'top', renderer: () => renderer }];
    return {
      attached: (p: SeriesAttachedParameter<Time>) => { this.repaint = p.requestUpdate; },
      paneViews: () => views,
      priceAxisViews: () => this.levelLabels(),
    };
  }

  private levelLabels(): ISeriesPrimitiveAxisView[] {
    const { line, surface } = this.colors();
    return this.drawings.flatMap((d) => d.kind !== 'level' ? [] : [{
      coordinate: () => this.chart.priceToY(d.price) ?? -100,
      text: () => d.price.toFixed(2),
      textColor: () => surface,
      backColor: () => line,
    }]);
  }

  private paint(ctx: CanvasRenderingContext2D, d: Drawing, width: number, line: string, surface: string): void {
    const selected = d.id === this.selected;
    ctx.strokeStyle = line;
    ctx.lineWidth = selected ? 2.5 : 1.5;
    if (d.kind === 'level') {
      const y = this.chart.priceToY(d.price);
      if (y === null) return;
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
      ctx.stroke();
      return;
    }
    const a = this.chart.toScreen(d.a);
    const b = this.chart.toScreen(d.b);
    if (!a || !b) return;
    ctx.beginPath();
    if (d.kind === 'rect') {
      ctx.rect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
      ctx.save();
      ctx.globalAlpha = 0.12;
      ctx.fillStyle = line;
      ctx.fill();
      ctx.restore();
    } else {
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
    }
    ctx.stroke();
    if (!selected) return;
    for (const p of [a, b]) {
      ctx.beginPath();
      ctx.arc(p.x, p.y, 5, 0, Math.PI * 2);
      ctx.fillStyle = surface;
      ctx.fill();
      ctx.stroke();
    }
  }
}

const round = (n: number) => Math.round(n * 100) / 100;
