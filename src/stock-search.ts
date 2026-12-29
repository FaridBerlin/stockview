import { $, el, setText } from './dom';
import type { StockInfo } from './types';

const DELAY = 80;

/** A search box that lists matching stocks while typing, and adds the one that is picked. */
export class StockSearch {
  private readonly box = $<HTMLInputElement>('stock-search');
  private readonly popup = $('stock-matches-box');
  private readonly list = $('stock-matches');
  private readonly error = $('add-stock-error');
  private matches: StockInfo[] = [];
  /** What `matches` belongs to, or null while there are none. */
  private shown: string | null = null;
  private active = 0;
  private timer = 0;
  private request = 0;

  constructor(private readonly on: {
    find(query: string): Promise<StockInfo[]>;
    /** Whether a stock is on the watchlist already. */
    listed(symbol: string): boolean;
    /** Something to say below the matches. */
    note(found: boolean): Node | null;
    pick(stock: StockInfo): Promise<void>;
    /** The user pressed the mouse on a match, perhaps to drag it. */
    drag(stock: StockInfo, e: PointerEvent): void;
    /** Handles typed text without a pick, such as several symbols. Returns what could not be found. */
    submit(text: string): Promise<{ left: string; problem: string }>;
  }) {
    this.box.addEventListener('input', () => {
      setText(this.error, '');
      clearTimeout(this.timer);
      this.timer = window.setTimeout(() => void this.search(), DELAY);
    });
    this.box.addEventListener('focus', () => void this.search());
    this.box.addEventListener('click', () => { if (this.popup.hidden) void this.search(); });
    this.box.addEventListener('blur', () => this.close());
    this.box.addEventListener('keydown', this.onKey);
    // Keeps the focus in the search box, which would otherwise close the list before the click counts.
    this.popup.addEventListener('pointerdown', (e) => e.preventDefault());
    this.popup.addEventListener('mousedown', (e) => e.preventDefault());
    $('add-stock').addEventListener('submit', (e) => {
      e.preventDefault();
      void this.submit();
    });
  }

  clear(): void {
    this.box.value = '';
    setText(this.error, '');
    this.close();
  }

  close(): void {
    clearTimeout(this.timer);
    this.request++;
    this.shown = null;
    this.matches = [];
    this.popup.hidden = true;
    this.box.setAttribute('aria-expanded', 'false');
    this.box.removeAttribute('aria-activedescendant');
  }

  private get query(): string { return this.box.value.trim(); }

  private async search(): Promise<void> {
    const mine = ++this.request;
    const query = this.query;
    // Several symbols are added together with Enter.
    if (query.includes(',')) return this.close();
    try {
      const matches = await this.on.find(query);
      if (mine !== this.request) return;
      this.matches = matches;
      this.shown = query;
      this.active = 0;
      this.render();
    } catch (error) {
      if (mine === this.request) this.fail('Could not search.', error);
    }
  }

  private render(): void {
    this.list.replaceChildren(...this.matches.map((stock, i) => {
      const row = el('li', { id: `stock-match-${i}`, title: stock.name },
        el('strong', { textContent: stock.symbol }),
        el('span', { className: 'company', textContent: stock.name }),
        el('small', { textContent: [stock.exchange, this.on.listed(stock.symbol) ? 'Added' : ''].filter(Boolean).join(' · ') }));
      row.setAttribute('role', 'option');
      row.addEventListener('pointermove', () => { if (this.active !== i) this.activate(i, false); });
      row.addEventListener('pointerdown', (e) => this.on.drag(stock, e));
      row.addEventListener('click', () => void this.pick(stock));
      return row;
    }));
    const note = this.on.note(this.matches.length > 0);
    $('stock-matches-note').replaceChildren(
      ...(this.matches.length ? [] : [`Nothing found for “${this.shown}”. `]), ...(note ? [note] : []));
    this.popup.hidden = false;
    this.box.setAttribute('aria-expanded', 'true');
    this.activate(0);
    this.list.scrollTop = 0;
  }

  private activate(index: number, scroll = true): void {
    this.active = index;
    [...this.list.children].forEach((row, i) => row.setAttribute('aria-selected', String(i === index)));
    const row = this.list.children[index];
    if (!row) return this.box.removeAttribute('aria-activedescendant');
    this.box.setAttribute('aria-activedescendant', row.id);
    if (scroll) row.scrollIntoView({ block: 'nearest' });
  }

  private readonly onKey = (e: KeyboardEvent): void => {
    if (e.key === 'Escape') {
      e.preventDefault();
      this.close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (this.popup.hidden) return void this.search();
      const count = this.matches.length;
      if (count) this.activate((this.active + (e.key === 'ArrowDown' ? 1 : count - 1)) % count);
    }
  };

  private async submit(): Promise<void> {
    const query = this.query;
    // The list may lag behind fast typing, so it only counts if it belongs to the current text.
    const chosen = this.shown === query ? this.matches[this.active] : undefined;
    if (chosen) return this.pick(chosen);
    if (!query) return;
    this.close();
    try {
      const { left, problem } = await this.on.submit(query);
      // Loading takes a moment, and the user may have typed something new meanwhile.
      if (this.query === query) this.box.value = left;
      setText(this.error, problem);
    } catch (error) {
      this.fail('Could not add this.', error);
    }
  }

  private async pick(stock: StockInfo): Promise<void> {
    this.clear();
    try {
      await this.on.pick(stock);
    } catch (error) {
      this.fail('Could not add this.', error);
    }
  }

  private fail(what: string, error: unknown): void {
    this.close();
    setText(this.error, `${what} ${error instanceof Error ? error.message : String(error)}`);
  }
}
