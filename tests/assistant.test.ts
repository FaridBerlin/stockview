import { describe, expect, it } from 'vitest';
import { checkArguments, commandRunner, describeCommands } from '../src/assistant';
import { quoted, signed } from '../src/format';
import { NEW_YORK, formatMarketTime, parseMarketTime } from '../src/market-time';

const log: string[] = [];
const commands = {
  slow: {
    description: 'Waits.',
    arguments: { price: { type: 'number', description: 'The price' }, color: { type: 'string', description: 'Color', choices: ['red', 'green'], optional: true } },
    run: async ({ price }: Record<string, unknown>) => {
      log.push(`start ${price}`);
      await new Promise((done) => setTimeout(done, 5));
      log.push(`end ${price}`);
      return price;
    },
  },
} as const;

describe('assistant commands', () => {
  it('runs one after the other and keeps going after an error', async () => {
    const run = commandRunner(commands);
    const answers = await Promise.all([
      run({ command: 'slow', arguments: { price: 1 } }),
      run({ command: 'toString' }),
      run(null),
      run({ command: 'slow', arguments: { price: '2.5' } }),
    ]);
    expect(answers[0]).toEqual({ result: 1 });
    expect(answers[1]).toHaveProperty('error');
    expect(answers[2]).toHaveProperty('error');
    expect(answers[3]).toEqual({ result: 2.5 });
    expect(log).toEqual(['start 1', 'end 1', 'start 2.5', 'end 2.5']);
  });

  it('explains wrong arguments', () => {
    const check = (given: unknown) => () => checkArguments(commands.slow, given);
    expect(check({})).toThrow('price is missing');
    expect(check({ price: 'high' })).toThrow('must be a number');
    expect(check({ price: 1, color: 'blue' })).toThrow('red, green');
    expect(check({ price: 1, size: 2 })).toThrow('Unknown argument size');
    expect(checkArguments({ arguments: { chart: { type: 'string', description: 'Chart', choices: ['1', '2'] } } }, { chart: 2 })).toEqual({ chart: '2' });
    expect(check([1])).toThrow('must be an object');
  });

  it('describes itself as JSON Schema', () => {
    expect(describeCommands(commands)[0]?.parameters).toEqual({
      type: 'object',
      properties: { price: { type: 'number', description: 'The price' }, color: { type: 'string', description: 'Color', enum: ['red', 'green'] } },
      required: ['price'],
      additionalProperties: false,
    });
  });
});

describe('market time', () => {
  it('reads what it writes, in summer and winter', () => {
    for (const zone of [NEW_YORK, 'Europe/London', 'Europe/Berlin', 'Europe/Helsinki']) for (const text of ['2026-07-01 09:30', '2026-12-23 15:55', '2026-03-08 12:00', '2026-01-01 00:00']) {
      expect(formatMarketTime(parseMarketTime(text, zone).time, zone)).toBe(text);
    }
    expect(parseMarketTime('2026-12-23', NEW_YORK)).toEqual({ time: Date.UTC(2026, 11, 23, 5) / 1000, wholeDay: true });
    expect(parseMarketTime('2026-12-23 09:00', 'Europe/Berlin').time).toBe(Date.UTC(2026, 11, 23, 8) / 1000);
  });

  it('refuses everything else', () => {
    for (const text of ['yesterday', '2026-02-30', '2026-12-23 25:00', '']) expect(() => parseMarketTime(text, NEW_YORK)).toThrow('is not a time');
  });
});

describe('prices', () => {
  it('are written with the decimals the stock needs', () => {
    expect(quoted(19.325, 'EUR', 3)).toBe('€19.325');
    expect(quoted(1890, 'GBX', 2)).toBe('1,890.00p');
    expect(quoted(118.3, 'USD')).toBe('118.30');
    expect(signed(0.005, 3)).toBe('+0.005');
  });
});
