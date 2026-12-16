const WORD = /[\p{L}\p{N}]/u;

/** Words in TEXT: whitespace-separated tokens with a letter or digit. For ORG, skip planning lines, drawers, src/example/comment/export
 *  blocks, `# comment` lines, `#+KEY:` names, and trailing `:tags:` on headings (a TODO keyword still counts). */
export function wordCount(text: string, org = false) {
  let n = 0, drawer = false, block = false;
  for (let line of text.split("\n")) {
    if (org) {
      const t = line.trim();
      if (block) { block = !/^#\+end_\w+/i.test(t); continue; }
      if (/^#\+begin_(src|example|comment|export)\b/i.test(t)) { block = true; continue; }
      if (/^#\+(begin|end)_\w+/i.test(t) || /^#(\s|$)/.test(t)) continue;
      if (drawer) { drawer = !/^:END:$/i.test(t); continue; }
      if (/^:[\w-]+:$/.test(t) && !/^:END:$/i.test(t)) { drawer = true; continue; }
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
