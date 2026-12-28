/**
 * The commands an assistant can use to work with the app. Each has a description and a list of
 * arguments that can be handed to a language model as they are. The app does all calculations, so
 * a small model only has to choose commands.
 *
 * Nothing here can place orders, change the price source, or read keys or positions.
 */
import type { DrawingTools } from './drawing-tools';
import { engine } from './engine';
import { formatMarketTime, parseMarketTime } from './market-time';
import type { Methods } from './methods';
import type { StockChart } from './chart';
import { CANDLE_NAMES, RANGES } from './ranges';
import {
  DRAWING_COLORS, type Drawing, type DrawingColor, type Point, type Quote, type Range,
  type StockInfo, type Timeframe,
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

/** The parts of the app that commands work with. */
export interface Controls {
  chart: StockChart;
  drawings: DrawingTools;
  methods: Methods;
  state(): { symbol: string; name: string; range: Range; timeframe: Timeframe; chartId: number; source: string; watchlist: string[] };
  quote(symbol: string): Quote | undefined;
  /** Opens a chart and waits until it is shown. Fails with a reason. */
  open(symbol: string, range: Range): Promise<void>;
  addToWatchlist(stock: StockInfo): Promise<void>;
}

const TIME = 'New York time, such as 2026-12-23 or 2026-12-23 10:30';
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

const REPLACED = 'Another chart was opened meanwhile. Try again.';

const cents = (n: number) => Math.round(n * 100) / 100;

export function createCommands(app: Controls): Record<string, Command> {
  const { chart, drawings, methods } = app;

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
  const period = (values: Values): [number, number] => {
    const [left, right] = chart.visibleTimes(0);
    const start = values.from === undefined ? left : parseMarketTime(String(values.from)).time;
    const end = values.to === undefined ? right : parseMarketTime(String(values.to));
    const last = typeof end === 'number' ? end : end.wholeDay ? end.time + 86_399 : end.time;
    if (start > last) throw new Error('The period ends before it starts.');
    return [start, last];
  };

  const measure = async (values: Values) => {
    const { chartId } = app.state();
    const found = await engine.measure(chartId, ...period(values).map(Math.round) as [number, number]);
    if (chartId !== app.state().chartId) throw new Error(REPLACED);
    if (!found) throw new Error(`There are no candles in this period. The chart covers ${covers()}. For earlier dates, use set_range 6M.`);
    return found;
  };

  const covers = () => {
    const [first, last] = chart.period();
    return `${formatMarketTime(first)} to ${formatMarketTime(last)}`;
  };

  const point = (time: unknown, price: unknown): Point =>
    ({ time: chart.nearestTime(parseMarketTime(String(time)).time), price: cents(positive(price)) });

  const positive = (price: unknown): number => {
    if (!(Number(price) > 0)) throw new Error('A price must be above zero.');
    return Number(price);
  };

  const add = (drawing: Drawing) => {
    drawings.add([drawing]);
    return describeDrawing(drawing);
  };
  const base = (values: Values) => ({ id: crypto.randomUUID(), color: (values.color ?? 'black') as DrawingColor });

  const state = () => {
    const { symbol, name, range, timeframe, source, watchlist } = app.state();
    const quote = app.quote(symbol);
    const [left, right] = chart.visibleTimes(0);
    return {
      symbol, name, range,
      candles: CANDLE_NAMES[timeframe],
      price: quote?.price ?? chart.barAt(undefined)?.bar.close ?? null,
      previous_close: quote?.previousClose ?? null,
      visible_from: formatMarketTime(left),
      visible_to: formatMarketTime(right),
      chart_covers: covers(),
      method: methods.currentId,
      drawings: drawings.count,
      price_source: source,
      prices_are_invented: source === 'Sample data',
      watchlist,
    };
  };

  return {
    get_state: {
      description: 'Shows which stock, range, candles, period and trading method the chart shows now, and the latest price.',
      arguments: {},
      run: state,
    },
    search_stocks: {
      description: 'Finds stocks by company name or symbol, best match first.',
      arguments: { query: { type: 'string', description: 'Part of a name or symbol, such as broadcom' } },
      run: ({ query }) => engine.search(String(query)),
    },
    open_stock: {
      description: 'Shows the chart of a stock.',
      arguments: { symbol: { type: 'string', description: 'Exact symbol, such as AVGO' } },
      run: async ({ symbol }) => {
        const stock = await findStock(String(symbol));
        await app.open(stock.symbol, app.state().range);
        return state();
      },
    },
    add_to_watchlist: {
      description: 'Adds a stock to the watchlist and shows its chart.',
      arguments: { symbol: { type: 'string', description: 'Exact symbol, such as AVGO' } },
      run: async ({ symbol }) => {
        await app.addToWatchlist(await findStock(String(symbol)));
        return state();
      },
    },
    set_range: {
      description: 'Shows the last hour, 4 or 8 hours, trading day, week or 6 months. Hours count only while the market is open. The app picks fitting candles.',
      arguments: { range: { type: 'string', description: 'How much time to show', choices: RANGES.map((r) => r.id) } },
      run: async ({ range }) => {
        await app.open(app.state().symbol, range as Range);
        return state();
      },
    },
    show_period: {
      description: 'Scrolls and zooms the chart to a period. For periods that chart_covers in get_state leaves out, use set_range 6M first.',
      arguments: { from: { ...from, optional: undefined }, to },
      run: async (values) => {
        await chart.showPeriod(...period(values));
        return state();
      },
    },
    show_method: {
      description: 'Shows a trading method on the chart, with its newest entry, stop and target. Switches to a range that suits it.',
      arguments: { method: { type: 'string', description: 'The method, or none to hide it', choices: ['none', ...methods.ids] } },
      run: async ({ method }) => {
        await methods.show(method === 'none' ? null : String(method));
        const shown = methods.report();
        if (!shown) return { method: null };
        const { info, result } = shown;
        const newest = result.setups.at(-1);
        return {
          method: info.id,
          name: info.name,
          range: app.state().range,
          candles: CANDLE_NAMES[app.state().timeframe],
          idea: info.idea,
          enter: info.entry,
          leave: info.exit,
          newest_setup: newest
            ? {
              side: newest.side, time: formatMarketTime(newest.time), entry: cents(newest.entry), stop: cents(newest.stop),
              target: newest.target === null ? null : cents(newest.target), outcome: newest.outcome,
              until: formatMarketTime(newest.until), result_in_risks: cents(newest.result),
            } : null,
          closed_setups: result.summary.closed,
          closed_with_profit: result.summary.won,
          average_result_in_risks: cents(result.summary.average),
        };
      },
    },
    measure: {
      description: 'Measures a period: highest and lowest price and when they happened, change, range and average volume.',
      arguments: { from, to },
      run: async (values) => {
        const m = await measure(values);
        return {
          symbol: app.state().symbol,
          from: formatMarketTime(m.firstTime), to: formatMarketTime(m.lastTime), candles: m.bars,
          open: cents(m.open), close: cents(m.close), change: cents(m.change), change_percent: cents(m.changePercent),
          high: cents(m.high), high_time: formatMarketTime(m.highTime), low: cents(m.low), low_time: formatMarketTime(m.lowTime),
          range_percent: cents(m.rangePercent), average_volume: Math.round(m.averageVolume),
        };
      },
    },
    mark_high_and_low: {
      description: 'Measures a period and draws a red line at its highest price and a green line at its lowest price.',
      arguments: { from, to },
      run: async (values) => {
        const m = await measure(values);
        const level = (kind: 'High' | 'Low', price: number, time: number): Drawing => ({
          id: crypto.randomUUID(), kind: 'level', price: cents(price),
          color: kind === 'High' ? 'red' : 'green', note: `${kind}, ${chart.formatBarTime(time)}`,
        });
        const added = [level('High', m.high, m.highTime), level('Low', m.low, m.lowTime)];
        drawings.add(added);
        return added.map(describeDrawing);
      },
    },
    get_levels: {
      description: 'Calculates support and resistance prices and trend lines for the chart, without drawing them.',
      arguments: {},
      run: async () => {
        const { chartId } = app.state();
        const [levels, lines] = await Promise.all([engine.findLevels(chartId), engine.findTrendLines(chartId)]);
        return {
          levels: present(levels),
          trend_lines: present(lines).map((l) => ({
            kind: l.kind, from_time: formatMarketTime(l.startTime), from_price: l.startPrice,
            to_time: formatMarketTime(l.endTime), to_price: l.endPrice, touches: l.touches,
          })),
        };
      },
    },
    draw_levels: {
      description: 'Draws the calculated support and resistance prices, in place of those drawn before.',
      arguments: {},
      run: async () => {
        drawings.showLevels(present(await engine.findLevels(app.state().chartId)));
        return drawings.list().filter((d) => d.kind === 'level' && d.found).map(describeDrawing);
      },
    },
    draw_trend_lines: {
      description: 'Draws the calculated trend lines, in place of those drawn before.',
      arguments: {},
      run: async () => {
        drawings.showTrendLines(present(await engine.findTrendLines(app.state().chartId)));
        return drawings.list().filter((d) => d.kind === 'trend' && d.found).map(describeDrawing);
      },
    },
    draw_level: {
      description: 'Draws a horizontal line at a price.',
      arguments: {
        price: { type: 'number', description: 'The price' }, color,
        note: { type: 'string', description: 'Short text above the line', optional: true },
      },
      run: (v) => add({
        ...base(v), kind: 'level', price: cents(positive(v.price)), ...(v.note === undefined ? {} : { note: String(v.note).slice(0, 80) }),
      }),
    },
    draw_line: {
      description: 'Draws a straight line between two points.',
      arguments: corners,
      run: (v) => add({ ...base(v), kind: 'trend', a: point(v.from_time, v.from_price), b: point(v.to_time, v.to_price) }),
    },
    draw_box: {
      description: 'Draws a box between two opposite corners.',
      arguments: corners,
      run: (v) => add({ ...base(v), kind: 'rect', a: point(v.from_time, v.from_price), b: point(v.to_time, v.to_price) }),
    },
    draw_text: {
      description: 'Writes a short text on the chart.',
      arguments: {
        text: { type: 'string', description: 'The text, up to 80 characters' },
        time: { type: 'string', description: `Where it starts. ${TIME}` },
        price: { type: 'number', description: 'The price at its height' },
        color,
      },
      run: (v) => add({ ...base(v), kind: 'text', text: String(v.text).slice(0, 80), at: point(v.time, v.price) }),
    },
    list_drawings: {
      description: 'Lists the drawings on this stock, with their ids.',
      arguments: {},
      run: () => drawings.list().map(describeDrawing),
    },
    remove_drawing: {
      description: 'Removes one drawing.',
      arguments: { id: { type: 'string', description: 'Its id from list_drawings' } },
      run: ({ id }) => {
        if (!drawings.remove(String(id))) throw new Error('There is no drawing with this id on this stock.');
        return { drawings: drawings.count };
      },
    },
    remove_all_drawings: {
      description: 'Removes every drawing on this stock, including those the user made. undo brings them back.',
      arguments: {},
      run: () => {
        drawings.clear();
        return { drawings: drawings.count };
      },
    },
    undo: {
      description: 'Takes back the last change to the drawings.',
      arguments: {},
      run: () => {
        if (!drawings.canUndo) throw new Error('There is nothing to undo.');
        drawings.undo();
        return { drawings: drawings.count };
      },
    },
  };
}

function describeDrawing(d: Drawing) {
  const common = { id: d.id, color: d.color ?? 'black' };
  switch (d.kind) {
    case 'level': return { ...common, kind: 'level', price: d.price, note: d.note };
    case 'text': return { ...common, kind: 'text', text: d.text, time: formatMarketTime(d.at.time), price: d.at.price };
    default: return {
      ...common, kind: d.kind === 'trend' ? 'line' : 'box',
      from_time: formatMarketTime(d.a.time), from_price: d.a.price, to_time: formatMarketTime(d.b.time), to_price: d.b.price,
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
    const value = input[key];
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
