import type {
  IPrimitivePaneRenderer, IPrimitivePaneView, ISeriesPrimitive, ISeriesPrimitiveAxisView,
  SeriesAttachedParameter, Time,
} from 'lightweight-charts';
import type { StockChart } from './chart';
import { distanceToRect, distanceToSegment, type XY } from './geometry';
import type { Drawing, DrawingColor, FoundLevel, FoundTrendLine, Point } from './types';

export type Tool = 'select' | Drawing['kind'];
type Part = 'a' | 'b' | 'body';

const HIT_RADIUS = 7;
const UNDO_LIMIT = 100;
const TEXT_SIZE = 15;
const TEXT_LENGTH = 80;

export type Palette = Record<DrawingColor | 'surface', string>;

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
  /** The color for new drawings. */
  private color: DrawingColor = 'black';
  /** The shape being placed: its first corner is set and the second follows the pointer. */
  private draft: Extract<Drawing, { a: Point }> | null = null;
  private drag: Drag | null = null;
  private pressedAt: XY | null = null;
  private editor: HTMLInputElement | null = null;
  private readonly measure = document.createElement('canvas').getContext('2d')!;
  private repaint: () => void = () => {};

  constructor(
    private readonly container: HTMLElement,
    private readonly chart: StockChart,
    private readonly palette: () => Palette,
    private readonly on: { change(drawings: Drawing[]): void; state(): void },
  ) {
    chart.candles.attachPrimitive(this.primitive());
    // Capture phase, so panning can be switched off before the chart sees the press.
    container.addEventListener('pointerdown', this.onDown, { capture: true });
    container.addEventListener('pointermove', this.onMove);
    container.addEventListener('dblclick', this.onDoubleClick);
    window.addEventListener('pointerup', this.onUp);
    window.addEventListener('pointercancel', this.onCancel);
  }

  get activeTool(): Tool { return this.tool; }
  /** The selected drawing's color, or the one for new drawings. */
  get activeColor(): DrawingColor {
    const selected = this.drawings.find((d) => d.id === this.selected);
    return selected ? (selected.color ?? 'black') : this.color;
  }
  get hasSelection(): boolean { return this.selected !== null; }
  get canUndo(): boolean { return this.undoStack.length > 0; }
  get count(): number { return this.drawings.length; }

  load(drawings: Drawing[]): void {
    this.closeEditor();
    this.drawings = drawings;
    this.undoStack = [];
    this.selected = null;
    this.draft = null;
    this.drag = null;
    this.refresh();
  }

  /** Continues with the tool and color chosen for another chart. */
  takeOver(from: DrawingTools): void {
    const { tool, color } = from;
    from.selected = null;
    from.setTool('select');
    this.color = color;
    this.setTool(tool);
  }

  setTool(tool: Tool): void {
    this.tool = tool;
    this.draft = null;
    if (tool !== 'select') this.selected = null;
    this.container.style.cursor = '';
    this.chart.setPanning(tool === 'select');
    this.refresh();
  }

  /** Sets the color for new drawings, and changes the selected one. */
  setColor(color: DrawingColor): void {
    this.color = color;
    if (this.selected && this.activeColor !== color) {
      this.commit(this.drawings.map((d) => (d.id === this.selected ? { ...d, color } : d)));
    } else {
      this.refresh();
    }
  }

  /** Draws levels found by the app, in place of those it found earlier. */
  showLevels(levels: FoundLevel[]): void {
    const added = levels.map(({ kind, price, touches }): Drawing => ({
      id: crypto.randomUUID(),
      kind: 'level',
      price,
      color: kind === 'support' ? 'green' : 'red',
      note: `${kind === 'support' ? 'Support' : 'Resistance'}, ${touches > 1 ? `${touches} turns` : kind === 'support' ? 'lowest price' : 'highest price'}`,
      found: true,
    }));
    this.replaceFound('level', added);
  }

  /** Draws trend lines found by the app, in place of those it found earlier. */
  showTrendLines(lines: FoundTrendLine[]): void {
    this.replaceFound('trend', lines.map((line): Drawing => ({
      id: crypto.randomUUID(),
      kind: 'trend',
      a: { time: line.startTime, price: line.startPrice },
      b: { time: line.endTime, price: line.endPrice },
      color: line.kind === 'support' ? 'green' : 'red',
      found: true,
    })));
  }

  private replaceFound(kind: 'level' | 'trend', added: Drawing[]): void {
    this.setTool('select');
    this.commit([...this.drawings.filter((d) => !(d.kind === kind && d.found)), ...added]);
  }

  list(): readonly Drawing[] {
    return this.drawings;
  }

  add(drawings: Drawing[]): void {
    this.commit([...this.drawings, ...drawings]);
  }

  /** Returns whether there was such a drawing. */
  remove(id: string): boolean {
    if (!this.drawings.some((d) => d.id === id)) return false;
    if (this.selected === id) this.selected = null;
    this.commit(this.drawings.filter((d) => d.id !== id));
    return true;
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

  private position(e: MouseEvent): XY {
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
      if (drawing.kind === 'text') {
        const at = this.chart.toScreen(drawing.at);
        if (at && p.x >= at.x - 4 && p.x <= at.x + this.textWidth(drawing.text) + 4 && Math.abs(p.y - at.y) <= TEXT_SIZE) {
          return { drawing, part: 'body' };
        }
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
    if (e.button !== 0 || e.target === this.editor || !this.inPlot(at)) return;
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
    const fresh = { id: crypto.randomUUID(), color: this.color };
    if (this.tool === 'level') {
      this.place({ ...fresh, kind: 'level', price: point.price });
    } else if (this.tool === 'text') {
      // Without this, the browser would move the focus from the new text box to the chart.
      e.preventDefault();
      this.setTool('select');
      this.edit(at, '', (text) => this.place({ ...fresh, kind: 'text', at: point, text }));
    } else if (this.draft) {
      this.place({ ...this.draft, b: point });
    } else {
      this.draft = { ...fresh, kind: this.tool, a: point, b: point };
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

  private readonly onDoubleClick = (e: MouseEvent): void => {
    if (this.tool !== 'select' || e.target === this.editor) return;
    const drawing = this.hit(this.position(e))?.drawing;
    const at = drawing?.kind === 'text' && this.chart.toScreen(drawing.at);
    if (!at) return;
    this.edit(at, drawing.text, (text) => {
      if (text !== drawing.text) this.commit(this.drawings.map((d) => (d.id === drawing.id ? { ...drawing, text } : d)));
    });
  };

  /** Opens a text box on the chart. Empty text and Escape change nothing. */
  private edit(at: XY, text: string, save: (text: string) => void): void {
    this.closeEditor();
    const box = document.createElement('input');
    box.className = 'chart-text';
    box.value = text;
    box.maxLength = TEXT_LENGTH;
    box.placeholder = 'Type, then press Enter';
    box.setAttribute('aria-label', 'Text on the chart');
    box.style.left = `${Math.max(0, Math.min(at.x - 8, this.chart.plotSize().width - 220))}px`;
    box.style.top = `${at.y - 16}px`;
    const finish = (keep: boolean) => {
      if (this.editor !== box) return;
      const value = box.value.trim();
      this.closeEditor();
      if (keep && value) save(value);
    };
    box.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === 'Escape') finish(e.key === 'Enter');
    });
    box.addEventListener('blur', () => finish(true));
    this.editor = box;
    this.container.append(box);
    box.focus();
    box.select();
  }

  private closeEditor(): void {
    const box = this.editor;
    this.editor = null;
    box?.remove();
  }

  private font(size: number): string {
    return `500 ${size}px ${getComputedStyle(this.container).fontFamily}`;
  }

  private textWidth(text: string): number {
    this.measure.font = this.font(TEXT_SIZE);
    return this.measure.measureText(text).width;
  }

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
      // Moving a found level makes it the user's own.
      const { note: _note, found: _found, ...level } = original;
      next = { ...level, price: round(original.price + dPrice) };
    } else if (original.kind === 'text') {
      next = {
        ...original,
        at: {
          time: this.chart.shiftTime(original.at.time, this.chart.barsBetween(from.x, at.x)),
          price: round(original.at.price + dPrice),
        },
      };
    } else if (part !== 'body') {
      next = { ...own(original), [part]: target };
    } else {
      const bars = this.chart.barsBetween(from.x, at.x);
      const move = (p: Point): Point => ({
        time: this.chart.shiftTime(p.time, bars),
        price: round(p.price + dPrice),
      });
      next = { ...own(original), a: move(original.a), b: move(original.b) };
    }
    this.drawings = this.drawings.map((d) => (d.id === next.id ? next : d));
    this.repaint();
  }

  /** The object the chart library calls to paint drawings together with the candles. */
  private primitive(): ISeriesPrimitive<Time> {
    const renderer: IPrimitivePaneRenderer = {
      draw: (target) => target.useMediaCoordinateSpace(({ context, mediaSize }) => {
        const palette = this.palette();
        const all = this.draft ? [...this.drawings, this.draft] : this.drawings;
        for (const d of all) this.paint(context, d, mediaSize.width, palette);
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
    const palette = this.palette();
    return this.drawings.flatMap((d) => d.kind !== 'level' ? [] : [{
      coordinate: () => this.chart.priceToY(d.price) ?? -100,
      text: () => d.price.toFixed(2),
      textColor: () => palette.surface,
      backColor: () => palette[d.color ?? 'black'],
    }]);
  }

  private paint(ctx: CanvasRenderingContext2D, d: Drawing, width: number, palette: Palette): void {
    const line = palette[d.color ?? 'black'];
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
      if (d.note) this.write(ctx, d.note, { x: 8, y: y - 11 }, 12, line, palette.surface);
      return;
    }
    if (d.kind === 'text') {
      const at = this.chart.toScreen(d.at);
      if (!at) return;
      this.write(ctx, d.text, at, TEXT_SIZE, line, palette.surface);
      if (selected) {
        ctx.lineWidth = 1;
        ctx.strokeRect(at.x - 5, at.y - TEXT_SIZE, this.textWidth(d.text) + 10, TEXT_SIZE * 2);
      }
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
      ctx.fillStyle = palette.surface;
      ctx.fill();
      ctx.stroke();
    }
  }

  /** Text with an outline in the background color, so it stays readable on top of candles. */
  private write(ctx: CanvasRenderingContext2D, text: string, at: XY, size: number, color: string, outline: string): void {
    ctx.save();
    ctx.font = this.font(size);
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    ctx.lineWidth = 4;
    ctx.strokeStyle = outline;
    ctx.strokeText(text, at.x, at.y);
    ctx.fillStyle = color;
    ctx.fillText(text, at.x, at.y);
    ctx.restore();
  }
}

/** Changing a trend line that the app found makes it the user's own. */
const own = (d: Extract<Drawing, { a: Point }>) => (d.kind === 'trend' ? { ...d, found: false } : d);

const round = (n: number) => Math.round(n * 100) / 100;
