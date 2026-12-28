import { el } from './dom';

/** How far the mouse has to move before a press counts as dragging and not as a click. */
const START_DISTANCE = 6;

export interface Drag<Target> {
  /** What follows the mouse while it is not over a target. */
  label: string;
  /** Says what dropping on a target does, or null if nothing can be dropped there. */
  describe(target: Target): string | null;
  drop(target: Target): void;
}

/**
 * Starts dragging once the mouse has moved far enough. Works with pointer events, because the
 * browser's own drag and drop behaves differently in every desktop window. Escape cancels it.
 */
export function startDrag<Target extends { element: HTMLElement }>(
  press: PointerEvent, targets: () => readonly Target[], drag: Drag<Target>,
): void {
  if (press.button !== 0 || !press.isPrimary) return;
  const ghost = el('div', { className: 'drag-label' });
  let dragging = false;
  let over: Target | null = null;

  const move = (e: PointerEvent) => {
    if (e.pointerId !== press.pointerId) return;
    // The button may have been released outside the window.
    if (!(e.buttons & 1)) return finish();
    if (!dragging) {
      if (Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) < START_DISTANCE) return;
      dragging = true;
      document.body.classList.add('dragging');
      document.body.append(ghost);
    }
    const hit = document.elementFromPoint(e.clientX, e.clientY);
    const target = targets().find((t) => t.element.contains(hit)) ?? null;
    const action = target && drag.describe(target);
    over?.element.classList.remove('drop');
    over = action ? target : null;
    over?.element.classList.add('drop');
    ghost.textContent = action ?? drag.label;
    ghost.classList.toggle('ready', over !== null);
    // Stays inside the window, on the other side of the mouse if there is no room.
    const { offsetWidth: width, offsetHeight: height } = ghost;
    const x = e.clientX + 14 + width > innerWidth ? e.clientX - 10 - width : e.clientX + 14;
    const y = Math.min(e.clientY + 14, innerHeight - height);
    ghost.style.transform = `translate(${x}px, ${y}px)`;
  };

  const finish = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', finish);
    window.removeEventListener('blur', finish);
    window.removeEventListener('keydown', key, { capture: true });
    over?.element.classList.remove('drop');
    over = null;
    ghost.remove();
    document.body.classList.remove('dragging');
    if (!dragging) return;
    // Releasing the button may also count as a click on what was dragged.
    const swallow = (e: MouseEvent) => { e.stopPropagation(); e.preventDefault(); };
    window.addEventListener('click', swallow, { capture: true });
    setTimeout(() => window.removeEventListener('click', swallow, { capture: true }));
  };

  const up = (e: PointerEvent) => {
    if (e.pointerId !== press.pointerId) return;
    const target = over;
    finish();
    if (target) drag.drop(target);
  };

  const key = (e: KeyboardEvent) => {
    if (e.key !== 'Escape' || !dragging) return;
    e.preventDefault();
    e.stopPropagation();
    // The button is still pressed, so the click that follows is caught when it is released.
    window.addEventListener('pointerup', finish, { once: true });
    finish();
  };

  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
  window.addEventListener('pointercancel', finish);
  window.addEventListener('blur', finish);
  window.addEventListener('keydown', key, { capture: true });
}
