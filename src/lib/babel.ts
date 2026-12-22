// Code blocks run on demand (Ctrl+Enter / Space i r, like org-babel): find the block, write #+RESULTS: under it.
import { align, cells } from "./orgtable.ts";

/** A `#+begin_src LANG … #+end_src` block: its language, code (org's `,*` / `,#+` escapes undone),
 *  indentation and the offsets of the start of its `#+begin_src` line and the end of its `#+end_src` line. INLINE: an
 *  inline `src_LANG{code}` (FROM / END: the form's), with no begin line or `#+HEADER:` lines (its header args are the Job's). */
export type Src = { lang: string; code: string; indent: string; from: number; end: number; inline?: boolean };

type Line = { text: string; from: number; to: number };
function lines(text: string): Line[] {
  const out: Line[] = [];
  let from = 0;
  for (const t of text.split("\n")) { out.push({ text: t, from, to: from + t.length }); from += t.length + 1; }
  return out;
}

const BEGIN = /^(\s*)#\+begin_src(?:[ \t]+(\S+))?/i, END = /^\s*#\+end_src\b/i;

/** Every closed src block in TEXT, in order. */
export function srcBlocks(text: string): Src[] {
  const ls = lines(text), out: Src[] = [];
  for (let i = 0; i < ls.length; i++) {
    const b = BEGIN.exec(ls[i].text);
    if (!b) continue;
    let j = i + 1;
    while (j < ls.length && !END.test(ls[j].text)) j++;
    if (j === ls.length) break; // unclosed: nothing after it is a block either
    const code = ls.slice(i + 1, j).map((l) => l.text.replace(/^(\s*),(?=\*|#\+)/, "$1")).join("\n");
    out.push({ lang: b[2] ?? "", code, indent: b[1], from: ls[i].from, end: ls[j].to });
    i = j;
  }
  return out;
}

/** Start offsets of what "Run all code blocks" runs, in order: src blocks (not mermaid, nor a block that is itself a result
 *  (`:wrap src` puts one right under `#+RESULTS:`), so writing results never shifts the K-th entry to another block) and
 *  `#+CALL:` lines outside any block. */
export const runOrder = (text: string): number[] => {
  const ls = lines(text), blocks = srcBlocks(text)
    .filter((s) => s.lang.toLowerCase() !== "mermaid" && !RESULTS.test(text.slice(text.lastIndexOf("\n", s.from - 2) + 1, Math.max(0, s.from - 1))))
    .map((s) => s.from);
  const calls = [...bare(ls.map((l) => l.text))].filter((i) => /^\s*#\+call:/i.test(ls[i].text)).map((i) => ls[i].from);
  return [...blocks, ...calls].sort((a, b) => a - b);
};

/** A diagram's code as the key of its exported SVG (#942), the same as `export::diagram_key` in Rust: each line
 *  trimmed and its `,*` / `,#+` escape undone, blank lines dropped, so indentation and trailing newlines don't matter. */
export const diagramKey = (code: string) => code.split("\n").map((l) => l.trim().replace(/^,(?=\*|#\+)/, "")).filter(Boolean).join("\n");

/** The src block around offset POS (its begin and end lines count), else null. */
export const srcAt = (text: string, pos: number): Src | null => srcBlocks(text).find((s) => pos >= s.from && pos <= s.end) ?? null;

/** Index after the existing result starting at line J: `: ` lines, any begin/end block (`:wrap` makes them), a `:RESULTS:` drawer,
 *  `|` table lines or one file link. An unclosed block or drawer consumes nothing. */
function resultEnd(ls: Line[], j: number): number {
  const t = ls[j]?.text ?? "";
  if (/^\s*:( |$)/.test(t)) { while (j < ls.length && /^\s*:( |$)/.test(ls[j].text)) j++; return j; }
  const blk = /^\s*#\+begin_(\w+)/i.exec(t);
  const close = blk ? new RegExp(`^\\s*#\\+end_${blk[1]}\\b`, "i") : /^\s*:RESULTS:\s*$/i.test(t) ? /^\s*:END:\s*$/i : null;
  if (close) { for (let k = j + 1; k < ls.length; k++) if (close.test(ls[k].text)) return k + 1; return j; }
  if (/^\s*\|/.test(t)) { while (j < ls.length && /^\s*\|/.test(ls[j].text)) j++; return j; }
  return /^\s*\[\[file:[^\]]*\]\]\s*$/i.test(t) ? j + 1 : j;
}

const RESULTS = /^\s*#\+RESULTS(\[[^\]]*\])?:/i;

/** LS with their common leading whitespace removed (blank lines don't count). */
const dedent = (ls: string[]) => {
  const ind = (l: string) => /^\s*/.exec(l)![0].length, cut = Math.min(...ls.filter((l) => l.trim()).map(ind));
  return ls.map((l) => l.slice(Math.min(cut, ind(l))));
};

/** The text of the result in lines I..J-1: `: ` prefixes, a block's or drawer's begin/end lines and indentation removed. */
function resultBody(ls: Line[], i: number, j: number): string {
  let b = ls.slice(i, j).map((l) => l.text);
  if (/^\s*:( |$)/.test(b[0] ?? "")) return b.map((t) => t.replace(/^\s*:( |$)/, "")).join("\n");
  if (/^\s*(#\+begin_|:RESULTS:\s*$)/i.test(b[0] ?? "")) b = b.slice(1, -1);
  return dedent(b).map((l) => l.replace(/^(\s*),(?=\*|#\+|:end:\s*$)/i, "$1")).join("\n");
}

/** The `#+RESULTS:` line (and its result) right after the line ending at END, blank lines skipped, else null.
 *  HASH: the `[hash]` of org's `:cache` form `#+RESULTS[hash]:`, "" when none. */
export function resultsAt(text: string, end: number): { from: number; to: number; body: string; head: string; hash: string; colon: boolean; empty: boolean } | null {
  if (end >= text.length) return null;
  const base = end + 1, ls = lines(text.slice(base));
  let i = 0;
  while (i < ls.length && !ls[i].text.trim()) i++;
  const h = i < ls.length ? RESULTS.exec(ls[i].text) : null;
  if (!h) return null;
  const j = resultEnd(ls, i + 1);
  return { from: base + ls[i].from, to: base + ls[j - 1].to, body: resultBody(ls, i + 1, j), head: ls[i].text, hash: h[1]?.slice(1, -1) ?? "", colon: j > i + 1 && /^\s*:( |$)/.test(ls[i + 1].text), empty: j === i + 1 };
}

/** `:cache yes`'s key for a run: SHA-1 (hex) of the expanded CODE, the resolved VARS, the header ARGS but `:cache` and
 *  the `:stdin` text (STDIN; none keeps older keys). Not Emacs' hash, only a stable one: a hash Emacs wrote misses once and is rewritten. */
export async function cacheKey(code: string, vars: Var[], args: Record<string, string>, stdin?: string): Promise<string> {
  const a = Object.entries(args).filter(([k]) => k !== "cache").sort(([x], [y]) => (x < y ? -1 : x > y ? 1 : 0));
  const d = await crypto.subtle.digest("SHA-1", new TextEncoder().encode(JSON.stringify(stdin == null ? [code, vars, a] : [code, vars, a, stdin])));
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** The edit that puts OUTPUT under block SRC (or a `#+CALL:` line) as `#+RESULTS:` + `: ` lines (org's verbatim
 *  form, which no output can close early), replacing the `#+RESULTS:` (and its result) that follows, if any.
 *  NAME gives org's named form `#+RESULTS: name`, which `:var` reads. APPEND (`:results append`) adds the `: `
 *  lines after an existing result instead of replacing it; a result that is not `: ` lines (drawer, table, block) is
 *  first turned into `: ` lines (a drawer already holding `: ` lines becomes `: : x`) so the order is kept.
 *  WRAP (`:wrap quote`, bare `:wrap` is `results`; undefined for none) puts the output in `#+begin_quote … #+end_quote`
 *  instead, lines starting with `*` or `#+` comma-escaped (undone when read back); ignored when appending.
 *  HASH (`:cache yes`) writes `#+RESULTS[hash]:`; on append it replaces the old head's hash. TABLE: OUTPUT is an org
 *  table (`tableOutput`), written as it is; appended to a table (or empty result) it adds rows, to anything else `: ` lines.
 *  HEADER (`:var` gave the block a header row, which `tableOutput` re-adds): a first row repeating a headed old table's header is dropped.
 *  DRAWER (`:results drawer`): the output goes bare between `:results:` and `:end:` under `#+RESULTS:` (lines starting
 *  `*`, `#+` or `:END:` comma-escaped); WRAP and TABLE win over it, and appending to a drawer with DRAWER set adds inside it, before `:end:` (without it the drawer becomes `: ` lines).
 *  LINK (`:results file`): the result is `[[file:LINK]]` instead of OUTPUT; a file result is one link, so it always replaces. */
export function resultsChange(text: string, src: Pick<Src, "indent" | "end">, output: string, name = "", append = false, wrap?: string, hash = "", table = false, link = "", header = false, drawer = false): { from: number; to: number; insert: string } {
  const r = resultsAt(text, src.end), tbl = table && (!append || !r || r.empty || /^\s*\|/.test(r.body));
  if (link) {
    const res = `${src.indent}#+RESULTS${hash ? `[${hash}]` : ""}:${name ? " " + name : ""}\n${src.indent}[[file:${link}]]`;
    return r ? { from: r.from, to: r.to, insert: res } : { from: src.end, to: src.end, insert: "\n\n" + res };
  }
  const colon = (t: string) => t.split("\n").map((l) => (tbl ? src.indent + l : l ? `${src.indent}: ${l}` : `${src.indent}:`)).join("\n");
  const body = output.replace(/\n+$/, ""), lns = body ? "\n" + colon(body) : "", tag = hash ? `[${hash}]` : "";
  let res = `${src.indent}#+RESULTS${tag}:${name ? " " + name : ""}` + lns;
  const w = wrap === undefined || append ? null : /^(\w+)\s*(.*)$/.exec(wrap.trim() || "results");
  if (w) res = `${src.indent}#+RESULTS${tag}:${name ? " " + name : ""}\n${src.indent}#+begin_${w[1]}${w[2] ? " " + w[2] : ""}` + (body ? "\n" + body.split("\n").map((l) => src.indent + l.replace(/^(\s*)(?=\*|#\+)/, "$1,")).join("\n") : "") + `\n${src.indent}#+end_${w[1]}`;
  const dr = r && !r.empty && /^\s*:RESULTS:\s*$/i.test(text.slice(r.from + r.head.length + 1, r.to).split("\n", 1)[0]);
  const esc = (t: string) => t.split("\n").map((l) => src.indent + l.replace(/^(\s*)(?=\*|#\+|:end:\s*$)/i, "$1,")).join("\n");
  if (append && drawer && dr && !tbl && body) { const at = text.lastIndexOf("\n", r.to - 1) + 1; return { from: at, to: at, insert: esc(body) + "\n" }; }
  if (drawer && !w && !tbl && !(append && r)) res = `${src.indent}#+RESULTS${tag}:${name ? " " + name : ""}\n${src.indent}:results:` + (body ? "\n" + esc(body) : "") + `\n${src.indent}:end:`;
  if (r && append) {
    const head = hash ? r.head.replace(/#\+RESULTS(\[[^\]]*\])?:/i, `#+RESULTS${tag}:`) : r.head, hl = r.from + r.head.length;
    if (tbl && !r.empty && !r.colon && body) {
      const old = r.body.split("\n").map((l) => l.trim()), add = body.split("\n").map((l) => l.trim());
      const h = cells(add[0]);
      if (header && h && h.join("|") === cells(old[0])?.join("|") && cells(old[1] ?? "") === null) add.splice(0, cells(add[1] ?? "") === null ? 2 : 1);
      return { from: r.from, to: r.to, insert: head + "\n" + align([...old, ...add].map((l) => src.indent + l)).join("\n") };
    }
    if (r.colon || r.empty || tbl) return head === r.head ? { from: r.to, to: r.to, insert: lns } : { from: r.from, to: r.to, insert: head + text.slice(hl, r.to) + lns };
    return { from: r.from, to: r.to, insert: head + "\n" + colon(r.body) + lns };
  }
  return r ? { from: r.from, to: r.to, insert: res } : { from: src.end, to: src.end, insert: "\n\n" + res };
}

/** Header arguments of a `#+begin_src LANG :key value …` line: lowercased keys (without `:`), values joined by
 *  single spaces, double quotes around a value removed (`:shebang "#!/bin/sh -e"`; `x="a b"` stays one value);
 *  a key with no value maps to ""; repeated `:var`s are joined. */
export function headerArgs(line: string): Record<string, string> {
  const out: Record<string, string> = {};
  let key = "";
  for (const t of line.replace(BEGIN, "").match(/(?:[^\s"]*"[^"]*")+[^\s"]*|\S+/g) ?? []) {
    if (t.startsWith(":")) out[(key = t.slice(1).toLowerCase())] = key === "var" ? (out.var ?? "") : "";
    else if (key) out[key] += (out[key] ? " " : "") + t.replace(/^"(.*)"$/, "$1");
  }
  return out;
}

/** One file `tangleFiles` writes: PATH relative to the note's folder, its CONTENT, whether it gets `0755`
 *  (a block set `:shebang`), whether missing folders are created (`:mkdirp yes`) and how many blocks went in. */
export type Tangled = { path: string; content: string; exec: boolean; mkdirp: boolean; blocks: number };

const EXT: Record<string, string> = { python: "py", shell: "sh", "emacs-lisp": "el", elisp: "el", javascript: "js", typescript: "ts", ruby: "rb", rust: "rs", perl: "pl", node: "js", python3: "py" };

/** Org-babel-tangle for one note (NOTE: its file name): the blocks with `:tangle path` grouped by target in order,
 *  common indentation removed and joined by a blank line; `:tangle no` or none skips a block, `:tangle yes` names the
 *  file after the note (`notes.org` + sh → `notes.sh`). A file's first `:shebang` heads it. `:noweb` references are
 *  expanded; one that can't be is an error and nothing is tangled. */
export function tangleFiles(text: string, note: string): Tangled[] | { error: string } {
  const out = new Map<string, Tangled & { parts: string[]; shebang: string }>(), na = noteArgs(text), all = srcBlocks(text), idx = srcIndex(text, all);
  for (const s of all) {
    const a = blockArgs(text, s, na);
    let p = a.tangle?.trim();
    if (!p || p === "no") continue;
    if (p === "yes" && s.lang.toLowerCase() === "org") continue; // would overwrite the note itself
    if (p === "yes") p = note.replace(/\.org$/i, "") + "." + (EXT[s.lang.toLowerCase()] ?? s.lang.toLowerCase());
    p = p.replace(/\\/g, "/").replace(/^(\.\/)+/, "");
    const c = expandNoweb(text, s, "tangle", na, [], idx);
    if ("error" in c) return c;
    const f = out.get(p) ?? { path: p, content: "", exec: false, mkdirp: false, blocks: 0, parts: [], shebang: "" };
    f.parts.push(dedent(c.code.split("\n")).join("\n").replace(/\n+$/, ""));
    f.shebang ||= a.shebang ?? "";
    f.exec ||= !!a.shebang;
    f.mkdirp ||= a.mkdirp === "yes" || a.mkdirp === "t";
    f.blocks++;
    out.set(p, f);
  }
  return [...out.values()].map(({ parts, shebang, ...f }) => ({ ...f, content: (shebang ? shebang + "\n" : "") + parts.join("\n\n") + "\n" }));
}

/** What `:results` (from `headerArgs`) does with a run's output: `silent` (status bar only), `none` (dropped),
 *  `append` (added after the old result), else `replace` (the default; `output` / `value` is `valueCode`'s, others are ignored). */
export function resultsMode(args: Record<string, string>): "replace" | "silent" | "none" | "append" {
  const w = (args.results ?? "").toLowerCase().split(/\s+/);
  return (["silent", "none", "append"] as const).find((m) => w.includes(m)) ?? "replace";
}

/** `:results drawer` (or `raw`, which has no end marker to replace it by): the output goes in a `:results:` drawer. */
export const resultsDrawer = (args: Record<string, string>) => (args.results ?? "").toLowerCase().split(/\s+/).some((w) => w === "drawer" || w === "raw");

/** The `:wrap` of a block for `resultsChange`: `:results org` is `:wrap src org`, which an explicit `:wrap` overrides. */
export const resultsWrap = (args: Record<string, string>) => args.wrap ?? ((args.results ?? "").toLowerCase().split(/\s+/).includes("org") ? "src org" : undefined);

/** `:results table` (any order with the other `:results` words): the output is written as an org table (`tableOutput`). */
export const resultsTable = (args: Record<string, string>) => (args.results ?? "").toLowerCase().split(/\s+/).includes("table");

/** `:results file`: "file" (the code makes `:file`), "output" for `:results output file` (its stdout is written to `:file`),
 *  else "". Either way the result links the file. */
export const resultsFile = (args: Record<string, string>): "file" | "output" | "" => { const w = (args.results ?? "").toLowerCase().split(/\s+/); return !w.includes("file") ? "" : w.includes("output") ? "output" : "file"; };

/** The file a `:results file` / `output file` block (ARGS) makes: `:output-dir` + `:file`, relative to the note's folder with `/`
 *  separators, else null (no `:results file`). No `:file`, an absolute path or `..` is an error. */
export function fileTarget(args: Record<string, string>): string | null | { error: string } {
  if (!resultsFile(args)) return null;
  const f = args.file?.trim(), d = args["output-dir"]?.trim();
  if (!f) return { error: `:results ${resultsFile(args) === "output" ? "output file needs :file name.txt, the file its output goes to" : "file needs :file name.png, the file the code makes"}.` };
  const p = (d ? d + "/" + f : f).replace(/\\/g, "/").replace(/\/{2,}/g, "/");
  if (/^(\/|~|[A-Za-z]:)/.test(p) || p.split("/").includes("..")) return { error: `:file ${p}: the path must be relative to the note's folder, without ..` };
  return p.replace(/^(\.\/)+/, "");
}

/** VARS plus `file` = ABS (the `:file` path, absolute so a `:dir` doesn't move it), unless a `:var file=` is set: that one wins. */
export const withFile = (vars: Var[], abs: string): Var[] => (vars.some(([k]) => k === "file") ? vars : [...vars, ["file", abs, "str"]]);

/** OUTPUT as an aligned org table for table mode, else null (written as `: ` lines): `|` lines as they are, or a JSON
 *  array (python's / node's value under table mode, see `valueCode`) as rows, a flat array as one row; ragged rows are
 *  padded, `null` is an empty cell, `|` in a cell becomes `\vert`. HEADER (split off a table `:var` by `tableInput`)
 *  goes on top with a rule under it. Other text splits per line into cells on tabs (if any line has one) else whitespace,
 *  never commas; blank lines are dropped. An empty array is an empty table. */
export function tableOutput(output: string, header?: string): string | null {
  const ls = output.replace(/\n+$/, "").split("\n"), top = header ? [header, "|-"] : [];
  if (ls[0] && ls.every((l) => /^\s*\|/.test(l))) return align([...top, ...ls.map((l) => l.trim())]).join("\n");
  let v: unknown;
  try { v = JSON.parse(output); } catch { v = null; }
  const cell = (c: unknown) => (c == null ? "" : typeof c === "string" ? c : JSON.stringify(c)).replace(/\s*\n\s*/g, " ").replace(/\|/g, "\\vert");
  if (!Array.isArray(v)) { // plain text: tab-separated if any line has a tab, else whitespace runs; blank lines dropped
    const lines = ls.filter((l) => l.trim());
    if (!lines.length) return null;
    const tab = lines.some((l) => l.includes("\t"));
    v = lines.map((l) => (tab ? l.split("\t") : l.trim().split(/\s+/)).map((c) => c.trim()));
  }
  if (!Array.isArray(v)) return null;
  if (!v.length) return header ? align(top).join("\n") : "";
  const rows: unknown[][] = v.every(Array.isArray) ? v : [v], n = Math.max(...rows.map((r) => r.length), header ? cells(header)!.length : 0);
  return align([...top, ...rows.map((r) => "| " + Array.from({ length: n }, (_, i) => cell(r[i])).join(" | ") + " |")]).join("\n");
}

/** `name=value` pairs of a `:var` header argument or `#+CALL:` argument list (`x=totals, y="a b"`), values as written. */
export const parseVars = (spec: string): [string, string][] =>
  [...spec.matchAll(/([^\s=,()]+)\s*=\s*("[^"]*"|[^\s,()]+)/g)].map((m) => [m[1], m[2]]);

const AFFIL = /^\s*#\+(name|header|caption|attr_[\w-]+|plot)\s*:/i, NAME = /^\s*#\+name:\s*(\S+)/i;

/** The `#+NAME:` among the keyword lines right above the line starting at FROM, else "". */
function nameAbove(text: string, from: number): string {
  for (let e = from - 1; e > 0; ) { // E: the "\n" ending the line above
    const st = text.lastIndexOf("\n", e - 1) + 1, l = text.slice(st, e);
    if (!AFFIL.test(l)) break;
    const m = NAME.exec(l);
    if (m) return m[1];
    e = st - 1;
  }
  return "";
}

/** Name → first src block under `#+NAME:` (BLOCKS: `srcBlocks(text)`), so `<<ref>>`s needn't rescan the note each. */
function srcIndex(text: string, blocks = srcBlocks(text)): Map<string, Src> {
  const m = new Map<string, Src>();
  for (const s of blocks) { const n = nameAbove(text, s.from); if (n && !m.has(n)) m.set(n, s); }
  return m;
}

/** What `:var x=NAME` refers to: the src block under `#+NAME: NAME` with its results' text (null when it has none
 *  yet), else a named result (`#+RESULTS: NAME`, or `#+NAME: NAME` above results or a table) with no block; else null. */
export function named(text: string, name: string): { src: Src | null; result: string | null } | null {
  const src = srcBlocks(text).find((s) => nameAbove(text, s.from) === name);
  if (src) return { src, result: resultsAt(text, src.end)?.body ?? null };
  const ls = lines(text);
  for (let i = 0; i < ls.length; i++) {
    const t = ls[i].text;
    if (/^\s*#\+RESULTS(?:\[[^\]]*\])?:\s*(\S+)/i.exec(t)?.[1] === name) return { src: null, result: resultBody(ls, i + 1, resultEnd(ls, i + 1)) };
    if (NAME.exec(t)?.[1] !== name) continue;
    const r = i + 1 + +RESULTS.test(ls[i + 1]?.text ?? ""), j = resultEnd(ls, r);
    if (j > r || r > i + 1) return { src: null, result: resultBody(ls, r, j) };
  }
  return null;
}

/** A `#+CALL: name(x=1, y=totals)` line around POS: the block's name, its arguments and the line's indent and end. */
export type Call = { name: string; args: [string, string][]; indent: string; end: number };
export function callAt(text: string, pos: number): Call | null {
  const from = text.lastIndexOf("\n", pos - 1) + 1, nl = text.indexOf("\n", pos), end = nl < 0 ? text.length : nl;
  const m = /^(\s*)#\+call:\s*([^\s(]+)\s*(?:\((.*)\))?/i.exec(text.slice(from, end));
  return m ? { name: m[2], args: parseVars(m[3] ?? ""), indent: m[1], end } : null;
}

/** A run Ctrl+Enter does: block SRC with shell variables VARS (and input STDIN, from `:stdin`), its results written under AT (the block, or the
 *  `#+CALL:` line) as `#+RESULTS: NAME` (unnamed when NAME is ""). CODE: SRC's code, `:noweb` references expanded.
 *  HEADER: the header row `tableInput` split off the first table `:var`, put back on a table result (org's default).
 *  INLINE: an inline `src_` / `call_` form ran (its range and header args), whose result goes after it (`inlineResult`). */
export type Job = { src: Src; code: string; vars: Var[]; at: Pick<Src, "indent" | "end">; name: string; header?: string; stdin?: string; inline?: { from: number; to: number; head: string } };

/** An inline form in a line (org-babel inline): `src_LANG[header]{code}` (braces balanced) or
 *  `call_NAME[header](args)[header]`, starting the line or after a character that is no word character nor `-`, so
 *  `foo_call_x(` is prose. FROM / TO: offsets in the line (TO: after the last `}` / `)` / `]`); HEAD: its header args
 *  as written (a call's two brackets joined). */
export type Inline = { from: number; to: number; head: string } & ({ lang: string; code: string } | { name: string; args: [string, string][] });
export function inlineForms(line: string): Inline[] {
  const out: Inline[] = [];
  for (const m of line.matchAll(/(?<![\w-])(?:src_([^\s[\]{}]+)(?:\[([^\]]*)\])?\{|call_([^\s()[\]]+)(?:\[([^\]]*)\])?\(([^)]*)\)(?:\[([^\]]*)\])?)/g)) {
    const from = m.index!;
    if (m[3] != null) { out.push({ from, to: from + m[0].length, head: [m[4], m[6]].filter(Boolean).join(" "), name: m[3], args: parseVars(m[5]) }); continue; }
    let i = from + m[0].length, depth = 1;
    for (; i < line.length && depth; i++) depth += line[i] === "{" ? 1 : line[i] === "}" ? -1 : 0;
    if (!depth) out.push({ from, to: i, head: m[2] ?? "", lang: m[1], code: line.slice(from + m[0].length, i - 1) });
  }
  return out;
}

/** The inline form POS is in (its end excluded, so Ctrl+Enter right after `}` keeps its default), offsets in TEXT;
 *  none on keyword and comment lines, inside blocks or inside a `=verbatim=` / `~code~` span. */
export function inlineAt(text: string, pos: number): Inline | null {
  const from = text.lastIndexOf("\n", pos - 1) + 1, nl = text.indexOf("\n", pos), line = text.slice(from, nl < 0 ? text.length : nl);
  if (/^\s*#(\+|\s|$)/.test(line)) return null;
  const f = inlineForms(line).find((f) => pos - from >= f.from && pos - from < f.to);
  if (!f) return null;
  const spans = [...line.matchAll(/(?<![^\s({'"])([=~])[^\s=~](?:.*?[^\s])?\1(?![^\s.,;:!?')}"-])/g)].map((m) => [m.index!, m.index! + m[0].length]);
  if (spans.some(([a, b]) => f.from < b && f.to > a)) return null;
  const n = text.slice(0, from).split("\n").length - 1;
  let outside = false; // line N is no block's
  for (const i of bare(text.split("\n"))) if (i >= n) { outside = i === n; break; }
  return outside ? { ...f, from: from + f.from, to: from + f.to } : null;
}

/** The edit that puts OUTPUT right after inline form F as ` {{{results(=OUT=)}}}` (org's inline result), replacing
 *  the one already there. Only its first line goes in; `,` is escaped (a macro argument separator) and `}}}` broken,
 *  so the macro reads back whole. No output gives `{{{results()}}}`. LINK (`:results file`): `{{{results([[file:LINK]])}}}`. */
export function inlineResult(text: string, f: { to: number }, output: string, link = ""): { from: number; to: number; insert: string } {
  const esc = (s: string) => s.replace(/,/g, "\\,").replace(/\}\}\}/g, "}} }"), out = esc(output.replace(/^\n+/, "").split("\n")[0].trim());
  const old = /^[ \t]*\{\{\{results\(.*?\)\}\}\}/.exec(text.slice(f.to).split("\n", 1)[0]);
  return { from: f.to, to: f.to + (old?.[0].length ?? 0), insert: ` {{{results(${link ? `[[file:${esc(link)}]]` : out ? `=${out}=` : ""})}}}` };
}

/** The header of the first table among VARS (undefined: none, or that table had none). */
const headerOf = (vars: Var[]) => vars.find(([, v, k, h]) => k === "ref" && (h != null || tableRows(v)))?.[3];

/** A over B: B's keys win, except `:var`s, which are joined (A's first). */
const mergeArgs = (a: Record<string, string>, b: Record<string, string>) =>
  ({ ...a, ...b, ...(a.var && b.var ? { var: a.var + " " + b.var } : {}) });

/** Indices of LS outside closed `#+begin_…` / `#+end_…` blocks, whose lines are text, not keywords or headings
 *  (an unclosed one is a paragraph). */
function* bare(ls: string[]) {
  const open = new Set<string>(); // block names with no end after the lines scanned so far
  for (let i = 0; i < ls.length; i++) {
    const b = /^[ \t]*#\+begin_(\w+)/i.exec(ls[i]), nm = b?.[1].toLowerCase() ?? "";
    if (b && !open.has(nm)) {
      const end = new RegExp(`^[ \\t]*#\\+end_${b[1]}\\b`, "i");
      let j = i + 1;
      while (j < ls.length && !end.test(ls[j])) j++;
      if (j < ls.length) { i = j; continue; }
      open.add(nm); // no end after i means none after any later line either
    }
    yield i;
  }
}

/** The note's `#+PROPERTY: header-args …` lines by language ("" for all languages): a plain line replaces the earlier
 *  ones for its key, org's appending `header-args+` / `header-args:LANG+` adds to them (later keys win, `:var`s join). */
export function fileArgs(text: string): Record<string, Record<string, string>> {
  const raw = new Map<string, string>(), ls = text.split("\n");
  for (const i of bare(ls)) {
    const m = /^[ \t]*#\+property:[ \t]+header-args(?::([^\s+]+))?(\+)?(?!\S)(.*)/i.exec(ls[i]);
    if (!m) continue;
    const k = (m[1] ?? "").toLowerCase();
    raw.set(k, m[2] && raw.has(k) ? raw.get(k) + " " + m[3] : m[3]);
  }
  return Object.fromEntries([...raw].map(([k, v]) => [k, headerArgs(v)]));
}

/** A heading: its line's offset, level, the index of its parent in the same list (-1: none) and its drawer's
 *  `:header-args:` / `:header-args:LANG:` by language ("" for all). */
type Head = { from: number; level: number; up: number; args: Record<string, Record<string, string>> };
const HEAD = /^(\*+)(?:\s|$)/;

/** Every heading in TEXT in order (not those inside blocks), with the header args of its `:PROPERTIES:` drawer, which
 *  comes right under the heading or after its `SCHEDULED:` / `DEADLINE:` / `CLOSED:` line and needs its `:END:` before
 *  the next heading. */
export function headingArgs(text: string): Head[] {
  const ls = lines(text), ts = ls.map((l) => l.text), out: Head[] = [];
  for (const i of bare(ts)) {
    const level = HEAD.exec(ts[i])?.[1].length;
    if (!level) continue;
    let up = out.length - 1;
    while (up >= 0 && out[up].level >= level) up = out[up].up;
    const args: Record<string, Record<string, string>> = {}, raw = new Map<string, string>();
    let j = i + 1 + +/^\s*(SCHEDULED|DEADLINE|CLOSED):/.test(ts[i + 1] ?? "");
    if (/^\s*:PROPERTIES:\s*$/i.test(ts[j] ?? ""))
      for (j++; j < ts.length && !/^\s*:END:\s*$/i.test(ts[j]) && !HEAD.test(ts[j]); j++) {
        const m = /^\s*:header-args(?::([^\s:+]+))?:(?!\S)(.*)/i.exec(ts[j]);
        if (m) raw.set((m[1] ?? "").toLowerCase(), m[2]);
      }
    if (/^\s*:END:\s*$/i.test(ts[j] ?? "")) for (const [k, v] of raw) args[k] = headerArgs(v);
    out.push({ from: ls[i].from, level, up, args });
  }
  return out;
}

/** What `blockArgs` reads besides the block's own lines: `fileArgs` and `headingArgs`, built once per note. */
export type NoteArgs = { file: Record<string, Record<string, string>>; heads: Head[] };
export const noteArgs = (text: string): NoteArgs => ({ file: fileArgs(text), heads: headingArgs(text) });

/** SRC's header arguments as org merges them, lowest precedence first: the note's `#+PROPERTY: header-args`, then
 *  `header-args:LANG`, then the `:header-args:` and `:header-args:LANG:` properties of the headings it is under
 *  (outermost first), then the `#+HEADER:` lines right above the block (further up = lower), then the `#+begin_src`
 *  line; `:var`s add up. NOTE: `noteArgs(text)`, passed in when reading many blocks. */
export function blockArgs(text: string, src: Src, note = noteArgs(text)): Record<string, string> {
  const hs: string[] = [], lang = src.lang.toLowerCase(), { file, heads } = note;
  for (let e = src.inline ? 0 : src.from - 1; e > 0; ) { // E: the "\n" ending the line above; the same walk as nameAbove
    const st = text.lastIndexOf("\n", e - 1) + 1, l = text.slice(st, e);
    if (!AFFIL.test(l)) break;
    const m = /^\s*#\+header:(.*)/i.exec(l);
    if (m) hs.unshift(m[1]);
    e = st - 1;
  }
  let lo = 0, hi = heads.length; // the last heading before SRC (binary search), then its parents
  while (lo < hi) { const mid = (lo + hi) >> 1; if (heads[mid].from < src.from) lo = mid + 1; else hi = mid; }
  const sub: Record<string, string>[] = [];
  for (let h = lo - 1; h >= 0; h = heads[h].up) sub.unshift(heads[h].args[""] ?? {}, heads[h].args[lang] ?? {});
  return [file[""] ?? {}, file[lang] ?? {}, ...sub, ...hs.map(headerArgs), src.inline ? {} : headerArgs(text.slice(src.from).split("\n", 1)[0])].reduce(mergeArgs);
}

/** What `:eval` in ARGS (see `blockArgs`) allows when running: `no` (also `never`) never runs, `query` always asks,
 *  anything else runs (the `-export` values only matter when exporting, which runs nothing). */
export function evalMode(args: Record<string, string>): "yes" | "no" | "query" {
  const v = (args.eval ?? "").trim().toLowerCase();
  return v === "no" || v === "never" ? "no" : v === "query" ? "query" : "yes";
}

/** SRC's `:var` pairs (from all the places `blockArgs` reads). */
const blockVars = (text: string, src: Src, note = noteArgs(text)) => parseVars(blockArgs(text, src, note).var ?? "");

/** The `:noweb` values that expand references when running and when tangling; any other value is org's `no`. */
const NOWEB = { run: ["yes", "no-export", "strip-export", "eval"], tangle: ["yes", "tangle", "no-export", "strip-export"] };

/** SRC's code with org's noweb references expanded for a run or tangling (MODE), when its `:noweb` asks for that:
 *  each `<<name>>` (a plain name, so `cat <<EOF` stays) becomes the code of the block under `#+NAME: name`, expanded
 *  the same way by its own `:noweb`, with the text before `<<` repeated on each of its lines. An unknown name or a
 *  cycle (STACK: the names being expanded) is an error. `<<name()>>` (results) is not supported. */
export function expandNoweb(text: string, src: Src, mode: "run" | "tangle", note = noteArgs(text), stack: string[] = [], idx?: Map<string, Src>): { code: string } | { error: string } {
  if (!NOWEB[mode].includes(blockArgs(text, src, note).noweb ?? "no")) return { code: src.code };
  const me = nameAbove(text, src.from), st = me ? [...stack, me] : stack, nothing = mode === "run" ? "nothing ran" : "nothing was tangled";
  let error = "";
  const code = src.code.split("\n").map((l) => { let last = 0, pre = ""; return l.replace(/(?<!<)<<([^\s<>()"'$`]+)>>/g, (ref, name: string, off: number) => {
    if (error) return ref;
    if (st.includes(name)) return (error = `<<${name}>> is a cycle (${[...st, name].join(" → ")}); ${nothing}.`), ref;
    const n = (idx ??= srcIndex(text)).get(name);
    if (!n) return (error = `<<${name}>>: no code block named “${name}” in this note; ${nothing}.`), ref;
    const e = expandNoweb(text, n, mode, note, st, idx);
    if ("error" in e) return (error = e.error), ref;
    // The repeat prefix is the text before the ref as it reads in the output: earlier refs on the line count as their last line.
    const lines = dedent(e.code.replace(/\n+$/, "").split("\n")), pf = pre + l.slice(last, off);
    last = off + ref.length, pre = pf + lines[lines.length - 1];
    return lines.join("\n" + pf);
  }); }).join("\n");
  return error ? { error } : { code };
}

/** The status line after a `:results silent` / `none` run (MODE), or "" for none to say: a failed run (EXIT: null =
 *  stopped) still warns, silent shows the first output line. */
export function resultsStatus(mode: "silent" | "none", exit: number | null, output: string): string {
  if (exit !== 0) return `⚠ The block ${exit == null ? "was stopped" : `exited with ${exit}`}.`;
  const first = mode === "silent" ? output.split("\n").find((l) => l.trim()) : "";
  return mode === "none" ? "" : first ? `Ran the block: ${first}` : "Ran the block.";
}

/** A resolved `:var`: name, value and what it was: a `"quoted"` string, a number or a named result (`ref`). */
export type Var = [string, string, "str" | "num" | "ref", string?];

/** A number `varsFor` writes bare (no leading zeros: `007` stays text, and is no python literal). */
const NUM = /^-?(0|[1-9]\d*)(\.\d+)?$/;

/** A table result V as `:colnames` / `:rownames` / `:hlines` (ARGS) hand it to a block, as org does: by default (no
 *  `:colnames`, or `nil`) a rule under the first row marks a header, which is split off, `yes` always splits off row 1,
 *  `no` keeps it; `:rownames yes` drops the first column; `|-` rules go unless `:hlines yes`. Returns the table text
 *  and the stripped header row (as text) for the caller to put back on output; non-tables come back as they are. */
export function tableInput(v: string, args: Record<string, string>): { text: string; header?: string } {
  const ls = v.split("\n").map((l) => l.trim());
  if (!ls.length || !ls.every((l) => l.startsWith("|"))) return { text: v };
  const cn = args.colnames ?? "nil", hdr = cn === "yes" || (cn !== "no" && ls[1]?.startsWith("|-")), head = hdr ? ls[0] : undefined;
  let rest = hdr ? ls.slice(ls[1]?.startsWith("|-") ? 2 : 1) : ls;
  if (args.hlines !== "yes") rest = rest.filter((l) => !l.startsWith("|-"));
  const drop = (l: string) => (l.startsWith("|-") ? l : "|" + l.replace(/^\|/, "").split("|").slice(1).join("|"));
  if (args.rownames === "yes") rest = rest.map(drop);
  return { text: rest.join("\n"), header: head && (args.rownames === "yes" ? drop(head) : head) };
}

/** A result that is one `[[file:P]]` link (`:results file`), as the path a `:var` gets: P without `::search`, joined to
 *  DIR (the note's folder) when relative; absolute and `~` paths as written. Null for any other result. */
function fileLink(result: string, dir: string): string | null {
  const p = /^\[\[file:([^\]]*)\]\]$/.exec(result.trim())?.[1]?.replace(/::.*$/, "");
  return p == null ? null : !dir || /^([\\/~]|[A-Za-z]:[\\/])/.test(p) ? p : dir.replace(/[\\/]$/, "") + "/" + p;
}

/** Values for `:var` PAIRS: `"quoted"` and numbers as written, any other value names a block's results (or a named
 *  result; a lone file link is its path, see `fileLink`). A named block without results yet comes back as `need` (run
 *  it first; for a chain, the deepest one); STACK holds the names being resolved, so a reference back to one is a cycle. */
export function resolveVars(text: string, pairs: [string, string][], stack: string[] = [], note = noteArgs(text), args: Record<string, string> = {}, dir = ""): { vars: Var[] } | { need: Job } | { error: string } {
  const vars: Var[] = [];
  for (const [k, v] of pairs) {
    if (!/^[A-Za-z_]\w*$/.test(k)) return { error: `:var ${k}: not a shell variable name.` };
    const q = /^"([^"]*)"$/.exec(v)?.[1];
    if (q != null) { vars.push([k, q, "str"]); continue; }
    if (/^-?\d+(\.\d+)?$/.test(v)) { vars.push([k, v, NUM.test(v) ? "num" : "str"]); continue; }
    if (stack.includes(v)) return { error: `:var ${k}=${v} is a cycle (${[...stack, v].join(" → ")}); nothing ran.` };
    const n = named(text, v);
    if (!n) return { error: `:var ${k}=${v}: no #+NAME: ${v} in this note; nothing ran.` };
    const fl = n.result != null ? fileLink(n.result, dir) : null;
    if (fl != null) { vars.push([k, fl, "str"]); continue; }
    if (n.result != null) { const t = tableInput(n.result, args); vars.push(t.header == null ? [k, t.text, "ref"] : [k, t.text, "ref", t.header]); continue; }
    const ba = blockArgs(text, n.src!, note), d = resolveVars(text, blockVars(text, n.src!, note), [...stack, v], note, ba, dir), c = expandNoweb(text, n.src!, "run", note);
    if ("error" in c) return c;
    if (!("vars" in d)) return d;
    const si = stdinOf(text, ba, [...stack, v], note, dir);
    return "need" in si || "error" in si ? si : { need: { src: n.src!, code: c.code, vars: d.vars, at: n.src!, name: v, header: headerOf(d.vars), ...si } };
  }
  return { vars };
}

/** `:stdin NAME` in ARGS: NAME's results, resolved as a `:var` is (so a block without results comes first as `need`),
 *  as the block's input. A table goes whole (`:colnames` / `:rownames` still apply) as tab-separated rows, rules
 *  dropped, as ob-shell feeds it; the text ends in a newline, so `wc -l` counts every line. `{}` without `:stdin`. */
function stdinOf(text: string, args: Record<string, string>, stack: string[], note: NoteArgs, dir: string): { stdin?: string } | { need: Job } | { error: string } {
  const v = args.stdin?.trim();
  if (!v) return {};
  const r = resolveVars(text, [["stdin", v]], stack, note, { colnames: "no", ...args, hlines: "no" }, dir);
  if ("error" in r) return { error: r.error.replace(/^:var stdin=/, ":stdin ") };
  if ("need" in r) return r;
  const [, t, kind] = r.vars[0], rows = kind === "ref" ? tableRows(t) : null;
  const s = rows ? rows.filter((x) => x).map((x) => x!.join("\t")).join("\n") : t;
  return { stdin: s && !s.endsWith("\n") ? s + "\n" : s };
}

/** JOB's header args: its block's (`blockArgs`), an inline form's own over them. */
export const jobArgs = (text: string, job: Pick<Job, "src" | "inline">, note = noteArgs(text)): Record<string, string> =>
  job.inline ? mergeArgs(blockArgs(text, job.src, note), headerArgs(job.inline.head)) : blockArgs(text, job.src, note);

/** What Ctrl+Enter at POS runs: the src block there, the block a `#+CALL:` line or an inline `call_name()` names (its
 *  arguments override the block's `:var`s), or an inline `src_lang{}`; a dependency without results comes first
 *  (`need`). Null when POS is in none of them. */
export function babelJob(text: string, pos: number, dir = "", note = noteArgs(text)): Job | { need: Job } | { error: string } | null {
  const here = srcAt(text, pos), call = here ? null : callAt(text, pos), il = here || call ? null : inlineAt(text, pos);
  if (!here && !call && !il) return null;
  const ic = il && "name" in il ? il : null, name = here ? nameAbove(text, here.from) : call?.name ?? ic?.name ?? "";
  const src = here ?? (il && "lang" in il ? { lang: il.lang, code: il.code, indent: "", from: il.from, end: il.to, inline: true } : named(text, name)?.src);
  if (!src) return { error: `No code block named “${name}” in this note.` };
  const inline = il ? { from: il.from, to: il.to, head: il.head } : undefined, j = jobOf(text, src, name, call?.args ?? ic?.args ?? [], [], dir, inline, undefined, note);
  return "src" in j ? { ...j, at: inline ? { indent: "", end: inline.to } : call ?? src, name: here ? name : "", ...(inline && { inline }) } : j;
}

/** The run of block SRC (NAME: its name or "") with CALL arguments over its `:var`s (STACK: names being resolved,
 *  see `resolveVars`), its results under SRC. SELF: a `:post` result, the value of each argument written `*this*`. */
function jobOf(text: string, src: Src, name: string, call: [string, string][], stack: string[], dir: string, inline?: Job["inline"], self?: string, note = noteArgs(text)): Job | { need: Job } | { error: string } {
  const args = jobArgs(text, { src, inline }, note), st = name ? [...stack, name] : stack;
  const pairs = new Map(parseVars(args.var ?? ""));
  for (const [k, v] of call) pairs.set(k, v);
  const mine = self == null ? [] : [...pairs].flatMap(([k, v]) => (v === "*this*" ? [k] : []));
  for (const k of mine) pairs.delete(k);
  const r = resolveVars(text, [...pairs], st, note, args, dir), c = src.inline ? { code: src.code } : expandNoweb(text, src, "run", note);
  if ("error" in c) return c;
  if (!("vars" in r)) return r;
  const t = self == null ? null : tableRows(self) ? tableInput(self, args) : null;
  const vars = [...r.vars, ...mine.map((k): Var => (!t ? [k, self!, NUM.test(self!) ? "num" : "str"] : t.header == null ? [k, t.text, "ref"] : [k, t.text, "ref", t.header]))];
  const si = stdinOf(text, args, st, note, dir);
  if ("need" in si || "error" in si) return si;
  return { src, code: c.code, vars, at: src, name, header: headerOf(vars), ...si };
}

/** The run `:post SPEC` (`name(x=*this*, y=1)`) does on a block's result OUTPUT: the block under `#+NAME: name` with
 *  the arguments over its `:var`s, an argument `*this*` being the result (a bare `*this*` binds `this`); a table result
 *  is a table `:var`, a number a number, as org-babel passes `*this*`. CHAIN: the blocks already in this run (the
 *  first, then earlier `:post`s), so naming one again is a cycle. A `:var` of it without results stops it too. */
export function postJob(text: string, spec: string, output: string, chain: string[], dir = "", note = noteArgs(text)): Job | { error: string } {
  const m = /^\s*([^\s(]+)\s*(?:\((.*)\))?\s*$/.exec(spec), name = m?.[1] ?? "";
  if (!m) return { error: `:post ${spec.trim()}: not a block call; the result is the block's own.` };
  if (chain.includes(name)) return { error: `:post ${name} is a cycle (${[...chain, name].join(" → ")}); the result is the block's own.` };
  const src = named(text, name)?.src;
  if (!src) return { error: `:post ${name}: no code block named “${name}” in this note; the result is the block's own.` };
  const args = parseVars(m[2] ?? "");
  if (/(^|,)\s*\*this\*\s*(,|$)/.test(m[2] ?? "")) args.push(["this", "*this*"]);
  const j = jobOf(text, src, name, args, chain, dir, undefined, output.replace(/\n+$/, ""), note);
  if ("need" in j) return { error: `:post ${name}: “${j.need.name}” has no results yet; run it first. The result is the block's own.` };
  return "error" in j ? { error: j.error.replace(/nothing ran\.$/, "the result is the block's own.") } : j;
}

/** VARS as `sh` assignments to put before a block's code, each value single-quoted (`'` as `'\''`), so `$()`,
 *  backquotes and quotes in a value stay text. */
export const shellVars = (vars: [string, string, string?, string?][]) => vars.map(([k, v]) => `${k}='${v.replace(/'/g, "'\\''")}'\n`).join("");

/** The rows of an org table (every line starts with `|`; cells trimmed, a `|-` rule is `null`: `tableInput` keeps it for `:hlines yes`), else null. */
function tableRows(v: string): (string[] | null)[] | null {
  const ls = v.split("\n").map((l) => l.trim());
  if (!ls.every((l) => l.startsWith("|"))) return null;
  return ls.map((l) => l.startsWith("|-") ? null : l.replace(/^\||\|$/g, "").split("|").map((c) => c.trim()));
}

/** `shellVars` for LANG: assignments in that language. Python and node take a JSON literal, ruby and perl a
 *  single-quoted one (`#{}` / `$x` stay text). As in org, a number (written, or a result like `: 42`) is a number and
 *  a table result a list of rows (perl: an array ref), numeric cells as numbers; the rest are strings, and sh keeps
 *  strings only. Perl's `$k` clashes with `use strict` and node's with a `const k` of the block's own. */
export function varsFor(lang: string, vars: [string, string, string?, string?][]): string {
  const l = lang.toLowerCase(), sq = (v: string) => `'${v.replace(/[\\']/g, "\\$&")}'`;
  const str = /^(python3?|js|javascript|node)$/.test(l) ? (v: string) => JSON.stringify(v) : l === "ruby" || l === "perl" ? sq : null;
  if (!str) return shellVars(vars);
  const cell = (c: string) => (NUM.test(c) ? c : str(c));
  const lit = ([, v, kind]: [string, string, string?, string?]) => {
    const rows = kind === "ref" ? tableRows(v) : null;
    if (rows) return `[${rows.map((r) => r ? `[${r.map(cell).join(", ")}]` : str("hline")).join(", ")}]`;
    return kind === "num" || kind === "ref" ? cell(v) : str(v);
  };
  return vars.map((x) => (l === "perl" ? `$${x[0]} = ${lit(x)};\n` : `${x[0]} = ${lit(x)}\n`)).join("");
}

/** CODE with `:prologue` before and `:epilogue` after it (empty ones skipped), as org-babel runs it; tangling leaves them out. */
export function wrapCode(code: string, args: Record<string, string>): string {
  return [args.prologue, code, args.epilogue].filter((s, i) => i === 1 || s?.trim()).join("\n");
}

/** CODE as org's `:results value` (the default) runs it for python and node: inside a function whose return value is
 *  printed (nothing for `None` / `undefined`), so `return 6*7` gives 42. `:results output` (RESULTS: the `:results`
 *  words), other languages and python with `from x import *` (not allowed in a function) run CODE as it is. Python
 *  lines are indented 4 spaces, those inside triple-quoted strings too (as in ob-python). VARS (`varsFor`) go before the
 *  code, inside the python function so a `:var` can be reassigned. TABLE (table mode): a list / array value is printed
 *  as JSON (python's `json.dumps`, node's `JSON.stringify`) for `tableOutput`. */
export function valueCode(lang: string, code: string, results = "", vars = "", table = false): string {
  const l = lang.toLowerCase(), py = /^python3?$/.test(l);
  // `from __future__` lines must come first in the file, ahead of the vars and any wrapper
  const fut: string[] = [], rest = py ? (vars + code).split("\n").filter((s) => !/^from\s+__future__\s+import\b/.test(s) || !fut.push(s)).join("\n") : "";
  const head = fut.length ? fut.join("\n") + "\n" : "";
  if (results.toLowerCase().split(/\s+/).includes("output")) return py ? head + rest : vars + code;
  // vars go inside the function, so reassigning one doesn't make it a local read before assignment
  if (py && !/^\s*from\s+\S+\s+import\s+\*/m.test(code))
    return `${head}def __margin_main():\n${rest.split("\n").map((s) => "    " + s).join("\n")}\n    pass\n__r = __margin_main()\nif __r is not None: print(${table ? "__import__('json').dumps(__r, default=str) if isinstance(__r, (list, tuple)) else __r" : "__r"})\n`;
  if (/^(js|javascript|node)$/.test(l)) return `${vars}const __r = (function () {\n${code}\n})();\nif (__r !== undefined) console.log(${table ? "Array.isArray(__r) ? JSON.stringify(__r) : __r" : "__r"});\n`;
  return py ? head + rest : vars + code;
}
