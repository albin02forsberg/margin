// Org motions and text objects for vim (#1553): `]]` / `[[` / `g{` between headings, `ah` / `ih` / `aS` / `iS`.
// All take and return 1-based line numbers; null means "nothing there" (the key does nothing).
import type { EditorState } from "@codemirror/state";
import { headingAt, level, subtreeEnd } from "./narrow.ts";

export type Lines = { from: number; to: number };

/** The COUNTth heading after (DIR 1) or before (-1) line N, or the farthest one when there are fewer; null if none. */
export function headingStep(state: EditorState, n: number, dir: 1 | -1, count = 1): number | null {
  let found: number | null = null;
  for (let i = n + dir; count > 0 && i >= 1 && i <= state.doc.lines; i += dir)
    if (level(state.doc.line(i).text)) { found = i; count--; }
  return found;
}

/** The COUNTth ancestor heading of the heading at or above line N (org's `outline-up-heading`), or null. */
export function parentHeading(state: EditorState, n: number, count = 1): number | null {
  let h = headingAt(state, n), found: number | null = null;
  while (h && count-- > 0) {
    const lvl = level(state.doc.line(h).text);
    let i = h - 1;
    while (i >= 1 && !(level(state.doc.line(i).text) && level(state.doc.line(i).text) < lvl)) i--;
    if (i < 1) break;
    found = h = i;
  }
  return found;
}

/** `ah`: the heading at or above line N with its subtree; `ih` (INNER): its body up to the next heading of any level. */
export function headingObject(state: EditorState, n: number, inner: boolean): Lines | null {
  const h = headingAt(state, n);
  if (!h) return null;
  if (!inner) return { from: h, to: subtreeEnd(state, h) };
  let i = h + 1;
  while (i <= state.doc.lines && !level(state.doc.line(i).text)) i++;
  // The empty line after a final newline belongs to no body (as in subtreeEnd).
  if (i > state.doc.lines && i - 1 > h && state.doc.line(i - 1).text === "") i--;
  return i - 1 > h ? { from: h + 1, to: i - 1 } : null;
}

const BEGIN = /^\s*#\+begin_src\b/i, END = /^\s*#\+end_src\b/i;

/** `aS`: the `#+begin_src` block around line N with its fences; `iS` (INNER): the lines between them. null outside one. */
export function srcObject(state: EditorState, n: number, inner: boolean): Lines | null {
  let start = 0;
  for (let i = 1; i <= state.doc.lines; i++) {
    const t = state.doc.line(i).text;
    if (!start) {
      if (i > n) return null;
      if (BEGIN.test(t)) start = i;
    } else if (END.test(t)) {
      if (n <= i) return !inner ? { from: start, to: i } : i - start > 1 ? { from: start + 1, to: i - 1 } : null;
      start = 0;
    }
  }
  return null;
}
