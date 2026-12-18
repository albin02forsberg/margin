const WORD = /[\p{L}\p{N}]/u;
const DRAWER_END = /^:END:$/i;

/** Words in TEXT: whitespace-separated tokens with a letter or digit. For ORG, skip planning lines, drawers, src/example/comment/export
 *  blocks, `# comment` lines, `#+KEY:` names, and trailing `:tags:` on headings (a TODO keyword still counts). */
export function wordCount(text: string, org = false) {
  let n = 0, drawer = false, block: RegExp | null = null;
  const lines = text.split("\n");
  // memoised "is there a later line matching RE": caches the next match index (-1 = none), rescanning only once I passes it, so linear overall
  const nx = new Map<string, number>();
  const later = (i: number, re: RegExp) => {
    let j = nx.get(re.source) ?? 0;
    if (j >= 0 && j <= i) { for (j = i + 1; j < lines.length && !re.test(lines[j].trim()); j++); if (j >= lines.length) j = -1; nx.set(re.source, j); }
    return j >= 0;
  };
  for (let i = 0; i < lines.length; i++) {
    let line = lines[i];
    if (org) {
      const t = line.trim();
      if (block) { if (block.test(t)) block = null; continue; }
      const b = /^#\+begin_(src|example|comment|export)\b/i.exec(t);
      if (b) {
        // only a block closed by its own #+end_<name> hides text; an unterminated one counts as prose
        const end = new RegExp(`^#\\+end_${b[1]}\\s*$`, "i");
        if (later(i, end)) block = end;
        continue;
      }
      if (/^#\+(begin|end)_\w+/i.test(t) || /^#(\s|$)/.test(t)) continue;
      if (drawer) { drawer = !/^:END:$/i.test(t); continue; }
      // only a drawer closed by a later :END: hides text; an unterminated one counts as prose (#1507)
      if (/^:[\w-]+:$/.test(t) && !/^:END:$/i.test(t) && later(i, DRAWER_END)) { drawer = true; continue; }
      if (/^(SCHEDULED|DEADLINE|CLOSED):/.test(t)) continue;
      line = line.replace(/^\s*#\+\w+:/, "");
      if (/^\*+\s/.test(line)) line = line.replace(/\s:[\w@#%:-]+:\s*$/, "");
    }
    for (const w of line.split(/\s+/)) if (WORD.test(w)) n++;
  }
  return n;
}

/** Words in every non-empty selection range of S (vim visual-block, multiple cursors); undefined when nothing is selected. */
export function selectionWords(s: { selection: { ranges: readonly { from: number; to: number; empty: boolean }[] }; sliceDoc(from: number, to: number): string }, org = false) {
  const rs = s.selection.ranges.filter((r) => !r.empty);
  return rs.length ? rs.reduce((n, r) => n + wordCount(s.sliceDoc(r.from, r.to), org), 0) : undefined;
}

type SelState = { selection: { ranges: readonly { from: number; to: number; empty: boolean }[] }; doc: { length: number }; sliceDoc(from: number, to: number): string };

/** Lines (per text, a trailing newline is no extra line), words and characters (code points) of the non-empty selection
 *  ranges of S summed, else of the whole doc or the NARROWed range (#1495). */
export function countSummary(s: SelState, org = false, narrow?: { from: number; to: number } | null) {
  const rs = s.selection.ranges.filter((r) => !r.empty);
  const parts = (rs.length ? rs : [narrow ?? { from: 0, to: s.doc.length }]).map((r) => s.sliceDoc(r.from, r.to));
  const lines = (t: string) => (t ? t.replace(/\n$/, "").split("\n").length : 0);
  return {
    scope: rs.length ? "Selection" : "Note",
    lines: parts.reduce((n, t) => n + lines(t), 0),
    words: parts.reduce((n, t) => n + wordCount(t, org), 0),
    chars: parts.reduce((n, t) => n + [...t].length, 0),
  };
}

/** "Selection: 1 line, 3 words, 1,304 characters". */
export function formatCountSummary(c: ReturnType<typeof countSummary>) {
  const u = (n: number, w: string) => `${n.toLocaleString("en-US")} ${w}${n === 1 ? "" : "s"}`;
  return `${c.scope}: ${u(c.lines, "line")}, ${u(c.words, "word")}, ${u(c.chars, "character")}`;
}

/** `#+WORDGOAL: N` from the first 30 lines of TEXT; 0 when absent or not a positive integer. */
export function parseWordGoal(text: string) {
  for (const l of text.split("\n", 30)) { const m = /^\s*#\+WORDGOAL:\s*(\d+)\s*$/i.exec(l); if (m) return +m[1]; }
  return 0;
}

/** Status-bar label: "412 words", or "38 of 412 words" while text is selected; SCOPE ("heading") adds " in heading".
 *  GOAL > 0 makes it "412 / 1500 words". */
export function wordsLabel(doc: number, sel?: number, scope = "", goal = 0) {
  const n = (k: number) => `${k}${goal > 0 && k === doc ? ` / ${goal}` : ""} word${k === 1 && !goal ? "" : "s"}${scope && ` in ${scope}`}`;
  return sel == null ? n(doc) : `${sel} of ${n(doc)}`;
}

/** Mode-line position of HEAD in DOC: "L12:C4", both 1-based (#1448). */
export function lineCol(doc: { lineAt(pos: number): { number: number; from: number } }, head: number) {
  const l = doc.lineAt(head);
  return `L${l.number}:C${head - l.from + 1}`;
}

/** Mode-line scroll position like Emacs: "All" (fits), "Top", "Bot" or "NN%" (#1463). */
export function bufferPos(scrollTop: number, clientHeight: number, scrollHeight: number) {
  if (!(scrollHeight > clientHeight)) return "All";
  if (scrollTop <= 0) return "Top";
  if (scrollTop + clientHeight >= scrollHeight - 1) return "Bot";
  return `${Math.round((scrollTop / (scrollHeight - clientHeight)) * 100)}%`;
}
