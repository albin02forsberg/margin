/** Org link targets: split `file:path::search` and resolve the search part to a line. */
import { relativeTo } from "./paths.ts";

/** `file:a.org::*Head` -> {file: "a.org", search: "*Head"}; `*Head` / `#id` alone -> {file: "", search} (current note). */
export function splitTarget(t: string): { file: string; search: string } {
  if (!t.startsWith("file:") && /^[*#]/.test(t)) return { file: "", search: t };
  const s = t.replace(/^file:/, "");
  const i = s.indexOf("::");
  return i < 0 ? { file: s, search: "" } : { file: s.slice(0, i), search: s.slice(i + 2) };
}

const RESERVED = new Set(["file", "id", "http", "https", "mailto"]);
/** `#+LINK: name template` abbreviations of TEXT (first definition wins; built-in prefixes can't be redefined; src/example blocks are code, an unterminated one runs to the end). Mirrored by `export::expand_links`. */
export function linkAbbrevs(text: string): Map<string, string> {
  const m = new Map<string, string>();
  let code = false;
  for (const l of text.split("\n")) {
    const s = l.trimStart(), t = s.toLowerCase();
    if (code || t.startsWith("#+begin_src") || t.startsWith("#+begin_example")) {
      code = !(code && (t.startsWith("#+end_src") || t.startsWith("#+end_example")));
      continue;
    }
    const d = /^#\+link:[ \t]+([^\s:[\]]+)[ \t]+(\S.*?)\s*$/i.exec(s);
    if (d && !RESERVED.has(d[1]) && !m.has(d[1])) m.set(d[1], d[2]);
  }
  return m;
}

/** The `#+KEY: value` lines of TEXT as [lowercase key, value], src/example blocks skipped (an unclosed one runs to the end). Mirrors `macros::keywords`. */
function keywords(text: string): [string, string][] {
  const out: [string, string][] = [];
  let code = false;
  for (const l of text.split("\n")) {
    const u = l.trimStart();
    if (u.charCodeAt(0) !== 35) continue; // only `#` lines open, close or are keywords
    const t = u.toLowerCase();
    if (code || t.startsWith("#+begin_src") || t.startsWith("#+begin_example")) {
      code = !(code && (t.startsWith("#+end_src") || t.startsWith("#+end_example")));
      continue;
    }
    const k = /^\s*#\+([\w-]+):(?:[ \t]+(.*?))?\s*$/.exec(l);
    if (k) out.push([k[1].toLowerCase(), k[2] ?? ""]);
  }
  return out;
}

/** `#+MACRO: name template` definitions of TEXT by lowercase name (#1617): first wins, src/example blocks are code, `(eval …)` and `results` ignored. Mirrors `macros::parse_macros`. */
export function macroDefs(text: string, kws = keywords(text)): Map<string, string> {
  const m = new Map<string, string>();
  for (const [k, v] of kws) {
    const d = k === "macro" ? /^([\w-]+)(?:[ \t]+(.*?))?$/.exec(v) : null;
    const name = d?.[1].toLowerCase(), tpl = d?.[2] ?? "";
    if (name && name !== "results" && !tpl.startsWith("(eval") && !m.has(name)) m.set(name, tpl);
  }
  return m;
}

const CALL = /\{\{\{([A-Za-z][\w-]*)(?:\((.*?)\))?\}\}\}/g;
const SPAN = /(?:^|[\s({'"])(=[^\s=~](?:.*?\S)?=|~[^\s=~](?:.*?\S)?~)/g;
type Hit = { from: number; to: number; text: string };
type Ctx = { defs: Map<string, string>; kw: Map<string, string> };
/** Built-in NAME(ARGS) the editor can show: `title`, `author`, `email`, `keyword(NAME)` and `date` from set keywords;
 *  the path, time and property ones are resolved at export only (`macros::builtin`). */
function builtin(name: string, args: string[], kw: Map<string, string>): string | undefined {
  if (name === "keyword") return kw.get((args[0] ?? "").trim().toLowerCase());
  if (["title", "author", "email"].includes(name) || (name === "date" && !(args[0] ?? "").trim())) return kw.get(name);
}
/** Line L with its calls expanded: definitions (results again up to depth 3), else built-ins; calls in `=…=` / `~…~`
 *  spans and unknown names stay. HITS gets each expanded call's range in L and its expansion. */
function macroLine(l: string, c: Ctx, depth: number, hits?: Hit[]): string {
  const spans = [...l.matchAll(SPAN)].map((m) => { const a = m.index! + m[0].length - m[1].length; return [a, a + m[1].length]; });
  return l.replace(CALL, (all, n: string, a: string | undefined, at: number) => {
    const name = n.toLowerCase(), tpl = c.defs.get(name), end = at + all.length;
    if (spans.some(([x, y]) => x < end && y > at && (x < at || y > end))) return all;
    const args = a == null ? [] : a.split(/(?<!\\),/).map((s) => s.replace(/\\,/g, ",").trimStart());
    const r = tpl?.replace(/\$([1-9])/g, (_, d) => args[+d - 1] ?? "");
    const x = r == null ? builtin(name, args, c.kw) : depth < 3 ? macroLine(r, c, depth + 1) : r;
    if (x == null) return all;
    hits?.push({ from: at, to: end, text: x });
    return x;
  });
}

/** The `{{{name(args)}}}` calls of TEXT with their expansion (#1617), skipping blocks other than quote (an unclosed one
 *  runs to the end) and `#`, `#+…`, `:` lines. Mirrors `macros::expand`. */
export function macroSpans(text: string): Hit[] {
  const out: Hit[] = [];
  if (!text.includes("{{{")) return out;
  const kw = new Map<string, string>(), kws = keywords(text);
  for (const [k, v] of kws) kw.set(k, kw.has(k) ? `${kw.get(k)} ${v}` : v);
  const c: Ctx = { defs: macroDefs(text, kws), kw };
  if (!c.defs.size && !kw.size) return out; // nothing can expand
  const ls = text.split("\n"), low = (k: number) => { const s = ls[k].trim(); return s.charCodeAt(0) === 35 ? s.toLowerCase() : s; };
  for (let i = 0, at = 0; i < ls.length; at += ls[i].length + 1, i++) {
    const t = low(i), kind = /^#\+begin_(\w*)/.exec(t)?.[1];
    if (kind != null && kind !== "quote") {
      let j = i; // the end line, else the last one
      while (j < ls.length - 1 && low(++j) !== `#+end_${kind}`);
      for (; i < j; i++) at += ls[i].length + 1; // the loop step passes line J
      continue;
    }
    if (t === "#" || t.startsWith("#+") || t.startsWith("# ") || t === ":" || t.startsWith(": ") || !ls[i].includes("{{{")) continue;
    const hits: Hit[] = [];
    macroLine(ls[i], c, 1, hits);
    for (const h of hits) out.push({ from: at + h.from, to: at + h.to, text: h.text });
  }
  return out;
}

/** TARGET `name:tag` with an abbreviation: `%s` in the template becomes the tag, `%h` its URL-encoding, none: the tag is appended. Expanded once. */
export function expandLink(target: string, abbrevs: Map<string, string>): string {
  const i = target.indexOf(":"), tpl = i > 0 ? abbrevs.get(target.slice(0, i)) : undefined;
  if (tpl == null) return target;
  const tag = target.slice(i + 1);
  return /%[sh]/.test(tpl) ? tpl.replace(/%([sh])/g, (_, c) => (c === "s" ? tag : encodeURIComponent(tag))) : tpl + tag;
}

/** Link T as `transclude_text` takes it, for the peek panel (#849): bare paths get `file:`; null for URLs and other schemes. */
export function peekTarget(t: string): string | null {
  if (/^(id|file):|^[*#]/.test(t)) return t;
  return /^[a-z][\w+.-]+:/i.test(t) ? null : `file:${t}`;
}

/** The peek of SEARCH (`*Heading`, `#id`, line; empty: whole note) in the unsaved buffer TEXT: the 0-based line to open and the
 *  text shown (a heading's subtree without its headline, else the lines from there), or null when nothing matches (#871). */
export function peekBuffer(text: string, search: string, keywords?: string[]): { line: number; text: string } | null {
  const lines = text.split(/\r?\n/);
  if (!search) return { line: 0, text };
  const line = findTarget(text, search, keywords);
  if (line == null) return null;
  const level = /^(\*+)\s/.exec(lines[line])?.[1].length;
  if (!level) return { line, text: lines.slice(line).join("\n") };
  let end = line + 1;
  while (end < lines.length && !((/^(\*+)\s/.exec(lines[end])?.[1].length ?? 99) <= level)) end++;
  return { line, text: lines.slice(line + 1, end).join("\n").trimEnd() };
}

const KW ="TODO|DONE|NEXT|WAIT\\w*|CANCEL\\w*";
const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Heading regex capturing the title after an optional keyword (from KEYWORDS, else the defaults), priority and tags. */
const head = (keywords?: string[]) => new RegExp(`^\\*+\\s+(?:(?:${keywords?.length ? keywords.map(esc).join("|") : KW})\\s+)?(?:\\[#[A-Z0-9]+\\]\\s+)?(.*?)(?:\\s+:[\\w@#%:]+:)?\\s*$`);
/** Title of heading LINE (keyword, priority and tags stripped), or null when LINE isn't a heading. */
export const headTitle = (line: string, keywords?: string[]) => head(keywords).exec(line)?.[1] ?? null;
/** A heading title without statistics cookies (`[2/5]`, `[40%]`) and with collapsed whitespace. */
export const bareTitle = (s: string) => s.replace(/\[\d*(?:\/\d*|%)\]/g, " ").replace(/\s+/g, " ").trim();
/** Title for comparison, as org does: bare and lowercase. Mirrored by `notes::heading_norm` in Rust. */
export const norm = (s: string) => bareTitle(s).toLowerCase();

/** Headings of TARGETS a `::*Title` link can reach, with their bare title: not those whose `path:line` is in WITH_ID
 *  (they get `[[id:]]` links), nor empty titles, titles with brackets (they would break `[[…][…]]`), or a title
 *  repeated earlier in its file (org follows the first match). */
export function linkHeadings<T extends { path: string; line: number | null; title: string }>(targets: T[], withId: Set<string>) {
  const seen = new Set<string>(), out: (T & { bare: string })[] = [];
  for (const t of targets) {
    const bare = bareTitle(t.title), key = `${t.path}\0${bare.toLowerCase()}`;
    if (t.line == null || !bare) continue;
    if (seen.has(key)) continue;
    seen.add(key);
    if (!/[[\]]/.test(bare) && !withId.has(`${t.path}:${t.line}`)) out.push({ ...t, bare });
  }
  return out;
}

/** 0-based line a search string points at (`*Heading`, `#custom-id`, line number, or plain text), or null.
 *  KEYWORDS are the todo/done keywords a `*Heading` may carry (defaults to TODO, DONE, NEXT, WAIT*, CANCEL*). */
export function findTarget(text: string, search: string, keywords?: string[]): number | null {
  const lines = text.split(/\r?\n/);
  if (!search) return null;
  if (/^\d+$/.test(search)) return Math.min(Math.max(+search, 1), lines.length) - 1;
  if (search[0] === "*") {
    const want = norm(search.slice(1)), re = head(keywords);
    const i = lines.findIndex((l) => { const m = re.exec(l); return !!m && norm(m[1]) === want; });
    return i < 0 ? null : i;
  }
  if (search[0] === "#") {
    const id = search.slice(1).trim();
    const re = /^\s*:CUSTOM_ID:\s*(\S+)\s*$/i;
    for (let i = 0; i < lines.length; i++) {
      if (re.exec(lines[i])?.[1] !== id) continue;
      for (let j = i - 1; j >= 0; j--) if (/^\*+\s/.test(lines[j])) return j;
      return i;
    }
    return null;
  }
  const i = lines.findIndex((l) => l.includes(search));
  return i < 0 ? null : i;
}

/** 0-based line a bare TARGET (`[[Goals]]`: no scheme, path separator or file extension) points at in the current note, as org's
 *  fuzzy links do: a `<<target>>` anchor, else `#+NAME: target`, else a heading titled target; null otherwise (then it's a file).
 *  Case-insensitive, whitespace-normalised; `<<<radio>>>` targets and src/example blocks are skipped. */
export function fuzzyTarget(text: string, target: string, keywords?: string[]): number | null {
  if (/^[a-z][\w+.-]*:|[/\\]|\.\w+$|^[*#]/i.test(target)) return null;
  const want = norm(target);
  if (!want) return null;
  const lines = text.split(/\r?\n/), blocks: number[] = [], clean = (l: string) => l.replace(/\s+/g, " ").toLowerCase();
  let inBlock = false;
  lines.forEach((l, i) => {
    if (/^\s*#\+begin_(src|example)\b/i.test(l)) inBlock = true;
    else if (/^\s*#\+end_(src|example)\b/i.test(l)) inBlock = false;
    else if (!inBlock) blocks.push(i);
  });
  const find = (f: (l: string) => boolean) => blocks.find((i) => f(lines[i])) ?? null;
  const anchor = find((l) => [...l.matchAll(/(?<!<)<<([^<>\n]+)>>(?!>)/g)].some((m) => clean(m[1]).trim() === want));
  if (anchor != null) return anchor;
  const name = find((l) => { const m = /^\s*#\+name:\s*(.*?)\s*$/i.exec(l); return !!m && clean(m[1]) === want; });
  if (name != null) return name;
  const re = head(keywords);
  return find((l) => { const m = re.exec(l); return !!m && norm(m[1]) === want; });
}

/** Link titles for renaming heading LINE (0-based) of BEFORE to its title in AFTER: {old: normalised old title,
 *  new: bare new title} to rewrite `::*Old` links with, a reason to leave them alone, or null when there is nothing
 *  to do (not a heading, or only case/cookies changed). Links are left alone when the old title isn't unique in
 *  the note (they were ambiguous already), or the new one is empty, has brackets or is another heading's title. */
export const NOT_A_LINK = "the new title can't be a link";
/** The title change of the heading at LINE when the new title has brackets (so links are left alone) but is otherwise a safe rename: for re-anchoring bookmarks. */
export function bracketRetitle(before: string, after: string, line: number, keywords?: string[]): { old: string; new: string } | null {
  if (retitlePlan(before, after, line, keywords) !== NOT_A_LINK) return null;
  const re = head(keywords), t = after.split(/\r?\n/)[line], m = re.exec(t);
  const o = re.exec(before.split(/\r?\n/)[line]);
  return m && o ? { old: norm(o[1]), new: bareTitle(m[1]) } : null;
}
export function retitlePlan(before: string, after: string, line: number, keywords?: string[]): { old: string; new: string } | string | null {
  const re = head(keywords), titles = (s: string) => s.split(/\r?\n/).map((l) => re.exec(l)?.[1] ?? null);
  const b = titles(before), a = titles(after), o = b[line], t = a[line];
  if (o == null || t == null) return null;
  const old = norm(o), bare = bareTitle(t);
  if (!old || norm(bare) === old) return null;
  if (b.filter((x) => x != null && norm(x) === old).length > 1) return "the old title isn't unique in the note";
  if (!bare || /[[\]]/.test(bare)) return NOT_A_LINK;
  if (a.some((x, i) => i !== line && x != null && norm(x) === norm(bare))) return "another heading has that title";
  return { old, new: bare };
}

/** Link target from note FROM to an `id:` node, a note PATH, or heading HEAD (bare title) of PATH, `*Head` alone in FROM
 *  itself: what `insertLink` and the `[[` completion (#899) link to. Org resolves `file:` from the note's folder. */
export function linkTarget(from: string, to: { id: string } | { path: string; head?: string }) {
  if ("id" in to) return `id:${to.id}`;
  if (to.head == null) return `file:${relativeTo(from, to.path)}`;
  return `${to.path === from ? "" : `file:${relativeTo(from, to.path)}::`}*${to.head}`;
}

/** `:ID:` in the property drawer starting at LINES[I] (past a planning line when PLANNING), or "". */
function drawerId(lines: string[], i: number, planning: boolean) {
  if (planning && /^\s*(SCHEDULED|DEADLINE|CLOSED):/.test(lines[i] ?? "")) i++;
  if (!/^\s*:PROPERTIES:\s*$/i.test(lines[i] ?? "")) return "";
  for (let j = i + 1; j < lines.length && !/^\s*:END:\s*$/i.test(lines[j]) && !/^\*+\s/.test(lines[j]); j++) {
    const m = /^\s*:ID:\s+(\S+)/i.exec(lines[j]);
    if (m) return m[1];
  }
  return "";
}

/** `%a` of a capture template filed into note FROM (#1274): an org link to the heading at or above LINE (0-based) of
 *  note PATH's buffer TEXT, by its `:ID:` when it has one, else by bare title; above the first heading (or for a title
 *  `::*` can't carry), the note itself by its file `:ID:` or path. Read-only: unlike copy-link it never adds an ID. */
export function hereLink(from: string, path: string, text: string, line: number, keywords?: string[]): string {
  const lines = text.split(/\r?\n/), name = path.split(/[\\/]/).pop()!;
  const desc = (s: string) => s.replace(/[[\]]/g, "");
  for (let h = Math.min(line, lines.length - 1); h >= 0; h--) {
    const t = headTitle(lines[h], keywords);
    if (t == null) continue;
    const bare = bareTitle(t), id = drawerId(lines, h + 1, true);
    if (id) return `[[id:${id}][${desc(bare) || name}]]`;
    if (bare && !/[[\]]/.test(bare)) return `[[${linkTarget(from, { path, head: bare })}][${bare}]]`;
    break;
  }
  const first = lines.findIndex((l) => l.trim() !== "");
  const id = first < 0 ? "" : drawerId(lines, first, false);
  const title = desc(lines.find((l) => /^#\+title:/i.test(l))?.replace(/^#\+title:/i, "").trim() ?? "") || name;
  return `[[${id ? `id:${id}` : linkTarget(from, { path })}][${title}]]`;
}

/** What to complete at the end of BEFORE, the line up to the cursor (#899): `[[` + text (a link), `@` + name after
 *  whitespace (a person), or `:tag` after the title when HEADING (a heading line). QUERY is the part typed so far. */
export function completionAt(before: string, heading: boolean): { kind: "link" | "person" | "tag"; query: string } | null {
  let m = /\[\[([^[\]]*)$/.exec(before);
  if (m) return { kind: "link", query: m[1] };
  if ((m = /(?:^|\s)@([\w.-]*)$/.exec(before))) return { kind: "person", query: m[1] };
  if (heading && (m = /\S\s+:(?:[\w@#%]+:)*([\w@#%]*)$/.exec(before))) return { kind: "tag", query: m[1] };
  return null;
}
