/**
 * Candles and volume columns like the chart library's own, except that they do not grow without
 * limit: with few bars on a wide chart they stay slim, with more space in between.
 */
import {
  customSeriesDefaultOptions,
  type CustomData, type CustomSeriesOptions, type CustomSeriesPricePlotValues, type CustomSeriesWhitespaceData,
  type ICustomSeriesPaneRenderer, type ICustomSeriesPaneView, type PaneRendererCustomData, type PriceToCoordinateConverter,
  type Time,
} from 'lightweight-charts';
import { bodyWidth } from './geometry';
import type { Bar } from './types';

type CanvasRenderingTarget = Parameters<ICustomSeriesPaneRenderer['draw']>[0];

/** A bar as the chart library wants it, with its time. */
export type BarItem = CustomData<Time> & Omit<Bar, 'time'>;

export interface CandleOptions extends CustomSeriesOptions {
  up: string;
  down: string;
}

/** What both kinds have in common: finding the visible bars and their whole pixels. */
abstract class BarView<Options extends CustomSeriesOptions> implements ICustomSeriesPaneView<Time, BarItem, Options> {
  private data: PaneRendererCustomData<Time, BarItem> | null = null;
  private options: Options | null = null;

  abstract priceValueBuilder(bar: BarItem): CustomSeriesPricePlotValues;
  abstract defaultOptions(): Options;
  /** Paints one bar in device pixels. `x` is the left edge of the body, and `middle` that of the wick. */
  protected abstract paint(
    context: CanvasRenderingContext2D, bar: BarItem, options: Options,
    at: { x: number; width: number; middle: number; line: number; y(price: number): number },
  ): void;

  update(data: PaneRendererCustomData<Time, BarItem>, options: Options): void {
    this.data = data;
    this.options = options;
  }

  isWhitespace(item: BarItem | CustomSeriesWhitespaceData<Time>): item is CustomSeriesWhitespaceData<Time> {
    return (item as Partial<BarItem>).close === undefined;
  }

  renderer(): ICustomSeriesPaneRenderer {
    return { draw: (target, toY) => this.draw(target, toY) };
  }

  private draw(target: CanvasRenderingTarget, toY: PriceToCoordinateConverter): void {
    const { data, options } = this;
    if (!data?.visibleRange || !options) return;
    const { bars, barSpacing, visibleRange } = data;
    target.useBitmapCoordinateSpace(({ context, horizontalPixelRatio: wide, verticalPixelRatio: high }) => {
      const line = Math.max(1, Math.floor(wide));
      let width = Math.max(line, Math.floor(bodyWidth(barSpacing) * wide));
      // The wick is only in the middle if both widths are odd, or both even.
      if (width > line && width % 2 !== line % 2) width--;
      const y = (price: number) => Math.round((toY(price) ?? 0) * high);
      for (let i = Math.max(0, Math.floor(visibleRange.from)); i < Math.min(bars.length, Math.ceil(visibleRange.to) + 1); i++) {
        const { x, originalData } = bars[i]!;
        const middle = Math.round(x * wide) - Math.floor(line / 2);
        this.paint(context, originalData, options, { x: middle - (width - line) / 2, width, middle, line, y });
      }
    });
  }
}

export class CandleView extends BarView<CandleOptions> {
  priceValueBuilder({ high, low, close }: BarItem): CustomSeriesPricePlotValues { return [high, low, close]; }

  defaultOptions(): CandleOptions { return { ...customSeriesDefaultOptions, up: '', down: '' }; }

  protected paint(
    context: CanvasRenderingContext2D, { open, high, low, close }: BarItem, { up, down }: CandleOptions,
    { x, width, middle, line, y }: { x: number; width: number; middle: number; line: number; y(price: number): number },
  ): void {
    context.fillStyle = close >= open ? up : down;
    const [top, bottom] = [y(high), y(low)];
    context.fillRect(middle, top, line, Math.max(line, bottom - top));
    const [bodyTop, bodyBottom] = [y(Math.max(open, close)), y(Math.min(open, close))];
    context.fillRect(x, bodyTop, width, Math.max(line, bodyBottom - bodyTop));
  }
}

export class VolumeView extends BarView<CustomSeriesOptions> {
  priceValueBuilder({ volume }: BarItem): CustomSeriesPricePlotValues { return [0, volume]; }

  defaultOptions(): CustomSeriesOptions { return customSeriesDefaultOptions; }

  protected paint(
    context: CanvasRenderingContext2D, { volume }: BarItem, { color }: CustomSeriesOptions,
    { x, width, y }: { x: number; width: number; y(price: number): number },
  ): void {
    context.fillStyle = color;
    const top = y(volume);
    context.fillRect(x, top, width, y(0) - top);
  }
}
