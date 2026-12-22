import { test } from "node:test";
import assert from "node:assert/strict";
import { addDays, bury, capNew, cloze, decks, due, forecast, forecastLine, grade, propValue, shift, summarise, type Card, type Cloze } from "./drill.ts";

const card = (title: string, d: string | null, interval: number | null = null, ease: number | null = null): Card => ({ path: "/n/a.org", line: 0, title, body: "x", tags: [], due: d, interval, ease });

test("shift: grading a card moves only later cards of the same note", () => {
  const at = (path: string, line: number): Card => ({ ...card("q", null), path, line });
  const cs = [at("/n/a.org", 1), at("/n/a.org", 6), at("/n/b.org", 6), at("/n/a.org", 0)];
  shift(cs, "/n/a.org", 1, 5);
  assert.deepEqual(cs.map((c) => c.line), [1, 11, 6, 0]);
  shift(cs, "/n/a.org", 1, 0);
  assert.equal(cs[1].line, 11);
});

test("addDays: month and year boundaries", () => {
  assert.equal(addDays("2026-10-30", 3), "2026-11-02");
  assert.equal(addDays("2026-12-31", 1), "2027-01-01");
  assert.equal(addDays("2028-02-28", 1), "2028-02-29");
});

test("due: past and today's cards and new ones, overdue first; future ones wait", () => {
  const cs = [card("new", null), card("later", "2026-10-24"), card("today", "2026-10-23"), card("old", "2026-10-01")];
  assert.deepEqual(due(cs, "2026-10-23").map((c) => c.title), ["old", "today", "new"]);
});

test("grade: a new card", () => {
  const today = "2026-10-23";
  assert.deepEqual(grade(card("q", null), 1, today), { due: "2026-10-24", interval: 1, ease: 2.3 });
  assert.deepEqual(grade(card("q", null), 2, today), { due: "2026-10-24", interval: 1, ease: 2.35 });
  assert.deepEqual(grade(card("q", null), 3, today), { due: "2026-10-24", interval: 1, ease: 2.5 });
  assert.deepEqual(grade(card("q", null), 4, today), { due: "2026-10-27", interval: 4, ease: 2.65 });
});

test("grade: a reviewed card grows by its ease; again resets; ease floors at 1.3", () => {
  const c = card("q", "2026-10-23", 10, 2.5);
  assert.deepEqual(grade(c, 3, "2026-10-23"), { due: "2026-11-17", interval: 25, ease: 2.5 });
  assert.deepEqual(grade(c, 4, "2026-10-23").interval, 33);
  assert.deepEqual(grade(c, 2, "2026-10-23").interval, 12);
  assert.deepEqual(grade(c, 1, "2026-10-23").interval, 1);
  assert.equal(grade(card("q", null, 1, 1.35), 1, "2026-10-23").ease, 1.3);
  assert.equal(grade(card("q", null, 1, 1.3), 3, "2026-10-23").interval, 2); // always grows
});

test("propValue: one KEY VALUE per line", () => {
  assert.equal(propValue({ due: "2026-10-24", interval: 1, ease: 2.3 }), "DRILL_DUE 2026-10-24\nDRILL_INTERVAL 1\nDRILL_EASE 2.3");
});

test("bury: scheduled cards get only a due date tomorrow, new cards stay unscheduled", () => {
  assert.equal(bury(card("a", "2026-10-01", 3, 2.5), "2026-12-31"), "DRILL_DUE 2027-01-01");
  assert.equal(bury(card("a", null), "2026-12-31"), null);
});

/** The question face of a cloze, or null. */
const q = (body: string) => cloze(body)?.map((p) => (typeof p === "string" ? p : `[${p.hint ?? "..."}]`)).join("") ?? null;
const answers = (c: Cloze | null) => c?.flatMap((p) => (typeof p === "string" ? [] : [p.answer]));

test("cloze: blanks spans, shows hints, keeps the answers", () => {
  assert.equal(q("The capital of France is {{Paris}}."), "The capital of France is [...].");
  assert.equal(q("{{Paris::city}} is in {{France}}"), "[city] is in [...]");
  assert.deepEqual(answers(cloze("{{Paris::city}} is in {{France}}\nand {{Europe}}")), ["Paris", "France", "Europe"]);
  assert.deepEqual(cloze("a {{b}} c"), ["a ", { answer: "b", hint: null }, " c"]);
});

test("cloze: Anki's c1:: prefix is dropped", () => {
  assert.equal(q("{{c1::Paris::capital}} and {{c::Rome}}"), "[capital] and [...]");
  assert.deepEqual(answers(cloze("{{c1::Paris::capital}} and {{c::Rome}}")), ["Paris", "Rome"]);
  assert.deepEqual(answers(cloze("{{cat::pet}}")), ["cat"]); // not a cN:: prefix
});

test("cloze: none, macros, nested braces and code are left alone", () => {
  assert.equal(cloze("plain answer"), null);
  assert.equal(cloze("{{{results(42)}}} and {{{title}}}"), null);
  assert.equal(cloze("{{a{b}}}"), null);
  assert.equal(cloze("{{unclosed"), null);
  assert.equal(cloze("run ~f({{x}})~ or =a {{y}} b="), null);
  assert.equal(cloze("#+begin_src js\nf({{x}})\n#+END_SRC"), null);
  assert.equal(q("#+begin_src js\nf({{x}})\n#+end_src\nthe {{answer}}"), "#+begin_src js\nf({{x}})\n#+end_src\nthe [...]");
  assert.equal(q("x = {{1}} and y={{2}}"), "x = [...] and y=[...]");
});

test("decks: all, then notes and tags (own or inherited) A-Z", () => {
  const cs: Card[] = [{ ...card("a", null), path: "/n/spanish.org", tags: ["lang"] }, { ...card("b", null), path: "/n/sub/french.org", tags: ["lang", "verbs"] }, card("c", null)];
  const ds = decks(cs);
  assert.deepEqual(ds.map((d) => [d.label, d.cards.map((c) => c.title).join("")]), [["All", "abc"], ["a", "c"], ["french", "b"], ["spanish", "a"], [":lang:", "ab"], [":verbs:", "b"]]);
  assert.deepEqual(decks([card("x", null)]).map((d) => d.label), ["All", "a"]); // one note, no tags: nothing to pick
});

test("decks: notes labelled by path under the notes dir, folders collect nested notes", () => {
  const at = (path: string, title: string): Card => ({ ...card(title, null), path });
  const cs = [at("/n/work/ideas.org", "a"), at("/n/home/ideas.org", "b"), at("/n/books/fic/x.org", "c"), at("/n/books/y.org", "d"), at("/n/solo/z.org", "e")];
  const ds = decks(cs, "/n");
  assert.deepEqual(ds.map((d) => [d.label, d.cards.map((c) => c.title).join("")]), [["All", "abcde"], ["books/fic/x", "c"], ["books/y", "d"], ["home/ideas", "b"], ["solo/z", "e"], ["work/ideas", "a"], ["books/", "cd"]]);
  assert.deepEqual(decks([at("C:\\n\\a\\b.org", "x"), at("C:\\n\\a\\c.org", "y")], "C:\\n").map((d) => d.label), ["All", "a/b", "a/c", "a/"]);
});

test("forecast: due now, new, tomorrow and the next 7 days by due date", () => {
  const cs = [card("old", "2026-10-01"), card("today", "2026-10-23"), card("new", null), card("new2", null), card("tmrw", "2026-10-24"), card("d7", "2026-10-30"), card("d8", "2026-10-31")];
  const f = forecast(cs, "2026-10-23");
  assert.deepEqual(f, { due: 2, new: 2, tomorrow: 1, week: 2 });
  assert.equal(forecastLine(f), "Due now 2 · new 2 · tomorrow 1 · next 7 days 2");
  assert.equal(forecastLine(f, 1), "Due now 2 · new 1 (of 2) · tomorrow 1 · next 7 days 2");
});

test("capNew: reviewed cards always, new ones up to the day's limit", () => {
  const cs = [card("old", "2026-10-01"), card("n1", null), card("n2", null), card("n3", null)];
  const t = (introduced: number, limit: number) => { const r = capNew(cs, introduced, limit); return [r.cards.map((c) => c.title).join(" "), r.held]; };
  assert.deepEqual(t(0, 2), ["old n1 n2", 1]);
  assert.deepEqual(t(1, 2), ["old n1", 2]);
  assert.deepEqual(t(5, 2), ["old", 3]); // over the limit already (it was lowered)
  assert.deepEqual(t(9, 0), ["old n1 n2 n3", 0]); // 0 = no limit
});

test("summarise: counts per final grade, share Again and time, no division by zero", () => {
  assert.deepEqual(summarise([1, 3, 3, 4], 125_000), { n: 4, counts: [1, 0, 2, 1], again: 25, time: "2:05" });
  assert.deepEqual(summarise([], 0), { n: 0, counts: [0, 0, 0, 0], again: 0, time: "0:00" });
});
