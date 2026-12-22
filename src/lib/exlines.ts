// Pure helpers behind the ex commands `:m`, `:t`/`:co`, `:>` and `:<`: line-range edits on a note's lines.
/** A replacement of the text range [from, to) with INSERT, and the 0-based line the cursor ends on. */
export type LineEdit = { from: number; to: number; insert: string; cursor: number };

/** Replace whole lines [a, b) of LINES (0-based) with TEXT, as a character edit (the last line has no trailing newline). */
function swap(lines: string[], a: number, b: number, text: string[]): { from: number; to: number; insert: string } {
  const n = lines.length, start = (i: number) => lines.slice(0, i).reduce((s, l) => s + l.length + 1, 0);
  const len = start(n) - 1, body = text.join("\n");
  if (b < n) return { from: start(a), to: start(b), insert: text.length ? body + "\n" : "" };
  return a < n ? { from: start(a), to: len, insert: body } : { from: len, to: len, insert: "\n" + body };
}

/** Resolve an address (`5`, `.`, `$`, `'a`, `+2`, `$-1`, `0`) to a line number, 0 = above line 1; null when it is bad.
 *  CUR and LAST are 1-based; MARK gives a mark's 1-based line. */
export function address(s: string, cur: number, last: number, mark: (m: string) => number | undefined): number | null {
  const m = /^\s*(\d+|\.|\$|'.)?((?:\s*[+-]\s*\d*)*)\s*$/.exec(s);
  if (!m || (m[1] === undefined && !m[2])) return null;
  let n = m[1] === undefined || m[1] === "." ? cur : m[1] === "$" ? last : m[1][0] === "'" ? mark(m[1][1]) : +m[1];
  if (n === undefined) return null;
  for (const [, sign, d] of m[2].matchAll(/([+-])\s*(\d*)/g)) n += (sign === "-" ? -1 : 1) * (d === "" ? 1 : +d);
  return n < 0 || n > last ? null : n;
}

/** Move lines A..B (0-based, inclusive) below line DEST (1-based, 0 = to the top); an error string when DEST is inside the range. */
export function moveLines(lines: string[], a: number, b: number, dest: number): LineEdit | string {
  if (dest > a && dest <= b) return "Cannot move a range of lines into itself";
  const moved = lines.slice(a, b + 1);
  if (dest > b) return { ...swap(lines, a, dest, [...lines.slice(b + 1, dest), ...moved]), cursor: dest - 1 };
  return { ...swap(lines, dest, b + 1, [...moved, ...lines.slice(dest, a)]), cursor: dest + b - a };
}

/** Copy lines A..B below line DEST (1-based, 0 = to the top). */
export const copyLines = (lines: string[], a: number, b: number, dest: number) => insertLines(lines, dest, lines.slice(a, b + 1));

/** Insert TEXT as lines below line DEST (1-based, 0 = at the top). */
export function insertLines(lines: string[], dest: number, text: string[]): LineEdit {
  return { ...swap(lines, dest, dest, text), cursor: dest + text.length - 1 };
}

/** `:r NOTE`: TEXT's lines without the file header (a leading `:PROPERTIES:` drawer, `#+` keyword lines) and the blank lines after it. */
export function stripHeader(text: string): string[] {
  const l = text.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n");
  let i = 0;
  for (;;) {
    if (/^\s*:PROPERTIES:\s*$/i.test(l[i] ?? "")) {
      let j = i + 1;
      while (j < l.length && !/^\s*:END:\s*$/i.test(l[j])) j++;
      if (j >= l.length) break;
      i = j + 1;
    } else if (/^#\+/.test(l[i] ?? "")) i++;
    else break;
  }
  while (i < l.length && !l[i].trim()) i++;
  return l.slice(i);
}

/** Shift lines A..B right (DIR 1) or left (-1) by COUNT UNITs of indent; blank lines stay empty. Returns the new lines. */
export function shiftLines(lines: string[], a: number, b: number, dir: 1 | -1, count: number, unit: string): string[] {
  const out = lines.slice(), w = unit === "\t" ? 8 : unit.length;
  for (let i = a; i <= b; i++) {
    if (!/\S/.test(out[i])) continue;
    if (dir > 0) { out[i] = unit.repeat(count) + out[i]; continue; }
    let s = out[i];
    for (let k = 0; k < count; k++) s = s.startsWith("\t") ? s.slice(1) : s.replace(new RegExp(`^ {1,${w}}`), "");
    out[i] = s;
  }
  return out;
}
