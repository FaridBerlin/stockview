/**
 * The commands an assistant can use to work with the app. Each has a description and a list of
 * arguments that can be handed to a language model as they are. The app does all calculations, so
 * a small model only has to choose commands.
 *
 * Nothing here can place orders, change the price source, or read keys or positions.
 */
import { engine } from './engine';
import { formatMarketTime, parseMarketTime } from './market-time';
import type { Pane } from './pane';
import { CANDLE_NAMES, MINUTES, RANGES } from './ranges';
import {
  DRAWING_COLORS, isIntraday, type Drawing, type DrawingColor, type MethodInfo, type Point, type Quote, type Range,
  type OverlayId, type StockInfo,
} from './types';

interface Argument {
  type: 'string' | 'number';
  description: string;
  choices?: readonly string[];
  optional?: true;
}

type Values = Record<string, string | number | undefined>;

interface Command {
  description: string;
  arguments: Record<string, Argument>;
  run(values: Values): unknown;
}

/** A command that works on one chart, which the user is looking at unless another is named. */
interface ChartCommand extends Omit<Command, 'run'> {
  /** Also works on a place without a stock. */
  empty?: true;
  run(values: Values, pane: Pane): unknown;
}

/** The parts of the app that commands work with. */
export interface Controls {
  /** The chart in use. */
  active(): Pane;
  /** The visible charts: all four, or only the one in use. */
  shown(): readonly Pane[];
  state(): { source: string; watchlist: string[]; alike: boolean };
  stockName(symbol: string): string;
  currency(symbol: string): string;
  quote(symbol: string): Quote | undefined;
  methodIds: string[];
  method(id: string): MethodInfo | null;
  setLayout(charts: 1 | 4): Promise<void>;
  /** Whether the four charts share one period and method. */
  setAlike(on: boolean): Promise<void>;
  /** Shows or hides lines on every chart, whether it has a method or not. */
  setOverlays(ids: readonly OverlayId[], on: boolean): void;
  swapCharts(a: Pane, b: Pane): void;
  addToWatchlist(stock: StockInfo, pane: Pane): Promise<void>;
}

const TIME = 'Local time of the stock’s exchange, such as 2026-12-23 or 2026-12-23 10:30';
const from: Argument = { type: 'string', description: `Start of the period. ${TIME}. Left out: the left edge of the chart.`, optional: true };
const to: Argument = { type: 'string', description: `End of the period. ${TIME}. Left out: the right edge of the chart.`, optional: true };
const color: Argument = { type: 'string', description: 'Color. Left out: black.', choices: DRAWING_COLORS, optional: true };
const corners: Record<string, Argument> = {
  from_time: { type: 'string', description: `First point. ${TIME}` },
  from_price: { type: 'number', description: 'Price of the first point' },
  to_time: { type: 'string', description: `Second point. ${TIME}` },
  to_price: { type: 'number', description: 'Price of the second point' },
  color,
};

const OVERLAYS = { average20: 'sma20', average50: 'sma50', vwap: 'vwap' } as const;
const OVERLAY_IDS = Object.values(OVERLAYS);

const PLACES = ['1', '2', '3', '4'] as const;
const onChart: Argument = {
  type: 'string', choices: PLACES, optional: true,
  description: 'Which of four charts: 1 top left, 2 top right, 3 bottom left, 4 bottom right. Left out: the one in use.',
};
const onCharts: Argument = { ...onChart, choices: [...PLACES, 'all'], description: `${onChart.description} all means every visible chart.` };

const REPLACED = 'Another chart was opened meanwhile. Try again.';

const twoDecimals = (n: number) => Math.round(n * 100) / 100;

export function createCommands(app: Controls): Record<string, Command> {
  const find = (place: unknown): Pane => {
    if (place === undefined) return app.active();
    const pane = app.shown().find((p) => p.place === Number(place) - 1);
    if (!pane) throw new Error('Only one chart is visible. Use set_layout with 4 first, or leave out chart.');
    return pane;
  };

  /** The charts that a new period or method is meant for. */
  const several = async (place: unknown): Promise<readonly Pane[]> => {
    if (place === 'all' || (place === undefined && app.state().alike)) return app.shown();
    const pane = find(place);
    if (app.state().alike) await app.setAlike(false);
    return [pane];
  };

  const open = async (pane: Pane, symbol: string, range?: Range) => {
    const problem = await pane.open(symbol, range);
    if (problem) throw new Error(problem);
  };

  /** Fails if another chart was opened while the engine was working. */
  const present = <T>(value: T | null): T => {
    if (value === null) throw new Error(REPLACED);
    return value;
  };

  const findStock = async (symbol: string): Promise<StockInfo> => {
    const matches = await engine.search(symbol);
    const stock = matches.find((m) => m.symbol.toLowerCase() === symbol.toLowerCase());
    if (stock) return stock;
    const similar = matches.slice(0, 5).map((m) => `${m.symbol} (${m.name})`).join(', ');
    throw new Error(`There is no stock with the symbol ${symbol}.${similar ? ` Did you mean ${similar}?` : ''}`);
  };

  /** The start or end of a period. A day without a time counts in full. */
  const period = ({ chart, timeframe }: Pane, values: Values): [number, number] => {
    const [left, right] = chart.visibleTimes(0);
    // The left edge may be inside a calculated bar, which then counts in full.
    const bar = isIntraday(timeframe) ? MINUTES[timeframe] * 60 : 1;
    const start = values.from === undefined ? Math.floor(Math.round(left) / bar) * bar : parseMarketTime(String(values.from), chart.zone).time;
    const end = values.to === undefined ? right : parseMarketTime(String(values.to), chart.zone);
    const last = typeof end === 'number' ? end : end.wholeDay ? end.time + 86_399 : end.time;
    if (start > last) throw new Error('The period ends before it starts.');
    return [start, last];
  };

  const measure = async (pane: Pane, values: Values) => {
    const { chartId } = pane;
    const found = await engine.measure(chartId, ...period(pane, values).map(Math.round) as [number, number]);
    if (chartId !== pane.chartId) throw new Error(REPLACED);
    if (!found) throw new Error(`There are no candles in this period. The chart covers ${covers(pane)}. For earlier dates, use set_range 6M.`);
    return found;
  };

  const covers = ({ chart }: Pane) => {
    const [first, last] = chart.period();
    return `${formatMarketTime(first, chart.zone)} to ${formatMarketTime(last, chart.zone)}`;
  };

  const point = ({ chart }: Pane, time: unknown, price: unknown): Point =>
    ({ time: chart.nearestTime(parseMarketTime(String(time), chart.zone).time), price: chart.round(positive(price)) });

  const positive = (price: unknown): number => {
    if (!(Number(price) > 0)) throw new Error('A price must be above zero.');
    return Number(price);
  };

  const add = ({ drawings, chart }: Pane, drawing: Drawing) => {
    drawings.add([drawing]);
    return describeDrawing(drawing, chart.zone);
  };
  const base = (values: Values) => ({ id: crypto.randomUUID(), color: (values.color ?? 'black') as DrawingColor });

  const price = ({ symbol, chart }: Pane) => app.quote(symbol)?.price ?? chart.barAt(undefined)?.bar.close ?? null;

  const state = (pane: Pane) => {
    const { symbol, chart } = pane;
    const { source, watchlist, alike } = app.state();
    const [left, right] = chart.visibleTimes(0);
    const all = app.shown();
    return {
      symbol: symbol || null, name: app.stockName(symbol), range: pane.range,
      candles: CANDLE_NAMES[pane.chart.candleLength],
      currency: app.currency(symbol),
      time_zone: chart.zone,
      price: price(pane),
      previous_close: app.quote(symbol)?.previousClose ?? null,
      ...(symbol ? { visible_from: formatMarketTime(left, chart.zone), visible_to: formatMarketTime(right, chart.zone), chart_covers: covers(pane) } : {}),
      method: pane.methods.currentId,
      lines: Object.entries(OVERLAYS).filter(([, id]) => pane.showsOverlay(id)).map(([name]) => name),
      drawings: pane.drawings.count,
      price_source: source,
      prices_are_invented: source === 'Sample data',
      watchlist,
      visible_charts: all.length,
      ...(all.length === 1 ? {} : {
        chart: pane.place + 1,
        chart_in_use: app.active().place + 1,
        same_period_and_method: alike,
        charts: all.map((p) => ({
          chart: p.place + 1, symbol: p.symbol || null, price: price(p), range: p.range, method: p.methods.currentId,
        })),
      }),
    };
  };

  const methodReport = (pane: Pane) => {
    const shown = pane.methods.report();
    if (!shown) return { symbol: pane.symbol, method: null };
    const { info, result } = shown;
    const newest = result.setups.at(-1);
    return {
      symbol: pane.symbol,
      method: info.id,
      name: info.name,
      range: pane.range,
      calculated_from: CANDLE_NAMES[pane.timeframe],
      idea: info.idea,
      enter: info.entry,
      leave: info.exit,
      newest_setup: newest
        ? {
          side: newest.side, time: formatMarketTime(newest.time, pane.chart.zone), entry: pane.chart.round(newest.entry), stop: pane.chart.round(newest.stop),
          target: newest.target === null ? null : pane.chart.round(newest.target), reason: newest.reason, exit: pane.chart.round(newest.exit), outcome: newest.outcome,
          until: formatMarketTime(newest.until, pane.chart.zone), result_in_risks: twoDecimals(newest.result),
        } : null,
      closed_setups: result.summary.closed,
      closed_with_profit: result.summary.won,
      average_result_in_risks: twoDecimals(result.summary.average),
    };
  };

  const chartCommands: Record<string, ChartCommand> = {
    get_state: {
      description: 'Shows which stock, range, candles, period and trading method a chart shows now, and the latest price. With four charts, it also lists them all.',
      arguments: {},
      empty: true,
      run: (_, pane) => state(pane),
    },
    open_stock: {
      description: 'Shows a stock on a chart.',
      arguments: { symbol: { type: 'string', description: 'Exact symbol, such as AVGO' } },
      empty: true,
      run: async ({ symbol }, pane) => {
        await open(pane, (await findStock(String(symbol))).symbol);
        return state(pane);
      },
    },
    add_to_watchlist: {
      description: 'Adds a stock to the watchlist and shows its chart.',
      arguments: { symbol: { type: 'string', description: 'Exact symbol, such as AVGO' } },
      empty: true,
      run: async ({ symbol }, pane) => {
        const stock = await findStock(String(symbol));
        await app.addToWatchlist(stock, pane);
        if (pane.symbol !== stock.symbol) throw new Error(`${stock.symbol} is on the watchlist, but its chart could not be opened.`);
        return state(pane);
      },
    },
    show_period: {
      description: 'Scrolls and zooms the chart to a period. For periods that chart_covers in get_state leaves out, use set_range 6M first.',
      arguments: { from: { ...from, optional: undefined }, to },
      run: async (values, pane) => {
        await pane.chart.showPeriod(...period(pane, values));
        return state(pane);
      },
    },
    measure: {
      description: 'Measures a period: highest and lowest price and when they happened, change, range and average volume.',
      arguments: { from, to },
      run: async (values, pane) => {
        const m = await measure(pane, values);
        return {
          symbol: pane.symbol,
          from: formatMarketTime(m.firstTime, pane.chart.zone), to: formatMarketTime(m.lastTime, pane.chart.zone), candles: m.bars,
          open: pane.chart.round(m.open), close: pane.chart.round(m.close), change: pane.chart.round(m.change), change_percent: twoDecimals(m.changePercent),
          high: pane.chart.round(m.high), high_time: formatMarketTime(m.highTime, pane.chart.zone), low: pane.chart.round(m.low), low_time: formatMarketTime(m.lowTime, pane.chart.zone),
          range_percent: twoDecimals(m.rangePercent), average_volume: Math.round(m.averageVolume),
        };
      },
    },
    mark_high_and_low: {
      description: 'Measures a period and draws a red line at its highest price and a green line at its lowest price.',
      arguments: { from, to },
      run: async (values, pane) => {
        const m = await measure(pane, values);
        const level = (kind: 'High' | 'Low', price: number, time: number): Drawing => ({
          id: crypto.randomUUID(), kind: 'level', price: pane.chart.round(price),
          color: kind === 'High' ? 'red' : 'green', note: `${kind}, ${pane.chart.formatBarTime(time)}`,
        });
        const added = [level('High', m.high, m.highTime), level('Low', m.low, m.lowTime)];
        pane.drawings.add(added);
        return added.map((d) => describeDrawing(d, pane.chart.zone));
      },
    },
    get_levels: {
      description: 'Calculates support and resistance prices and trend lines for the chart, without drawing them.',
      arguments: {},
      run: async (_, { chartId, chart }) => {
        const [levels, lines] = await Promise.all([engine.findLevels(chartId), engine.findTrendLines(chartId)]);
        return {
          levels: present(levels),
          trend_lines: present(lines).map((l) => ({
            kind: l.kind, from_time: formatMarketTime(l.startTime, chart.zone), from_price: l.startPrice,
            to_time: formatMarketTime(l.endTime, chart.zone), to_price: l.endPrice, touches: l.touches,
          })),
        };
      },
    },
    draw_levels: {
      description: 'Draws the calculated support and resistance prices, in place of those drawn before.',
      arguments: {},
      run: async (_, { chartId, drawings, chart }) => {
        drawings.showLevels(present(await engine.findLevels(chartId)));
        return drawings.list().filter((d) => d.kind === 'level' && d.found).map((d) => describeDrawing(d, chart.zone));
      },
    },
    draw_trend_lines: {
      description: 'Draws the calculated trend lines, in place of those drawn before.',
      arguments: {},
      run: async (_, { chartId, drawings, chart }) => {
        drawings.showTrendLines(present(await engine.findTrendLines(chartId)));
        return drawings.list().filter((d) => d.kind === 'trend' && d.found).map((d) => describeDrawing(d, chart.zone));
      },
    },
    draw_level: {
      description: 'Draws a horizontal line at a price.',
      arguments: {
        price: { type: 'number', description: 'The price' }, color,
        note: { type: 'string', description: 'Short text above the line', optional: true },
      },
      run: (v, pane) => add(pane, {
        ...base(v), kind: 'level', price: pane.chart.round(positive(v.price)), ...(v.note === undefined ? {} : { note: String(v.note).slice(0, 80) }),
      }),
    },
    draw_line: {
      description: 'Draws a straight line between two points.',
      arguments: corners,
      run: (v, pane) => add(pane, { ...base(v), kind: 'trend', a: point(pane, v.from_time, v.from_price), b: point(pane, v.to_time, v.to_price) }),
    },
    draw_box: {
      description: 'Draws a box between two opposite corners.',
      arguments: corners,
      run: (v, pane) => add(pane, { ...base(v), kind: 'rect', a: point(pane, v.from_time, v.from_price), b: point(pane, v.to_time, v.to_price) }),
    },
    draw_text: {
      description: 'Writes a short text on the chart.',
      arguments: {
        text: { type: 'string', description: 'The text, up to 80 characters' },
        time: { type: 'string', description: `Where it starts. ${TIME}` },
        price: { type: 'number', description: 'The price at its height' },
        color,
      },
      run: (v, pane) => add(pane, { ...base(v), kind: 'text', text: String(v.text).slice(0, 80), at: point(pane, v.time, v.price) }),
    },
    list_drawings: {
      description: 'Lists the drawings on this stock, with their ids.',
      arguments: {},
      run: (_, { drawings, chart }) => drawings.list().map((d) => describeDrawing(d, chart.zone)),
    },
    remove_drawing: {
      description: 'Removes one drawing.',
      arguments: { id: { type: 'string', description: 'Its id from list_drawings' } },
      run: ({ id }, { drawings }) => {
        if (!drawings.remove(String(id))) throw new Error('There is no drawing with this id on this stock.');
        return { drawings: drawings.count };
      },
    },
    remove_all_drawings: {
      description: 'Removes every drawing on this stock, including those the user made. undo brings them back.',
      arguments: {},
      run: (_, { drawings }) => {
        drawings.clear();
        return { drawings: drawings.count };
      },
    },
    undo: {
      description: 'Takes back the last change to the drawings.',
      arguments: {},
      run: (_, { drawings }) => {
        if (!drawings.canUndo) throw new Error('There is nothing to undo.');
        drawings.undo();
        return { drawings: drawings.count };
      },
    },
  };

  return {
    search_stocks: {
      description: 'Finds stocks by company name or symbol, best match first.',
      arguments: { query: { type: 'string', description: 'Part of a name or symbol, such as broadcom' } },
      run: ({ query }) => engine.search(String(query)),
    },
    set_layout: {
      description: 'Shows one chart alone, or four charts side by side, each with its own stock. Going back to one keeps the chart in use.',
      arguments: {
        charts: { type: 'string', description: 'How many charts to show', choices: ['1', '4'] },
        same_period_and_method: {
          type: 'string', description: 'With four charts, whether a new period or method changes all of them. Left out: as before.', choices: ['yes', 'no'], optional: true,
        },
      },
      run: async ({ charts, same_period_and_method: alike }) => {
        await app.setLayout(charts === '4' ? 4 : 1);
        if (alike) await app.setAlike(alike === 'yes');
        return state(app.active());
      },
    },
    show_line: {
      description: 'Shows or hides the 20-bar average, the 50-bar average or VWAP on every chart, with a trading method and without one. The lines of a method itself stay. VWAP needs a range up to 1W.',
      arguments: {
        line: { type: 'string', description: 'Which line', choices: [...Object.keys(OVERLAYS), 'all'] },
        show: { type: 'string', description: 'no hides it', choices: ['yes', 'no'] },
      },
      run: ({ line, show }) => {
        app.setOverlays(line === 'all' ? OVERLAY_IDS : [OVERLAYS[line as keyof typeof OVERLAYS]], show === 'yes');
        return state(app.active());
      },
    },
    swap_charts: {
      description: 'With four charts, lets two of them change places. Each keeps its stock, period and method.',
      arguments: { chart: { ...onChart, optional: undefined }, with: { ...onChart, optional: undefined, description: 'The other chart' } },
      run: ({ chart, with: other }) => {
        app.swapCharts(find(chart), find(other));
        return state(app.active());
      },
    },
    set_range: {
      description: 'Shows the last hour, 4 or 8 hours, trading day, week or 6 months. Hours count only while the market is open. The app picks fitting candles.',
      arguments: { range: { type: 'string', description: 'How much time to show', choices: RANGES.map((r) => r.id) }, chart: onCharts },
      run: async ({ range, chart }) => {
        const panes = await several(chart);
        await Promise.all(panes.map((p) => open(p, p.target, range as Range)));
        return state(chart === undefined || chart === 'all' ? app.active() : panes[0]!);
      },
    },
    show_method: {
      description: 'Shows a trading method on a chart, with its newest entry, stop and target. Switches to a range that suits it.',
      arguments: { method: { type: 'string', description: 'The method, or none to hide it', choices: ['none', ...app.methodIds] }, chart: onCharts },
      run: async ({ method, chart }) => {
        const panes = await several(chart);
        await Promise.all(panes.map((p) => p.methods.show(app.method(String(method)))));
        return panes.length === 1 ? methodReport(panes[0]!) : panes.map(methodReport);
      },
    },
    ...Object.fromEntries(Object.entries(chartCommands).map(([name, command]): [string, Command] => [name, {
      description: command.description,
      arguments: { ...command.arguments, chart: onChart },
      run: ({ chart, ...values }) => {
        const pane = find(chart);
        if (!pane.symbol && !command.empty) throw new Error('This chart shows no stock. Use open_stock first.');
        return command.run(values, pane);
      },
    }])),
  };
}

function describeDrawing(d: Drawing, zone: string) {
  const common = { id: d.id, color: d.color ?? 'black' };
  switch (d.kind) {
    case 'level': return { ...common, kind: 'level', price: d.price, note: d.note };
    case 'text': return { ...common, kind: 'text', text: d.text, time: formatMarketTime(d.at.time, zone), price: d.at.price };
    default: return {
      ...common, kind: d.kind === 'trend' ? 'line' : 'box',
      from_time: formatMarketTime(d.a.time, zone), from_price: d.a.price, to_time: formatMarketTime(d.b.time, zone), to_price: d.b.price,
    };
  }
}

/** The commands in the form that language models expect tools in, with JSON Schema for the arguments. */
export function describeCommands(commands: Record<string, Command>) {
  return Object.entries(commands).map(([name, command]) => ({
    name,
    description: command.description,
    parameters: {
      type: 'object',
      properties: Object.fromEntries(Object.entries(command.arguments).map(([key, a]) =>
        [key, { type: a.type, description: a.description, ...(a.choices ? { enum: a.choices } : {}) }])),
      required: Object.entries(command.arguments).filter(([, a]) => !a.optional).map(([key]) => key),
      additionalProperties: false,
    },
  }));
}

/** Checks arguments that may come from a model. The messages tell it what to correct. */
export function checkArguments(command: Pick<Command, 'arguments'>, given: unknown): Values {
  const input = (given ?? {}) as Record<string, unknown>;
  if (typeof input !== 'object' || Array.isArray(input)) throw new Error('The arguments must be an object.');
  const known = Object.keys(command.arguments);
  const unknown = Object.keys(input).filter((key) => !known.includes(key));
  if (unknown.length) {
    throw new Error(`Unknown argument ${unknown.join(', ')}. ${known.length ? `Use ${known.join(', ')}.` : 'This command takes none.'}`);
  }
  const values: Values = {};
  for (const [key, argument] of Object.entries(command.arguments)) {
    // Models may also send a choice such as 4 as a number.
    const value = argument.choices && typeof input[key] === 'number' ? String(input[key]) : input[key];
    if (value === undefined || value === null || value === '') {
      if (!argument.optional) throw new Error(`${key} is missing: ${argument.description}`);
      continue;
    }
    if (argument.type === 'number') {
      // Small models often send numbers as text.
      const number = typeof value === 'string' ? Number(value) : value;
      if (typeof number !== 'number' || !Number.isFinite(number)) throw new Error(`${key} must be a number.`);
      values[key] = number;
      continue;
    }
    if (typeof value !== 'string') throw new Error(`${key} must be text.`);
    if (argument.choices && !argument.choices.includes(value)) {
      throw new Error(`${key} must be one of ${argument.choices.join(', ')}.`);
    }
    values[key] = value;
  }
  return values;
}

/** Runs one request after the other, so that they never work on a chart that is being replaced. */
export function commandRunner(commands: Record<string, Command>) {
  let queue: Promise<unknown> = Promise.resolve();
  const run = async (request: unknown): Promise<{ result: unknown } | { error: string }> => {
    try {
      const { command: name, arguments: given } = (request ?? {}) as { command?: unknown; arguments?: unknown };
      if (name === 'list_commands') return { result: describeCommands(commands) };
      const command = typeof name === 'string' && Object.hasOwn(commands, name) ? commands[name] : undefined;
      if (!command) throw new Error(`Unknown command. Use list_commands or one of ${Object.keys(commands).join(', ')}.`);
      return { result: (await command.run(checkArguments(command, given))) ?? null };
    } catch (error) {
      return { error: error instanceof Error ? error.message : String(error) };
    }
  };
  return (request: unknown) => {
    const answer = queue.then(() => run(request));
    queue = answer;
    return answer;
  };
}
