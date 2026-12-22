/** A `:drill:` heading from the backend's `drill_cards`; due/interval/ease are null on a new card. */
export type Card = { path: string; line: number; title: string; body: string; tags: string[]; due: string | null; interval: number | null; ease: number | null };
export type Grade = 1 | 2 | 3 | 4; // again, hard, good, easy

/** "YYYY-MM-DD" N days after DAY (calendar days, no time zone drift). */
export function addDays(day: string, n: number) {
  const [y, m, d] = day.split("-").map(Number);
  const t = new Date(Date.UTC(y, m - 1, d + n));
  return t.toISOString().slice(0, 10);
}

/** Cards due by TODAY (new cards included), most overdue first, new ones last. */
export function due(cards: Card[], today: string) {
  const k = (c: Card) => c.due ?? "~"; // "~" sorts after digits
  return cards.filter((c) => !c.due || c.due <= today).sort((a, b) => (k(a) < k(b) ? -1 : k(a) > k(b) ? 1 : 0));
}

/** Next schedule after grading (an SM-2 variant): again resets to 1 day, hard grows slowly,
 *  good multiplies by the ease, easy by 1.3 × ease; the ease (default 2.5) moves by -0.2/-0.15/0/+0.15, min 1.3. */
export function grade(card: Pick<Card, "interval" | "ease">, g: Grade, today: string) {
  const i = card.interval ?? 0, e = card.ease ?? 2.5;
  const ease = Math.round(Math.max(1.3, e + [-0.2, -0.15, 0, 0.15][g - 1]) * 100) / 100;
  const interval =
    g === 1 ? 1 : g === 2 ? Math.max(1, Math.round(i * 1.2)) : g === 3 ? (i ? Math.max(i + 1, Math.round(i * e)) : 1) : i ? Math.max(i + 2, Math.round(i * e * 1.3)) : 4;
  return { due: addDays(today, interval), interval, ease };
}

/** The `org_edit` "prop" value that buries CARD until tomorrow (interval and ease stay), or null for a new card (burying would schedule it). */
export const bury = (card: Pick<Card, "due">, today: string) => (card.due ? `DRILL_DUE ${addDays(today, 1)}` : null);

/** The `org_edit` "prop" value that stores a schedule in the card's drawer. */
export const propValue = (s: { due: string; interval: number; ease: number }) => `DRILL_DUE ${s.due}\nDRILL_INTERVAL ${s.interval}\nDRILL_EASE ${s.ease}`;

/** A cloze card's body: plain text and hidden spans. */
export type Cloze = (string | { answer: string; hint: string | null })[];
// `~code~`/`=verbatim=` (kept as is) or `{{answer}}`, `{{answer::hint}}`, Anki's `{{c1::answer::hint}}`; never three braces (macros, `{{{results()}}}`).
const CLOZE = /(?<![^\s('"{-])([~=])\S(?:[^\n]*?\S)?\1(?=[\s.,;:!?'")}\]-]|$)|(?<!\{)\{\{(?!\{)(?:c\d*::)?([^{}\n]+?)(?:::([^{}\n]+?))?\}\}(?!\})/g;

/** BODY split into text and `{{…}}` cloze spans (outside src/example blocks and code), or null when it has none. */
export function cloze(body: string): Cloze | null {
  const out: Cloze = [];
  let block = false, found = false;
  const text = (s: string) => {
    if (s) typeof out[out.length - 1] === "string" ? (out[out.length - 1] += s) : out.push(s);
  };
  for (const line of body.split(/(?<=\n)/)) {
    if (/^\s*#\+begin_(src|example)\b/i.test(line)) block = true;
    if (block) {
      text(line);
      if (/^\s*#\+end_(src|example)\b/i.test(line)) block = false;
      continue;
    }
    let at = 0;
    for (const m of line.matchAll(CLOZE)) {
      if (!m[2]) continue; // a code span
      text(line.slice(at, m.index));
      out.push({ answer: m[2], hint: m[3] ?? null });
      at = m.index + m[0].length;
      found = true;
    }
    text(line.slice(at));
  }
  return found ? out : null;
}

/** A set of cards to review: all of them, one note's or one tag's (own or inherited). */
export type Deck = { label: string; cards: Card[] };

/** "All", then each note (path under ROOT minus .org, else its file name), each folder (`books/`, only when
 *  it holds 2+ notes) and each tag, A-Z. */
export function decks(cards: Card[], root = ""): Deck[] {
  const by = (key: (c: Card) => string[], label: (k: string) => string, keep = (_: Card[]) => true) => {
    const m = new Map<string, Card[]>();
    for (const c of cards) for (const k of key(c)) (m.get(k) ?? m.set(k, []).get(k)!).push(c);
    return [...m].filter(([, cs]) => keep(cs)).map(([k, cs]) => ({ label: label(k), cards: cs })).sort((a, b) => a.label.localeCompare(b.label));
  };
  const r = root.replace(/\\/g, "/").replace(/\/$/, "");
  const rel = (p: string) => { p = p.replace(/\\/g, "/"); return r && p.startsWith(r + "/") ? p.slice(r.length + 1) : p.split("/").pop()!; };
  const folders = (c: Card) => { const d = rel(c.path).split("/").slice(0, -1); return d.map((_, i) => d.slice(0, i + 1).join("/") + "/"); };
  return [{ label: "All", cards },
    ...by((c) => [c.path], (p) => rel(p).replace(/\.org$/, "")),
    ...by(folders, (f) => f, (cs) => new Set(cs.map((c) => c.path)).size > 1),
    ...by((c) => c.tags, (t) => `:${t}:`)];
}

/** Due-card counts by TODAY: scheduled ones due now, new ones (never reviewed), and ones due
 *  tomorrow and in the next 7 days (tomorrow included). */
export function forecast(cards: Card[], today: string) {
  const [tomorrow, week] = [addDays(today, 1), addDays(today, 7)];
  const n = (f: (d: string) => boolean) => cards.filter((c) => c.due && f(c.due)).length;
  return { due: n((d) => d <= today), new: cards.filter((c) => !c.due).length, tomorrow: n((d) => d === tomorrow), week: n((d) => d > today && d <= week) };
}

/** "Due now 3 · new 2 · tomorrow 1 · next 7 days 4", or "new 2 (of 5)" when HELD new ones wait for the daily cap. */
export const forecastLine = (f: ReturnType<typeof forecast>, held = 0) =>
  `Due now ${f.due} · new ${held ? `${f.new - held} (of ${f.new})` : f.new} · tomorrow ${f.tomorrow} · next 7 days ${f.week}`;

/** CARDS with at most LIMIT new ones a day, INTRODUCED of them already reviewed today (0 = no limit);
 *  HELD: the new ones left for another day. */
export function capNew(cards: Card[], introduced: number, limit: number) {
  let room = limit ? Math.max(0, limit - introduced) : Infinity;
  const kept = cards.filter((c) => c.due || room-- > 0);
  return { cards: kept, held: cards.length - kept.length };
}

/** An edit at `line` of `path` changed the file's length by `delta`: move the later cards of that file with it. */
export function shift(cards: Card[], path: string, line: number, delta: number) {
  if (delta) for (const c of cards) if (c.path === path && c.line > line) c.line += delta;
}

/** End-of-session numbers from each reviewed card's FINAL grade (Again then Good counts as Good) and the session's MS: cards per grade, their total, the share graded Again (%) and "m:ss". */
export function summarise(finals: Grade[], ms: number) {
  const counts = [1, 2, 3, 4].map((g) => finals.filter((x) => x === g).length);
  const s = Math.max(0, Math.round(ms / 1000));
  return { n: finals.length, counts, again: finals.length ? Math.round((counts[0] / finals.length) * 100) : 0, time: `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}` };
}
