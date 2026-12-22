// README media: start the e2e build through tauri-driver (e2e/setup.ts) on a demo dataset in a
// temp dir, save PNGs to docs/screenshots/ (dark), then record GIFs to docs/gifs/ (light; frames
// assembled by ffmpeg). `npm run screenshots` (under `xvfb-run` without a display; CI: the
// manual "Screenshots" workflow). All content below is made up.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { browser, close, find, Key, launch, texts, type Dirs } from "./setup.ts";
import { GIFS } from "../scripts/media-size.ts";
import { selected } from "../scripts/pr-media.ts";

/** SCREENSHOTS_ONLY=a,b: save just those PNGs/GIFs (the flows still run); a feature's shot is one more shot("name") in pngs(). */
const only = process.env.SCREENSHOTS_ONLY ?? "";
const want = (name: string) => selected([name], only).length > 0;

const out = resolve(process.env.SCREENSHOTS_DIR ?? "docs/screenshots");
const gifOut = resolve(process.env.GIFS_DIR ?? "docs/gifs");

const pad = (n: number) => String(n).padStart(2, "0");
const day = (offset: number) => { const d = new Date(); d.setHours(12, 0, 0, 0); d.setDate(d.getDate() + offset); return d; };
const iso = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const wd = (d: Date) => d.toLocaleDateString("en-US", { weekday: "short" });
/** Org timestamp OFFSET days from today: <2026-10-02 Fri>, with optional time and repeater. */
const ts = (offset: number, extra = "") => `<${iso(day(offset))} ${wd(day(offset))}${extra ? " " + extra : ""}>`;
const its = (offset: number) => `[${iso(day(offset))} ${wd(day(offset))}]`;

function write(path: string, text: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text.replace(/^\n/, ""));
}

/** config.toml lines on top of setup.ts's. */
const config = [`templates = []`, `bibliography_file = "~/refs.bib"`, `activity_calendar = "~/work.ics\\n~/personal.ics"`,`ledger_budgets = ["food=200", "transport=60"]`, ``, `[[views]]`, `name = "Work this week"`, `query = "tag:work due:<=+7d"`, ``, `[[feeds]]`, `name = "Orchard blog"`, `url = "https://blog.example/feed.xml"`, ``, `[[feeds]]`, `name = "Release notes"`, `url = "https://releases.example/atom.xml"`, `heading = "Upgrades"`, ``, `[tag_colors]`, `work = "#3b82f6"`, `docs = "#16a34a"`];

/** A small Markdown vault outside the notes folder, for the import preview (#900). */
let vault = "";
/** A Kindle clippings file outside the notes folder, for the highlights import preview (#1040). */
let clippings = "";
/** A todo.txt file outside the notes folder, for the task import preview (#1677). */
let todotxt = "";
/** The demo notes folder, for a note a shot adds and removes again. */
let notesDir = "";

function fixtures({ root, notes, data }: Dirs) {
  notesDir = notes;
  vault = join(root, "Obsidian vault");
  write(join(vault, "Garden.md"), "---\ntags: [home]\n---\n# Garden\n- [ ] Plant tulips, see [[Bulbs]]\n![](img/bed.png)\n");
  write(join(vault, "plants/Bulbs.md"), "Order from the **spring** catalogue.\n");
  write(join(vault, "Reading.md"), "## Next\n- *Braiding Sweetgrass*\n");
  clippings = join(root, "My Clippings.txt");
  const clip = (book: string, loc: string, text: string) => `${book}\n- Your Highlight on page 3 | Location ${loc} | Added on Monday, January 6, 2025 9:12:00 PM\n\n${text}\n==========\n`;
  write(clippings, clip("Braiding Sweetgrass (Robin Wall Kimmerer)", "120-122", "All flourishing is mutual.") + clip("Braiding Sweetgrass (Robin Wall Kimmerer)", "410-413", "Paying attention is a form of reciprocity with the living world.") + clip("The Overstory (Richard Powers)", "88-90", "The best time to plant a tree was twenty years ago."));
  todotxt = join(root, "todo.txt");
  write(todotxt, "(A) Call the plumber +House @phone due:2025-03-04\nx 2025-02-01 2025-01-20 Renew passport +Travel\nWater the ferns @home t:2025-03-01 rec:1w\n");
  write(join(notes, "templates/notes/project.org"), "#+title: Project\n* Goal: %^{Goal}\n* Next actions\n- %?\n* Log\n");
  write(join(notes, "templates/notes/book.org"), "#+title: Book\n- Author: %^{Author}\n* Highlights\n%?\n");
  write(join(notes, "templates/notes/person.org"), "#+title: Person\n* Context\n%?\n* Last talked\n");
  const m = iso(day(0)).slice(0, 7); // current month, so the entries show in the Ledger view whatever today is
  write(join(notes, "ledger.org"), `* ${m}
- ${m}-01 +2400 EUR salary @Orchard Labs #income
- ${m}-02 -64.20 EUR groceries @Corner Market #food
- ${m}-03 -48.90 EUR monthly pass @Metro #transport
- ${m}-05 -112.40 EUR dinner with friends @Olive #food
- ${m}-06 -18.50 EUR coffee beans @Roastery #food
${[1, 2, 3].map((k) => { const p = iso(new Date(+m.slice(0, 4), +m.slice(5, 7) - 1 - k, 15)).slice(0, 7); return `* ${p}\n- ${p}-01 +2400 EUR salary @Orchard Labs #income\n- ${p}-04 -${180 + 40 * k}.00 EUR groceries #food\n- ${p}-09 -48.90 EUR monthly pass @Metro #transport\n`; }).join("")}`);
  write(join(notes, "orchard.org"), `
:PROPERTIES:
:ID: orchard
:END:
#+title: Orchard platform

Backend for the [[id:harbor][Harbor app]]. See [[id:adr][Decisions]] and [[id:sync][Team sync]].

* Goals for Q4 [1/2]
- [X] Move image uploads to the new storage bucket
- [ ] p95 API latency under 200 ms

* Budget
| Item              | Qty | Unit cost | Total |
|-------------------+-----+-----------+-------|
| Build minutes     |  12 |        40 |   480 |
| Staging instances |   3 |       110 |   330 |
|-------------------+-----+-----------+-------|
| Sum               |     |           |   810 |
#+TBLFM: $4=$2*$3::@>$4=vsum(@I..@II)

* Rate limiter
#+begin_src rust
fn allow(bucket: &mut Bucket, now: Instant) -> bool {
    bucket.refill(now);
    if bucket.tokens < 1.0 { return false; }
    bucket.tokens -= 1.0;
    true
}
#+end_src

* TODO [#A] Load test the rate limiter :work:
DEADLINE: ${ts(2)}
* NEXT Write the partner onboarding guide :work:docs:
SCHEDULED: ${ts(0)}
`);

  write(join(notes, "harbor.org"), `
:PROPERTIES:
:ID: harbor
:END:
#+title: Harbor app

Mobile client for field crews. Talks to [[id:orchard][Orchard]]; offline sync design in
[[id:sync-design][Offline sync]].

* TODO [#B] Fix the crash when a photo upload is cancelled :work:bug:
SCHEDULED: ${ts(-1)}
* TODO Review the release checklist :work:
SCHEDULED: ${ts(0, "14:00")}
* WAIT App store review for 3.2 :work:
${[-1, -2, -2, -5, -8, -9, -9, -9, -15, -23, -30, -44].map((o, i) => `* DONE Release task ${i + 1} :work:\nCLOSED: ${its(o)}\n`).join("")}\
* DONE Pair on the offline queue :work:@lena:
CLOSED: ${its(-41)}
* DONE Send the store screenshots :work:@omar:
CLOSED: ${its(-9)}
* Field crew feedback :@priya:
`);

  write(join(notes, "sync-design.org"), `
:PROPERTIES:
:ID: sync-design
:END:
#+title: Offline sync

Last-writer-wins per field, with a vector clock per record. See [[id:adr][ADR 7]].
Server side lives in [[id:orchard][Orchard]].

#+begin_src mermaid
sequenceDiagram
  Phone->>Server: push edits + vector clock
  Server->>Server: merge per field
  Server-->>Phone: merged record
#+end_src
`);

  write(join(notes, "adr.org"), `
:PROPERTIES:
:ID: adr
:END:
#+title: Decisions

* ADR 7: Field-level merge for offline edits
Accepted. Discussed in [[id:sync][Team sync]].
* ADR 8: One region until partner traffic doubles
Proposed.
`);

  write(join(notes, "team-sync.org"), `
:PROPERTIES:
:ID: sync
:END:
#+title: Team sync

* ${its(-7)}
- Sync design review went well; open question on tombstones.
* ${its(0)}
- Rate limiter ready for load testing.
- [[id:reading][Reading list]] has the paper on CRDTs.
`);

  write(join(notes, "reading.org"), `
:PROPERTIES:
:ID: reading
:END:
#+title: Reading list

* TODO Read "Local-first software" :reading:
* DONE Designing Data-Intensive Applications, ch. 5 :reading:
`);

  write(join(notes, "regions.org"), `
#+title: Regional rollout

A table wider than the text column stays on one line and scrolls sideways.

| Region | Launch date | Owner | Status | Notes on the rollout and what is still blocking it |
|--------+-------------+-------+--------+-----------------------------------------------------|
| EU     | 2026-03-01  | Mia   | live   | Data residency sign-off finished in January          |
| US     | 2026-04-15  | Sam   | beta   | Waiting on the payment provider's sandbox keys       |
`);

  write(join(notes, "glossary.org"), `
#+title: Harbor glossary
#+TOC: headlines 2

* Terms
- <<<Berth>>> :: a slot a vessel is assigned for one visit.
- <<<Manifest>>> :: the cargo list a vessel files before it docks.

* Notes
Every berth gets one manifest per visit; a missing Manifest blocks the berth.
Late manifests go to the harbor master, not to [[file:harbor.org][the Harbor app]].
`);

  // #1618: `#+INCLUDE:` shows a script that lives next to the note, read-only under the line.
  write(join(notes, "runbook.org"), `
#+title: Deploy runbook

Run this from the repo root; it stops on the first failing step.
#+INCLUDE: "scripts/deploy.sh" src sh :lines "2-"
`);
  write(join(notes, "scripts/deploy.sh"), `
#!/bin/sh
set -eu
npm ci && npm run build
rsync -a dist/ deploy@harbor:/srv/app/
`);

  // #1651: flashcards in two notes and a filetag, so the review offers decks.
  write(join(notes, "spanish.org"), `
#+title: Spanish
#+filetags: :lang:

* el puerto :drill:
the harbor
* el muelle :drill:
the pier
`);
  write(join(notes, "french.org"), `
#+title: French
#+filetags: :lang:

* le quai :drill:
:PROPERTIES:
:DRILL_DUE: ${iso(new Date(Date.now() + 86400000))}
:END:
the quay
`);

  // #1617: `#+MACRO:` definitions and calls, shown expanded off the cursor line.
  write(join(notes, "macros.org"), `
#+title: Harbor release notes
#+MACRO: version 2.4
#+MACRO: issue issue #$1
#+MACRO: owner $1 (on call: $2)

* Harbor {{{version}}}
- Berth booking no longer double-books a slot ({{{issue(412)}}}).
- Manifests import from CSV ({{{issue(398)}}}).
- Release owner: {{{owner(Mia, Sam)}}}
`);

  // #1650: a cloze flashcard, its `{{…}}` spans blanked on the question side.
  write(join(notes, "cards.org"), `
#+title: Harbor cards

* Berths :drill:
A vessel gets one {{berth::slot}} per visit and files a {{manifest}} before it docks.
`);

  // #1378: the `activity_calendar`: a meeting today, a fixed block in the day plan.
  const ymd = iso(new Date()).replaceAll("-", "");
  write(join(root, "work.ics"), `BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:demo1\nDTSTART:${ymd}T150000\nDTEND:${ymd}T160000\nSUMMARY:Harbor sprint review\nEND:VEVENT\nEND:VCALENDAR\n`);
  write(join(root, "personal.ics"), "BEGIN:VCALENDAR\nEND:VCALENDAR\n"); // #1412: a second calendar, merged

  // #1335: the `bibliography_file` (config below, `~` = the temp root) and a note citing it, one key unknown.
  write(join(root, "refs.bib"), `@article{kleppmann19, author = {Kleppmann, Martin and Wiggins, Adam and van Hardenberg, Peter}, title = {Local-first software}, journal = {Onward!}, year = {2019}}
@book{shapiro11, author = {Shapiro, Marc and Preguiça, Nuno}, title = {Conflict-free replicated data types}, publisher = {INRIA}, year = {2011}}
@inproceedings{terry95, author = {Terry, Douglas}, title = {Managing update conflicts in Bayou}, booktitle = {SOSP}, year = {1995}}
`);
  write(join(notes, "literature.org"), `
#+title: Sync literature

* Why local-first
Offline edits merge without a server [cite:@kleppmann19], using CRDTs [cite:see @shapiro11 p. 3;@terry95].
Conflict-free merges still need a review queue [cite:@missing21].

* Next
Compare with operational transforms.

* References
#+PRINT_BIBLIOGRAPHY:
`);

  write(join(notes, "home.org"), `
#+title: Home

* TODO [#A] Renew the bike insurance :home:
DEADLINE: ${ts(5)}
* TODO Book a dentist appointment :home:
SCHEDULED: ${ts(0)}
* TODO Stretch for ten minutes
SCHEDULED: ${ts(0, ".+1d")}
:PROPERTIES:
:STYLE: habit
:LAST_REPEAT: ${its(-1)}
:END:
:LOGBOOK:
${[-1, -2, -3, -5, -6, -7, -8, -9, -10, -12, -13, -14, -15, -16, -17, -18, -19, -20].map((o) => `- State "DONE"       from "TODO"       ${its(o)}`).join("\n")}
:END:
* Maja :@maja:
:PROPERTIES:
:BIRTHDAY: ${day(2).getFullYear() - 34}${iso(day(2)).slice(4)}
:END:
`);

  write(join(notes, "inbox.org"), `
* TODO Ask about the conference budget :work:
* TODO Order new keyboard keycaps
`);

  write(join(notes, "daily", `${iso(day(0))}.org`), `
#+title: ${iso(day(0))}

- Morning: planning for the [[id:orchard][Orchard]] load test.
- Lunch walk by the river, first cold day.
- Idea: show sync conflicts inline instead of in a dialog.
`);

  // Time log: this week and last week, plus a timer running now.
  write(join(data, "work", "projects.toml"), `
[Orchard]
export_code = "ORC-100"
rounding = 0.25

[Harbor]
export_code = "HRB-210"
rounding = 0.25

[Internal]
export_code = "INT"
`);
  const ev: object[] = [];
  const at = (d: Date, h: number, m = 0) => `${iso(d)}T${pad(h)}:${pad(m)}:00`;
  const plan: [string, string, number, number, number, number][] = [ // project, note, from h:m, to h:m
    ["Orchard", "Rate limiter", 8, 30, 11, 45],
    ["Internal", "Team sync", 12, 30, 13, 15],
    ["Harbor", "Photo upload fixes", 13, 15, 17, 30],
  ];
  const alt: typeof plan = [
    ["Harbor", "Offline sync review", 8, 0, 10, 30],
    ["Orchard", "Partner API keys", 10, 45, 15, 0],
    ["Internal", "Interviews", 15, 0, 16, 20],
  ];
  for (let o = -10; o < 0; o++) {
    const d = day(o);
    if (d.getDay() === 0 || d.getDay() === 6) continue;
    for (const [project, note, h1, m1, h2, m2] of o % 2 ? plan : alt) {
      ev.push({ ev: "in", t: at(d, h1, m1), project }, { ev: "out", t: at(d, h2, m2), note });
    }
  }
  // Today, relative to now so it never runs into the future.
  const ago = (min: number) => { const d = new Date(Date.now() - min * 60_000); return `${iso(d)}T${pad(d.getHours())}:${pad(d.getMinutes())}:00`; };
  ev.push(
    { ev: "in", t: ago(390), project: "Orchard" }, { ev: "out", t: ago(225), note: "Load test plan" },
    { ev: "in", t: ago(180), project: "Internal" }, { ev: "out", t: ago(150), note: "Team sync" },
    { ev: "in", t: ago(140), project: "Harbor", task: "Fix the crash when a photo upload is cancelled" },
  );
  write(join(data, "work", "timelog.jsonl"), ev.map((e) => JSON.stringify(e)).join("\n") + "\n");
}

const pause = (ms = 600) => browser.pause(ms);
const type = async (s: string) => { for (const c of s) await browser.keys(c); };
const size = (h = 800) => browser.setWindowSize(1280, h).catch((e) => console.warn("setWindowSize:", e.message));

/** Start the app on fresh demo data in GTK_THEME, run FN, close it. */
async function session(theme: string, fn: () => Promise<void>) {
  process.env.GTK_THEME = theme; // launch() passes process.env on
  // The app's git backup of the demo dirs needs an identity (HOME is a temp dir), or the top bar says it failed.
  for (const k of ["AUTHOR", "COMMITTER"]) Object.assign(process.env, { [`GIT_${k}_NAME`]: "Margin demo", [`GIT_${k}_EMAIL`]: "demo@example.invalid" });
  await launch({ config, files: fixtures });
  try {
    await size();
    await browser.$(".agenda h1").waitForDisplayed();
    await fn();
  } finally {
    await close();
  }
}

/** Press KEYS until the picker labelled PROMPT shows (a keypress can be lost while the page settles). */
async function picker(keys: string | string[], prompt: string) {
  const shown = async () => (await texts(".picker label span")).some((t) => t.includes(prompt));
  await browser.waitUntil(async () => {
    if (await shown()) return true;
    await browser.keys(keys);
    await pause(400);
    return shown();
  }, { timeoutMsg: `no “${prompt}” picker` });
}

/** Wait until the open tab is FILE. */
const opened = (file: string) => browser.waitUntil(async () => (await browser.$(".status .file").getText()) === file, { timeoutMsg: `${file} didn't open` });

async function pngs() {
  const shot = async (name: string) => { if (!want(name)) return; await pause(); await browser.saveScreenshot(join(out, `${name}.png`)); console.log(`saved ${name}.png`); };
  const open = async (q: string, file: string) => {
    await picker([Key.Ctrl, "p"], "Open a note");
    await type(q);
    await pause(300);
    await browser.keys(Key.Enter);
    await opened(file); // an unmatched title would create a new empty note instead
    await pause();
  };
  const command = async (q: string) => {
    await picker([Key.Ctrl, "k"], "Run a command");
    await type(q);
    await pause(300);
    await browser.keys(Key.Enter);
    await pause();
  };

  // Open a few notes first so the tabs and Ctrl P look lived in.
  for (const [q, file] of [["Reading list", "reading.org"], ["Offline sync", "sync-design.org"], ["Harbor app", "harbor.org"], ["Orchard platform", "orchard.org"]]) await open(q, file);
  await browser.keys(Key.Escape);
  await browser.keys("}"); // cursor off the title line, so it renders
  await shot("note");

  if (want("mermaid")) { // #931
    await open("Offline sync", "sync-design.org");
    await browser.keys(Key.Escape);
    await browser.$(".cm-diagram svg").waitForDisplayed({ timeout: 20_000 });
    await shot("mermaid");
    await open("Orchard platform", "orchard.org");
  }

  if (want("whatsnew")) { // #1491: the changelog modal after an update
    const { version } = JSON.parse(readFileSync(join(import.meta.dirname, "../src-tauri/tauri.conf.json"), "utf8"));
    await browser.execute((v) => localStorage.setItem("last-notes", JSON.stringify({ from: "0.1.0", to: v, body: "### Features\n- Zoom the editor with Ctrl+scroll\n- What's new now opens as a dialog\n\n### Fixes\n- Agenda keeps its scroll position" })), version);
    await command("Show what's new");
    await browser.$(".whatsnew").waitForDisplayed();
    await shot("whatsnew");
    await browser.keys(Key.Escape);
  }

  if (want("wide-table")) { // #1212
    await open("Regional rollout", "regions.org");
    await browser.keys(Key.Escape);
    await browser.keys("}");
    await shot("wide-table");
    await open("Orchard platform", "orchard.org");
  }

  if (want("radio-targets")) { // #1265: mentions of <<<Berth>>> / <<<Manifest>>> render as links
    await open("Harbor glossary", "glossary.org");
    await browser.keys(Key.Escape);
    await browser.keys("}"); // cursor off the title line, so it renders
    await shot("radio-targets");
    await shot("toc"); // #1295: the #+TOC: line shows the outline under it
    await open("Orchard platform", "orchard.org");
  }

  if (want("include")) { // #1618: the included file shows read-only under the #+INCLUDE: line
    await open("Deploy runbook", "runbook.org");
    await browser.keys(Key.Escape);
    await find(".cm-transclude", "rsync");
    await shot("include");
    await open("Orchard platform", "orchard.org");
  }

  if (want("drill-decks")) { // #1651: the deck picker with due/total counts
    await command("Flashcards: review a deck");
    await find(".picker", "spanish");
    await shot("drill-decks");
    await browser.keys(Key.Escape);
    await pause();
  }

  if (want("macros")) { // #1617: {{{name(args)}}} calls show their expansion
    await open("Harbor release notes", "macros.org");
    await browser.keys(Key.Escape);
    await browser.keys("}"); // cursor off the title line, so it renders
    await shot("macros");
    await open("Orchard platform", "orchard.org");
  }

  if (want("drill-cloze")) { // #1650: the question face of a cloze card
    await command("Flashcards: review a deck");
    await find(".picker", "spanish");
    await type("cards");
    await pause(300);
    await browser.keys(Key.Enter); // the cards.org deck
    await find(".dialog .a", "[slot]");
    await shot("drill-cloze");
    await browser.keys(Key.Escape);
    await pause();
  }

  if (want("drill-summary")) { // #1669: the end-of-session summary
    await command("Flashcards: review a deck");
    await find(".picker", "spanish");
    await type("cards");
    await pause(300);
    await browser.keys(Key.Enter);
    await find(".dialog .q", "");
    for (let i = 0; i < 20 && !(await texts(".dialog")).join().includes("reviewed in"); i++) { // 3 = good
      await browser.keys(" ");
      await browser.keys(i % 3 ? "3" : "1");
      await pause(200);
    }
    await find(".dialog", "reviewed in");
    await shot("drill-summary");
    await browser.keys(Key.Enter);
    await pause();
  }

  if (want("citations")) { // #1335: author-year chips, an unknown key flagged, `@` completion inside [cite:…]
    await open("Sync literature", "literature.org");
    await browser.keys(Key.Escape);
    await type("GA [cite:@");
    await find(".cm-tooltip-autocomplete li", "kleppmann19");
    await shot("citations");
    await browser.keys(Key.Escape); // closes the popup
    await browser.keys(Key.Escape);
    await type("u");
    await open("Orchard platform", "orchard.org");
  }

  if (want("syntax-completion")) { // #1345: `#+` offers the org keywords and block skeletons
    await browser.keys(Key.Escape);
    await type("Go#+be");
    await find(".cm-tooltip-autocomplete li", "begin: clocktable");
    await shot("syntax-completion");
    await browser.keys(Key.Escape); // closes the popup
    await browser.keys(Key.Escape);
    await type("u");
  }

  if (want("inline-babel")) { // #1588: inline src_ / call_ forms styled as code, with an inline result after them
    await browser.keys(Key.Escape);
    await type("GoBuild size: src_sh{du -sh dist | cut -f1} {{{results(=42M=)}}}, tests: call_count(dir=\"e2e\").");
    await browser.keys(Key.Escape);
    await type("k");
    await shot("inline-babel");
    await type("u");
  }

  if (want("print-bibliography")) { // #1336: the cited entries listed under #+PRINT_BIBLIOGRAPHY:, unknown key as [key?]
    await open("Sync literature", "literature.org");
    await find(".cm-org-bibliography li", "Local-first software");
    await shot("print-bibliography");
    await open("Orchard platform", "orchard.org");
  }

  if (want("note-template")) { // #1253: Ctrl+Shift+N lists templates/notes/
    await picker([Key.Ctrl, Key.Shift, "n"], "New note from template");
    await shot("note-template");
    await browser.keys(Key.Escape);
    await pause();
  }

  await command("Show note graph");
  await shot("graph");
  await command("Show note graph"); // toggle off again

  await command("View: toggle outline");
  await shot("outline");
  await command("View: toggle outline");

  await browser.keys([Key.Ctrl, "1"]);
  await browser.$(".agenda h1").waitForDisplayed();
  await shot("today");
  if (want("retro")) { // #1281: the built-in retro look
    await browser.execute(() => { document.documentElement.dataset.look = "retro"; });
    await shot("retro");
    await browser.execute(() => { delete document.documentElement.dataset.look; });
  }
  if (want("emacs")) { // #1386: the built-in emacs look and the layout it brings
    await browser.execute(() => Object.assign(document.documentElement.dataset, { look: "emacs", layout: "emacs" }));
    await shot("emacs");
    await browser.execute(() => { delete document.documentElement.dataset.look; delete document.documentElement.dataset.layout; });
  }
  for (const l of ["rail", "compact"]) if (want(l)) { // #1310: the built-in layouts
    await browser.execute((l) => { document.documentElement.dataset.layout = l; }, l);
    await shot(l);
    await browser.execute(() => { delete document.documentElement.dataset.layout; });
  }
  if (want("birthday")) { // #1183: Maja's birthday heads-up in Today
    await find(".agenda .row .title", "Maja");
    await shot("birthday");
  }
  if (want("dayplan-calendar")) { // #1378: a calendar event as a fixed, hatched block
    await browser.keys("w");
    await find(".dayplan .blk.busy", "Harbor sprint review");
    await shot("dayplan-calendar");
    await browser.keys("w");
  }
  if (want("dayplan-gap")) { // #1365: P picks an untimed task for a free gap (none after 18:00: no shot)
    await browser.keys("w");
    await browser.$(".dayplan").waitForDisplayed();
    await browser.keys("P");
    if (await browser.$(".picker").waitForDisplayed({ timeout: 3000 }).catch(() => false)) {
      const which = async () => (await texts(".picker label span")).some((t) => t.includes("Plan which free time?"));
      if (await which()) { await browser.keys(Key.Enter); await browser.waitUntil(async () => !(await which()), { timeoutMsg: "gap picker still open" }); }
      await shot("dayplan-gap");
      await browser.keys(Key.Escape);
    } else console.log("dayplan-gap: no free gap left today, skipped");
    await browser.keys("w");
  }
  if (want("ledger")) { // #1186: month totals, per category and budget bars
    await command("Go to Ledger (month totals)");
    await browser.$(".ledger").waitForDisplayed();
    await shot("ledger");
  }
  if (want("ledger-year")) { // #1196: month-by-category table and savings rate
    if (!want("ledger")) await command("Go to Ledger (month totals)");
    await browser.$(".ledger").waitForDisplayed();
    await browser.keys("y");
    await browser.$(".ledger .year").waitForDisplayed();
    await shot("ledger-year");
    await browser.keys("y");
  }
  if (want("month-calendar")) { // #1039
    await command("Go to Month calendar");
    await browser.$(".monthcal .day").waitForDisplayed();
    await shot("month-calendar");
  }

  await browser.keys([Key.Ctrl, "4"]);
  await browser.$(".time h1").waitForDisplayed();
  await size(900); // taller, so the Clock / Balance / More lane fits without its last button row clipped
  await shot("time");
  await size();
  if (want("activity") || want("activity-closed")) {
    await command("Time: activity calendar");
    await browser.$(".activity").waitForDisplayed();
    await shot("activity");
    await browser.keys("r"); // tasks closed (#919)
    await browser.$(".activity header .dim*=tasks closed").waitForDisplayed();
    await shot("activity-closed");
    await browser.keys(Key.Escape);
  }

  await browser.keys([Key.Ctrl, "1"]);
  await picker([Key.Ctrl, "k"], "Run a command");
  await type("task");
  await shot("palette");
  await browser.keys(Key.Escape);

  if (want("workspaces")) { // #1300: Space w W lists the saved sets of tabs
    await command("Workspace: save open tabs");
    await type("Harbor launch");
    await browser.keys(Key.Enter);
    await pause();
    await command("Workspace: switch");
    await shot("workspaces");
    await browser.keys(Key.Escape);
    await pause();
  }

  if (want("web-links")) { // #1325: Space n W against a local server (moved, gone, fine) and a host that doesn't exist
    const server = createServer((req, res) => {
      const to = req.url === "/docs/v1" ? "/docs/v2" : null;
      res.writeHead(to ? 301 : req.url === "/blog/sync" ? 404 : 200, to ? { Location: to } : {}).end();
    });
    await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
    const at = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
    const file = join(notesDir, "bookmarks.org");
    write(file, `#+title: Bookmarks\n- [[${at}/docs/v1][Orchard API docs]]\n- [[${at}/blog/sync][Offline sync post]]\n- [[${at}/guide][Harbor guide]]\n- [[https://seed-catalogue.invalid/spring][Seed catalogue]]\n`);
    await pause(1500); // the watcher indexes the new note
    await command("Notes: check web links");
    await browser.waitUntil(async () => (await texts(".picker label span")).some((t) => t.includes("dead or moved")), { timeout: 30_000, timeoutMsg: "no web link results" });
    await shot("web-links");
    await browser.keys(Key.Escape);
    rmSync(file);
    server.close();
    await pause();
  }

  if (want("search-regex")) { // #968
    await command("Search in all notes");
    await type('re:"harbou?r|orchard" -todo');
    await pause(500);
    await shot("search-regex");
    await browser.keys(Key.Escape);
  }

  if (want("people-last")) { // #969: people longest out of touch first
    await command("People: a person's open tasks and mentions");
    await find(".picker li small", "41 d ago");
    await shot("people-last");
    await browser.keys(Key.Escape);
  }

  if (want("inbox-process")) { // #1137: Esc stops the walk without touching the inbox
    await command("Inbox: process");
    await find(".picker label span", "Inbox 1/2: ");
    await shot("inbox-process");
    await browser.keys(Key.Escape);
  }

  if (want("crypt-notice")) { // #1086: the one-time notice before the first lock; Esc locks nothing
    await open("Harbor app", "harbor.org");
    await browser.keys(Key.Escape);
    await type("G"); // under a heading
    await command("Note: lock (encrypt)");
    await find(".picker label span", "Lock this heading");
    await shot("crypt-notice");
    await browser.keys(Key.Escape);
  }

  if (want("crypt-remove")) { // #1168: the confirm before a locked heading goes back to plain text; Esc changes nothing
    await open("Harbor app", "harbor.org");
    await browser.keys(Key.Escape);
    await type("G"); // under a heading
    await command("Note: remove the encryption");
    await find(".picker label span", "Remove the encryption");
    await shot("crypt-remove");
    await browser.keys(Key.Escape);
  }

  if (want("crypt-unlocked")) { // #1157: a :crypt:-tagged heading whose body isn't locked is marked
    await open("Harbor app", "harbor.org");
    await browser.keys(Key.Escape);
    await type("Go* Secrets :crypt:\nplain text");
    await browser.keys(Key.Escape);
    await type("gg"); // cursor off the heading so the marker shows
    await find(".cm-org-crypt", "not locked");
    await shot("crypt-unlocked");
    await type("Gu"); // undo
  }

  if (want("crypt-unlocked-list")) { // #1169: every :crypt: heading whose body isn't locked, across notes
    await open("Harbor app", "harbor.org");
    await browser.keys(Key.Escape);
    await type("Go* Secrets :crypt:\nplain text");
    await browser.keys(Key.Escape);
    await type(":w");
    await browser.keys(Key.Enter);
    await pause(500);
    await command("Notes: find :crypt: headings that aren't locked");
    await find(".picker li", "Secrets");
    await shot("crypt-unlocked-list");
    await browser.keys(Key.Escape);
    await type("u:w"); // undo and save, so later shots see the demo note as it was
    await browser.keys(Key.Enter);
  }

  await command("Notes: replace text in all notes"); // the preview only: Esc writes nothing
  await type("Harbor");
  await browser.keys(Key.Enter);
  await pause(300);
  await browser.keys([Key.Ctrl, "a"]);
  await type("Harbour");
  await browser.keys(Key.Enter);
  await find(".picker label span", "Replace “Harbor” with “Harbour”");
  await shot("replace");
  await browser.keys(Key.Escape);

  await command("Notes: import a Markdown"); // the preview only: Esc writes nothing
  await type(vault);
  await browser.keys([Key.Ctrl, Key.Enter]); // the typed folder, not a completion (#1683)
  await find(".picker label span", "Import 3 notes");
  await shot("md-import");
  await browser.keys(Key.Escape);

  await command("Notes: import Kindle"); // the preview only: Esc writes nothing
  await type(clippings);
  await browser.keys(Key.Enter);
  await find(".picker label span", "Import 3 highlights");
  await shot("highlights-import");
  await browser.keys(Key.Escape);

  await command("Tasks: import from todo.txt"); // path completion (#1683)
  await type(`${dirname(todotxt)}/`);
  await find(".picker li[role=option]", todotxt);
  await shot("path-complete");
  await browser.keys(Key.Escape);

  await command("Tasks: import from todo.txt"); // the preview only: Esc writes nothing
  await type(todotxt);
  await browser.keys(Key.Enter);
  await find(".picker label span", "Import 3 tasks");
  await shot("task-import");
  await browser.keys(Key.Escape);

  await open("Harbor app", "harbor.org");
  await browser.keys(Key.Escape);
  await type("Go"); // inline [[ completion (#899)
  await type("Mobile side: [[Orch");
  await find(".cm-tooltip-autocomplete li", "Orchard");
  await shot("complete");
  await browser.keys(Key.Escape); // closes the popup
  await browser.keys(Key.Escape);
  await type("u");

  await command("Split view: open a note");
  await type("Orchard platform");
  await pause(300);
  await browser.keys(Key.Enter);
  await opened("orchard.org"); // the right pane has focus
  await browser.keys(Key.Escape);
  await shot("split");

  if (want("meeting-note")) { // #1227: an ad-hoc meeting note (not the demo calendar event)
    await command("Meeting note from calendar event");
    await find(".picker label span", "Meeting note for");
    await type("ad-hoc");
    await browser.keys(Key.Enter);
    await find(".picker label span", "Meeting title");
    await type("Harbor release sync");
    await browser.keys(Key.Enter);
    await opened(`${iso(new Date())} Harbor release sync.org`);
    await find(".picker label span", "Track time on project"); // the clock-in offer (#1234)
    await shot("meeting-note");
  }

  await browser.keys([Key.Ctrl, ","]); // the MCP snippet (#929)
  await (await find(".settings .chips button", "AI chat")).click();
  await browser.$(".settings .mcp code").waitForDisplayed();
  await shot("mcp");
  if (want("ai-tools")) { // #963: the switch, shown as the backend is Ollama (the default)
    await (await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Let the model look things up itself")]]`)).scrollIntoView({ block: "center" });
    await shot("ai-tools");
  }

  if (want("feeds")) { // #981: the feeds list in Settings
    await (await find(".settings .chips button", "Feeds")).click();
    await shot("feeds");
  }

  if (want("calendar-sources")) { // #1412: several calendars, one per line
    await (await find(".settings .chips button", "Integrations")).click();
    await (await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Meeting calendars")]]`)).scrollIntoView({ block: "center" });
    await shot("calendar-sources");
  }

  if (want("bundled-packages")) { // #1419: built-in features shipped as packages, untick to not load one
    await (await find(".settings .chips button", "Areas")).click();
    await (await browser.$(`//div[contains(@class, "settings")]//div[span[contains(., "Bundled packages")]]`)).scrollIntoView({ block: "center" });
    await shot("bundled-packages");
  }

  if (want("semantic-index")) { // #965: the switch and its status; CI has no Ollama, so it shows why
    await (await find(".settings .chips button", "AI chat")).click();
    await (await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Semantic index of my notes")]]/input`)).click();
    await (await find(".settings button", "Save ai chat")).click();
    await find(".status .msg", "Settings saved");
    const rebuild = await find(".settings button", "Rebuild");
    await rebuild.scrollIntoView({ block: "center" });
    await browser.waitUntil(async () => (await browser.$$(".settings .error").length) > 0, { timeout: 10000 }).catch(() => {});
    await shot("semantic-index");
  }

  if (want("builtin-embedder")) { // #1148: Ollama drafts, the built-in embedder picked for the index
    await (await find(".settings .chips button", "AI chat")).click();
    const on = await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Semantic index of my notes")]]/input`);
    if (!(await on.isSelected())) {
      await on.click();
      await (await find(".settings button", "Save ai chat")).click();
      await find(".status .msg", "Settings saved");
    }
    await (await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Embedding model")]]/input`)).click();
    await browser.keys([Key.Ctrl, "a"]);
    await type("multilingual-e5-small-q8");
    await (await find(".settings button", "Save ai chat")).click();
    const dl = await find(".settings .embedder button", "Download");
    await dl.scrollIntoView({ block: "center" });
    await shot("builtin-embedder");
  }

  if (want("capture-datetree")) { // #1276: the Date tree box on a capture template
    await (await find(".settings .chips button", "Capture templates")).click();
    await (await find(".settings button", "Add template")).click();
    const box = await browser.$(`.settings input[aria-label="Template date tree"]`);
    await box.click();
    await box.scrollIntoView({ block: "center" });
    await shot("capture-datetree");
  }

  if (want("long-session")) { // #970: the demo clock has run 2h 20m, past a 2 h limit; last, as it tints the chip
    await (await find(".settings .chips button", "Time")).click();
    await (await browser.$(`//div[contains(@class, "settings")]//label[span[contains(., "Ask if still working after")]]/input`)).click();
    await browser.keys([Key.Ctrl, "a"]);
    await type("2");
    await (await find(".settings button", "Save time")).click();
    await find(".status .msg", "Settings saved");
    await browser.keys([Key.Ctrl, "4"]);
    await browser.$(".clockchip.long").waitForDisplayed();
    await shot("long-session");
  }
}

// GIFs: each frame is a screenshot shown for a fixed time, so a clip doesn't depend on how fast
// the machine took it; ffmpeg turns the list into an 800 px wide GIF.
let frames: string[] = [], frameDir = "";

/** A frame shown for HOLD ms, taken WAIT ms after the last action. */
async function frame(hold = 120, wait = 100) {
  await pause(wait);
  const f = join(frameDir, `${String(frames.length / 2).padStart(4, "0")}.png`);
  await browser.saveScreenshot(f);
  frames.push(`file '${f}'`, `duration ${hold / 1000}`);
}

/** Type S as key presses, with a frame every EVERY of them. */
async function typed(s: string, every = 2) {
  for (let i = 0; i < s.length; i++) {
    await browser.keys(s[i]);
    if (i % every === every - 1 || i === s.length - 1) await frame(90, 0);
  }
}

/** Run FN, recording the frames it takes, and save them as NAME.gif. */
async function clip(name: string, fn: () => Promise<void>) {
  frameDir = mkdtempSync(join(tmpdir(), `margin-gif-${name}-`));
  frames = [];
  try {
    await fn();
    await frame(2500, 600); // the end, held before the loop restarts
    const n = frames.length / 2;
    frames.push(frames.at(-2)!); // the concat demuxer drops the last file's duration unless it's listed again
    writeFileSync(join(frameDir, "list.txt"), frames.join("\n") + "\n");
    const r = spawnSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", join(frameDir, "list.txt"),
      "-vf", "scale=800:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
      "-fps_mode", "vfr", "-loop", "0", join(gifOut, `${name}.gif`)], { stdio: "inherit" });
    if (r.status !== 0) throw new Error(`ffmpeg failed on ${name}.gif${r.error ? `: ${r.error.message}` : ""}`);
    console.log(`saved ${name}.gif (${n} frames)`);
  } finally {
    rmSync(frameDir, { recursive: true, force: true });
  }
}

/** Click the Today row titled TITLE. */
const row = async (title: string) => { await (await find(".agenda .row .title", title)).click(); await frame(500, 300); };
/** Click the Time view button labelled LABEL. */
const button = async (label: string) => { await (await find(".time .buttons button", label)).click(); };

const clips: Record<string, () => Promise<void>> = {
  capture: async () => {
    await frame(900);
    await picker([Key.Ctrl, "k"], "Run a command");
    await frame(300);
    await typed("new task");
    await frame(600);
    await browser.keys(Key.Enter);
    await browser.$(".dialog input.title").waitForDisplayed();
    await frame(300);
    await typed("Call the venue about the offsite", 3);
    await browser.$(".dialog #sched").click();
    await typed("today");
    await frame(800);
    await browser.keys(Key.Enter);
    await find(".agenda .row .title", "Call the venue about the offsite");
  },
  today: async () => {
    await frame(1200);
    await row("Fix the crash when a photo upload is cancelled");
    await browser.keys("+"); // priority up
    await frame(900, 600);
    await row("Review the release checklist");
    await browser.keys("x"); // done
    await frame(900, 600);
    await row("Book a dentist appointment");
    await browser.keys(">"); // a day later
    await frame(900, 600);
    await row("Write the partner onboarding guide");
    await browser.keys("s");
    await find(".picker label span", "Schedule for");
    await frame(400);
    await browser.keys([Key.Ctrl, "a"]);
    await typed("+3d");
    await frame(600);
    await browser.keys(Key.Enter);
  },
  time: async () => {
    await browser.keys([Key.Ctrl, "4"]);
    await browser.$(".time h1").waitForDisplayed();
    await frame(1500, 600);
    await button("Pause");
    await find(".time .status small", "On a break");
    await frame(1200, 300);
    await button("Resume");
    await find(".time .status small", "Tracking since");
    await frame(1000, 300);
    await button("Switch project");
    await find(".picker label span", "What did you do on");
    await frame(900, 300);
    await browser.keys(Key.Enter); // keep the task as the note
    await find(".picker label span", "Switch to project");
    await frame(400, 300);
    await typed("orch");
    await frame(600);
    await browser.keys(Key.Enter);
    await find(".time .status h2", "Orchard");
  },
  links: async () => {
    await frame(600);
    await picker([Key.Ctrl, "p"], "Open a note");
    await typed("offline");
    await frame(500, 300);
    await browser.keys(Key.Enter);
    await opened("sync-design.org");
    await browser.keys(Key.Escape);
    await frame(1000, 400);
    await browser.keys(" "); await type("nb"); // notes linking here
    await find(".links h3", "Linked from");
    await frame(1200, 400);
    await browser.keys(" "); await type("ng"); // the local graph
    await find(".links h3", "Graph");
    await frame(1500, 800);
    await type("/ADR");
    await frame(400);
    await browser.keys(Key.Enter);
    await frame(700, 300);
    await browser.keys(Key.Enter); // follow the link under the cursor
    await opened("adr.org");
    await frame(1500, 800);
  },
  vim: async () => {
    await picker([Key.Ctrl, "p"], "Open a note");
    await type("Orchard platform");
    await pause(300);
    await browser.keys(Key.Enter);
    await opened("orchard.org");
    await browser.keys(Key.Escape);
    await browser.keys(" "); await type("nb"); // the links clip's panels off again
    await browser.keys(" "); await type("ng");
    await type("gg");
    await frame(900, 600);
    await type("/200");
    await frame(400);
    await browser.keys(Key.Enter);
    await frame(600, 300);
    await type("ciw");
    await frame(500, 300);
    await typed("150");
    await browser.keys(Key.Escape);
    await frame(700, 300);
    await type("o");
    await frame(300, 200);
    await typed("- [ ] Load test at twice the partner traffic", 4);
    await browser.keys(Key.Escape);
    await frame(700, 300);
    await type("dd");
    await frame(700, 300);
    await type("u");
    await frame(700, 300);
    await type(":w");
    await frame(500);
    await browser.keys(Key.Enter);
  },
};

async function gifs() {
  for (const name of GIFS) {
    await browser.keys([Key.Ctrl, "1"]); // every clip starts on Today
    await find(".agenda h1", "Today");
    await pause(800);
    if (want(name)) await clip(name, clips[name]);
  }
}

// Mid-afternoon in the screenshots whenever this runs: the UTC offset that makes it about 15:00
// (Node and the app both follow TZ).
const off = ((15 - new Date().getUTCHours() + 36) % 24) - 12;
process.env.TZ = `Etc/GMT${off > 0 ? "-" : "+"}${Math.abs(off)}`;
for (const d of [out, gifOut]) mkdirSync(d, { recursive: true });
let failed = false;
try {
  // Dark is the app's default look; GTK_THEME keeps WebKit from reporting a light preference.
  await session("Adwaita:dark", pngs);
  if (!only || GIFS.some(want)) await session("Adwaita", gifs); // the GIFs in light, on fresh data
} catch (e) {
  console.error(e);
  failed = true;
}
process.exit(failed ? 1 : 0);
