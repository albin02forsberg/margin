/** Index to focus when Tab/Shift+Tab is pressed among `n` focusables with `cur` focused (-1 = none, e.g. the dialog root); -1 result = focus the root, null = let the browser move focus. */
export function tabTarget(n: number, cur: number, shift: boolean): number | null {
  if (!n) return -1;
  if (shift) return cur <= 0 ? n - 1 : null;
  return cur === n - 1 ? 0 : null;
}

const FOCUSABLE = 'a[href],button,input,select,textarea,[tabindex]:not([tabindex="-1"])';

/** Keep Tab focus inside a modal dialog `box` (call first in its keydown handler; ignores other keys). */
export function trapTab(e: KeyboardEvent, box: HTMLElement) {
  if (e.key !== "Tab") return;
  const els = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((x) => !(x as HTMLButtonElement).disabled && !x.hidden && x.offsetParent !== null);
  const t = tabTarget(els.length, els.indexOf(document.activeElement as HTMLElement), e.shiftKey);
  if (t === null) return;
  e.preventDefault();
  (t < 0 ? box : els[t]).focus();
}
