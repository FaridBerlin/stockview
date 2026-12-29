import type { StockChart } from './chart';
import { $, el } from './dom';
import { engine } from './engine';
import { direction, signed } from './format';
import { CANDLE_NAMES } from './ranges';
import { MethodLayer, type MethodPalette } from './method-layer';
import type { MethodInfo, MethodResult, Setup, Timeframe } from './types';

/** How often finished candles are looked for when no new one starts, such as after the close. */
const REFRESH_INTERVAL = 15_000;

const GROUPS = [['day', 'Day trading'], ['swing', 'Week trading'], ['both', 'Day or week trading']] as const;

function outcomeText({ outcome, result }: Setup): string {
  const size = `${signed(result, 1)} times the risk`;
  switch (outcome) {
    case 'open': return `Still open, ${size} at the last close.`;
    case 'target': return `Reached the target, ${size}.`;
    case 'stop': return `Stopped out, ${size}.`;
    case 'rule': return `Closed by the exit rule, ${size}.`;
    case 'dayEnd': return `Closed at the end of the day, ${size}.`;
  }
}

/** The list of trading methods to choose from. */
export class MethodList {
  private all: MethodInfo[] = [];

  constructor(private readonly choose: (method: MethodInfo) => void) {}

  get ids(): string[] { return this.all.map((m) => m.id); }

  find(id: string | null): MethodInfo | null { return this.all.find((m) => m.id === id) ?? null; }

  async load(): Promise<void> {
    this.all = await engine.methods();
    $('methods').replaceChildren(...GROUPS.flatMap(([style, title]) => [
      el('h2', { textContent: title }),
      ...this.all.filter((m) => m.style === style).map((m) => {
        const button = el('button', { type: 'button', title: m.idea, textContent: m.name, onclick: () => this.choose(m) });
        button.dataset.method = m.id;
        button.setAttribute('aria-pressed', 'false');
        return button;
      }),
    ]));
  }

  mark(active: MethodInfo | null): void {
    for (const button of $('methods').querySelectorAll<HTMLElement>('button')) {
      button.setAttribute('aria-pressed', String(button.dataset.method === active?.id));
    }
  }
}

/** The trading method on one chart, and everything shown for it. */
export class Methods {
  private current: MethodInfo | null = null;
  private result: MethodResult | null = null;
  /** The setup shown in detail, by its time. Null follows the newest one. */
  private chosen: number | null = null;
  /** Whether the user opened the explanation. It starts closed for every method, so the chart stays clear. */
  private explained = false;
  private readonly layer: MethodLayer;

  constructor(
    private readonly chart: StockChart,
    /** The method's name above the chart. It opens and closes the panel. */
    private readonly name: HTMLButtonElement,
    private readonly panel: HTMLElement,
    palette: () => MethodPalette,
    private readonly on: {
      /** The chart shown now, to ignore answers for one the user has left. */
      chartId(): number;
      timeframe(): Timeframe;
      /** Opens another chart if the active method needs one, and then calls `chartChanged`. */
      fitChart(): Promise<void>;
      sourceId(): string;
      /** A method does not work on the chart that was opened. */
      turnedOff(method: MethodInfo): void;
      change(): void;
      /** Lines the user switched off, as method and name. They stay off on every chart. */
      hidden: Set<string>;
      hiddenChanged(): void;
      error(reason: unknown): void;
    },
  ) {
    this.layer = new MethodLayer(chart, palette);
    name.addEventListener('click', () => this.explain(!this.explained));
    for (const part of [name, panel]) {
      part.addEventListener('keydown', (e) => {
        if (e.key !== 'Escape' || !this.explained) return;
        e.stopPropagation();
        this.explain(false);
      });
    }
    window.setInterval(() => void this.refresh(), REFRESH_INTERVAL);
  }

  get active(): MethodInfo | null { return this.current; }

  get currentId(): string | null { return this.current?.id ?? null; }

  /** Shows a method, or none, and waits until it is applied. */
  async show(method: MethodInfo | null): Promise<void> {
    if (method === this.current) return this.refresh();
    this.current = method;
    this.explained = false;
    await this.on.fitChart();
  }

  /** Chooses the method for a chart that is about to be opened. */
  prepare(method: MethodInfo | null): void {
    this.current = method;
    this.result = null;
    this.explained = false;
  }

  /** The active method and what it found, or null. */
  report(): { info: MethodInfo; result: MethodResult } | null {
    return this.current && this.result && { info: this.current, result: this.result };
  }

  /** Call after another chart was opened. Turns the method off if it does not work there. */
  async chartChanged(): Promise<void> {
    this.chosen = null;
    this.result = null;
    const unsuitable = this.current?.timeframes.includes(this.on.timeframe()) === false ? this.current : null;
    if (unsuitable) this.current = null;
    this.render();
    if (unsuitable) this.on.turnedOff(unsuitable);
    await this.refresh();
  }

  /** Applies the method again, which picks up candles that have finished since. */
  async refresh(): Promise<void> {
    const method = this.current;
    const chart = this.on.chartId();
    if (!method) return;
    try {
      const result = await engine.applyMethod(chart, method.id);
      if (method !== this.current || chart !== this.on.chartId()) return;
      if (JSON.stringify(result) === JSON.stringify(this.result)) return;
      this.result = result;
      this.render();
    } catch (error) {
      this.on.error(error);
    }
  }

  /** Opens or closes the explanation. */
  private explain(open: boolean): void {
    const inside = this.panel.contains(document.activeElement);
    this.explained = open;
    this.renderPanel();
    if (!open && inside) this.name.focus();
  }

  private render(): void {
    this.renderPanel();
    this.on.change();
  }

  renderPanel(): void {
    const { current: method, result, panel, name } = this;
    const { hidden } = this.on;
    name.hidden = !method;
    name.textContent = method?.name ?? '';
    name.setAttribute('aria-expanded', String(this.explained));
    panel.hidden = !method || !result || !this.explained;
    if (!method || !result) {
      this.layer.show(null);
      panel.replaceChildren();
      return;
    }
    const { setups } = result;
    const found = setups.findIndex((s) => s.time === this.chosen);
    const index = found < 0 ? setups.length - 1 : found;
    const setup = setups[index];
    const isHidden = (name: string) => hidden.has(`${method.id} ${name}`);
    this.layer.show(method, result.lines.filter((l) => !isHidden(l.name)), setups, setup, result.parts);

    const close = el('button', { type: 'button', className: 'remove', title: 'Close', textContent: '×', onclick: () => this.explain(false) });
    close.setAttribute('aria-label', 'Close the explanation');
    const active = document.activeElement;
    const focused = active instanceof HTMLElement && panel.contains(active) ? active.dataset.step : undefined;
    const scrolled = panel.scrollTop;
    panel.replaceChildren(
      el('header', {},
        el('h2', { textContent: method.name }),
        ...result.lines.map((l) => {
          const box = el('input', {
            type: 'checkbox', checked: !isHidden(l.name),
            onchange: () => {
              if (box.checked) hidden.delete(`${method.id} ${l.name}`);
              else hidden.add(`${method.id} ${l.name}`);
              this.on.hiddenChanged();
            },
          });
          box.dataset.step = l.name;
          return el('label', { title: 'Show this line' }, box, el('span', { className: `swatch ${l.look}` }), l.name);
        }),
        close),
      el('section', { className: 'rules' },
        el('p', { textContent: method.idea }),
        el('p', {}, el('b', { textContent: 'Enter: ' }), method.entry),
        el('p', {}, el('b', { textContent: 'Leave: ' }), method.exit),
        el('p', { className: 'soft', textContent: `The rules use ${CANDLE_NAMES[this.on.timeframe()].toLowerCase()}, also when the chart shows shorter ones.` })),
      setup ? this.setupSection(setup, index) : el('section', {},
        el('h3', { textContent: 'No setup on this chart' }),
        el('p', { textContent: 'The entry rule was not met in the prices shown here.' })),
      this.historySection(method, result),
    );
    panel.scrollTop = scrolled;
    if (focused) panel.querySelector<HTMLElement>(`[data-step="${CSS.escape(focused)}"]`)?.focus();
  }

  private setupSection(setup: Setup, index: number): HTMLElement {
    const setups = this.result!.setups;
    const newest = index === setups.length - 1;
    const step = (name: string, label: string, to: Setup | undefined) => {
      const button = el('button', {
        type: 'button', textContent: label, disabled: !to,
        onclick: () => {
          if (!to) return;
          this.chosen = to === setups.at(-1) ? null : to.time;
          this.renderPanel();
          if (to === setup) {
            // The panel could cover the setup.
            this.explain(false);
            this.chart.focus(to.time, to.until);
          }
          else this.chart.reveal(to.time, to.until);
        },
      });
      button.dataset.step = name;
      return button;
    };
    const level = (name: string, value: string) => el('div', {}, el('dt', { textContent: name }), el('dd', { textContent: value }));
    const heading = `${setup.side === 'buy' ? 'Buy' : 'Short'}, ${this.chart.formatBarTime(setup.time)}`;
    return el('section', {},
      el('h3', { textContent: `${newest ? 'Last setup' : 'Earlier setup'}: ${heading}` }),
      el('dl', {},
        level('Entry', this.chart.formatPrice(setup.entry)),
        level('Stop', this.chart.formatPrice(setup.stop)),
        level('Target', setup.target === null ? 'By rule' : this.chart.formatPrice(setup.target))),
      el('p', { textContent: `${setup.reason.charAt(0).toUpperCase()}${setup.reason.slice(1)}.` }),
      el('p', { textContent: outcomeText(setup), className: direction(setup.result) }),
      el('div', { className: 'steps' },
        step('older', 'Older', setups[index - 1]), step('newer', 'Newer', setups[index + 1]), step('show', 'Show on chart', setup)));
  }

  private historySection(method: MethodInfo, { summary, since }: MethodResult): HTMLElement {
    const { closed, won, average } = summary;
    const section = el('section', { className: 'history' }, el('h3', { textContent: 'On this chart so far' }));
    if (closed && since !== null) {
      const setups = closed === 1 ? '1 closed setup' : `${closed} closed setups`;
      section.append(el('p', {
        textContent: `${setups} since ${this.chart.formatBarTime(since)}, ${won} with a profit. On average ${signed(average)} times the risk each, before costs. The risk is the distance from entry to stop.`,
      }));
    }
    if (this.on.sourceId() === 'sample') {
      section.append(el('p', { textContent: 'These prices are invented, so the result says nothing about real stocks.' }));
    } else if (method.usesVolume) {
      section.append(el('p', { textContent: 'Live volume comes from one exchange only, so signals from the last 15 minutes are less reliable.' }));
    }
    section.append(el('p', { className: 'soft', textContent: 'These are fixed rules on past prices, not advice. No orders are placed.' }));
    return section;
  }
}
