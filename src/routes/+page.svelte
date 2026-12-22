<script lang="ts">
  import "$lib/theme.css";
  import { applyLayout, applyLook, applyTheme, layoutForLook, nextTheme, setUserLook } from "$lib/theme";
  import { onMount, tick, untrack } from "svelte";
  import { Channel, invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { Update } from "@tauri-apps/plugin-updater";
  import { relaunch } from "@tauri-apps/plugin-process";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { EditorView } from "@codemirror/view";
  import type { ChangeSet, ChangeSpec, EditorState } from "@codemirror/state";
  import * as ed from "$lib/editor";
  import { linkFor, asUrl, asWebUrl } from "$lib/weblink";
  import { silentAnswers, prefillAnswers, prefillTemplate, prefillVars, type Prefill } from "$lib/deepcapture";
  import { babelJob, resultsAt, cacheKey, resultsChange, inlineResult, resultsMode, resultsDrawer, resultsWrap, evalMode, resultsTable, tableOutput, resultsStatus, blockArgs, noteArgs, jobArgs, wrapCode, varsFor, valueCode, tangleFiles, runOrder, fileTarget, resultsFile, withFile, postJob } from "$lib/babel";
  import { svgs } from "$lib/diagram";
  import { accepted, changeLabel, hitKey, type Hit as ReplaceHit } from "$lib/replace";
  import { affectsBibKeywords, bibKeywords, citeText, type BibEntry } from "$lib/cite";
  import { bareTitle, bracketRetitle, expandLink, findTarget, fuzzyTarget, hereLink, linkAbbrevs, linkHeadings, linkTarget, peekBuffer, peekTarget, retitlePlan, splitTarget } from "$lib/links";
  import { carryEntry, extractOpen } from "$lib/carryover";
  import { doneLog } from "$lib/donelog";
  import { type Goal, type HabitRow, type LedgerWeek, type LedgerYear, type ProjectHours, type ReviewKind, findReviewFile, goalWhen, monthBody, putReview, reviewBody, reviewEntry, reviewName, reviewRange, weekExtremes, yearBody, yearCount, yearLedgerLines } from "$lib/review";
  import { weekStartOf } from "$lib/week";
  import { calibrate, estimates, pct } from "$lib/estimates";
  import { fmtEffort } from "$lib/effort";
  import { candidates, gapLabel, stampFor, type Gap } from "$lib/dayplan";
  import { buildTimeline, timelineMarkdown, type Entry as TimelineEntry } from "$lib/timeline";
  import { clockBlocks } from "$lib/clocktable";
  import { resumeOffer, type Clock } from "$lib/interrupt";
  import { pickStale } from "$lib/stale";
  import { visibleCmds } from "$lib/areas";
  import marginTypes from "$lib/margin.d.ts?raw";
  import { applyBinds, mergeCmds, session, toJs, type Host } from "$lib/commands";
  import { loadPackages } from "$lib/packages/index";
  import { lineDiff } from "$lib/linediff";
  import { ago, changed, findNote, altTab, findTab, folderName, journalNeighbour, mergeChanged, noteFolders, onThisDay, onlyEchoes, resolvePath, weekJournals } from "$lib/paths";
  import Picker, { type PickOpts } from "$lib/Picker.svelte";
  import Menu, { type MenuNode } from "$lib/Menu.svelte";
  import Agenda, { type AgendaApi, type AgendaItem } from "$lib/Agenda.svelte";
  import { byFile, markKey, orderForEdit, outermost, tagChange, type TagChange } from "$lib/bulk";
  import { bulkTargets } from "$lib/board";
  import Time, { hm, type Session, type Suggestion, type TimeApi } from "$lib/Time.svelte";
  import TaskDialog from "$lib/TaskDialog.svelte";
  import TableDialog from "$lib/TableDialog.svelte";
  import FormulaDialog from "$lib/FormulaDialog.svelte";
  import Drill from "$lib/Drill.svelte";
  import Metrics from "$lib/Metrics.svelte";
  import WhatsNew from "$lib/WhatsNew.svelte";
  import Rhythm from "$lib/Rhythm.svelte";
  import Activity from "$lib/Activity.svelte";
  import { capNew, decks as drillDecks, due as drillDue, forecast as drillForecast, forecastLine, bury as drillBury, grade as drillGrade, propValue as drillProps, shift as drillShift, type Card } from "$lib/drill";
  import Projects from "$lib/Projects.svelte";
  import Ledger from "$lib/Ledger.svelte";
  import Habits from "$lib/Habits.svelte";
  import MonthCalendar from "$lib/MonthCalendar.svelte";
  import Settings from "$lib/Settings.svelte";
  import Graph, { type NoteGraph } from "$lib/Graph.svelte";
  import Outline from "$lib/Outline.svelte";
  import { buildOutline, headingAt, type OutlineItem } from "$lib/outline";
  import { chatContext, mergeSources, type ToolEvent } from "$lib/chatctx";
  import { bugReportUrl, isError, osName } from "$lib/bugreport";
  import { notesBody, notesTitle, notesToShow, type Notes } from "$lib/whatsnew";
  import { feedsBlocked, feedsDue } from "$lib/feeds";
  import { dayTime, focusLeft, naive, overLong, parseWhen, worked, type WeekDay } from "$lib/clock";
  import { shutdownKeys, shutdownTasks, summarise, type ShutdownAction } from "$lib/shutdown";
  import { stuckMenu, cancelKeyword, type StuckAction } from "$lib/pushed";
  import { entryKeys, inboxKeys, summariseInbox, type InboxAction, type InboxCounts } from "$lib/inbox";
  import { morningKeys, planCandidates, planSummary, type MorningAction } from "$lib/morning";
  import { parseSession, type Entry, type Session as TabSession } from "$lib/session";
  import { dropWorkspace, parseWorkspaces, putWorkspace, renameInWorkspaces, workspaceName, type Workspaces } from "$lib/workspaces";
  import { parseFolds, putFolds } from "$lib/folds";
  import { nextZoom, parseZoom, wheelZoom } from "$lib/zoom";
  import { bufferPos, countSummary, formatCountSummary, lineCol, parseWordGoal, selectionWords, wordCount, wordsLabel } from "$lib/words";
  import { pushCapped, serial, stale } from "$lib/undo";
  import { MENUS } from "$lib/menubar";
  import { windowTitle } from "$lib/wintitle";
  import { orderNotes, parsePins, togglePin } from "$lib/pins";
  import * as nav from "$lib/navhistory";
  import { birthdayPerson, byLastContact, lastLine, peopleFrom, personName, personRows, type LastContact } from "$lib/people";
  import { waitingRows, type Waiting } from "$lib/waiting";
  import { failing, linkLabel, pool, rewrite, type LinkStatus, type WebLink } from "$lib/linkcheck";
  import { addBookmark, bookmarkAt, mergeBookmarks, moveBookmarks, parseBookmarks, removeBookmark, resolveBookmark, retitleBookmarks, type Bookmark } from "$lib/bookmarks";
  import Chat, { type ChatMsg, type Source } from "$lib/Chat.svelte";
  import { pushRecent, sortByRecent, parseRecents } from "$lib/recents";
  import { cryptKey, findCryptTab, isCryptKey, remapLine, saveRoute } from "$lib/crypttabs";

  type View = "agenda" | "todo" | "time" | "projects" | "ledger" | "habits" | "calendar" | "settings";
  /** SAVED: the text last read from / written to disk, to tell our own writes from outside changes.
   *  REPORT: how to regenerate a report tab when the data changes. CRYPT: a decrypted heading's tab (#1154): its
   *  note, the heading's line and the plaintext it last held, so :w re-locks only that block. */
  type Tab = {
    key: string; title: string; kind: "file" | "report" | View; path?: string; state?: EditorState; dirty: boolean;
    saved?: string; report?: { kind: string; dateInput?: string | null; byTag?: boolean }; conflict?: boolean; missing?: boolean; query?: string;
    crypt?: { path: string; line: number; plain: string };
  };
  type NoteNode = { id: string; title: string; path: string; line: number };
  type Hit = { path: string; title: string; line: number; text: string };
  type Mention = Hit & { col: number; len: number };
  type Target = { path: string; line: number | null; label: string; title: string };
  type Parts = { level: number; keyword: string | null; priority: string | null; title: string; tags: string[] };
  type Loc = { path: string; line: number };
  /** A command: shown in the palette, bound to KEYS, placed in the Space menu at LEADER.
   *  CTX limits keys to the editor ("editor") or vim normal mode ("normal"). RUN returning false passes the key on. */
  type Cmd = { label: string; keys?: string[]; leader?: string; ctx?: "editor" | "normal"; run: () => unknown };

  let cfg = $state<any>(null);
  $effect(() => ed.setSpellcheck(!!cfg?.config.spellcheck));
  $effect(() => ed.setVimInit(cfg?.config.vim_init ?? ""));
  // Citation chips, completion and peek (#1335): re-read the bibliography when its setting changes, a note opens or an edit
  // touches its `#+BIBLIOGRAPHY:` lines (#1358, bumps bibRev), not per keystroke. Stale replies are dropped.
  let bibRev = $state(0), bibSeq = 0, bibSent = ""; // BIBSENT: the keyword text last sent, so no-op delimiter edits skip the refresh (#1489)
  $effect(() => {
    void cfg?.config.bibliography_file, bibRev;
    const path = tab?.kind === "file" ? tab.path : undefined, n = ++bibSeq;
    const text = path ? untrack(() => (view ? bibKeywords(view.state.doc.iterLines()) : "")) : "";
    bibSent = text;
    const set = (e: BibEntry[]) => n === bibSeq && ed.setBibliography(e);
    call<BibEntry[]>("bib_entries", { path, text }).then(set, () => set([]));
  });
  let tabs = $state<Tab[]>([]);
  let cur = $state(-1);
  let editorEl = $state<HTMLDivElement>();
  let dropCue = $state<{ title: string; style: string } | null>(null);
  /** The focused pane's editor; with a split (#874) VIEW2 is the other pane's and KEY2 its tab (null: no split).
   *  SIDE: the focused pane, 0 left (`editorEl`) or 1 right (`splitEl`); `focusPane` swaps view/view2 and cur/key2. */
  let view: EditorView;
  let view2: EditorView | undefined;
  let key2 = $state<string | null>(null);
  let side = $state(0);
  let splitEl = $state<HTMLDivElement>();
  /** The tab shown before the current one: Split view's default pick. */
  let prevKey = "";
  let picker = $state<Picker>();
  let menu = $state<Menu>();
  let taskDialog = $state<TaskDialog>();
  let tableDialog = $state<TableDialog>();
  let formulaDialog = $state<FormulaDialog>();
  let drill = $state<Drill>();
  let metrics = $state<Metrics>();
  let whatsNewDlg = $state<WhatsNew>();
  let rhythm = $state<Rhythm>();
  let activity = $state<Activity>();
  let mode = $state("normal");
  let words = $state("");
  /** Cursor as "L12:C4", shown in the emacs layout's mode-line (#1448). */
  let pos = $state(""), scrollPos = $state("");
  /** Title of the heading the editor is narrowed to (Space v n), or "". */
  let narrowed = $state("");
  let wordsDone = $state(false);
  let docWords = 0, docWordsRange = "", docGoal = 0;
  let message = $state("");
  let tc = $state<any>({});
  let backlinks = $state.raw<Hit[]>([]);
  let showBacklinks = $state(false);
  let mentions = $state.raw<Mention[]>([]);
  let graph = $state.raw<NoteGraph | null>(null);
  let showGraph = $state(false);
  let showChat = $state(false);
  /** The link peek panel (#849): what the link at the cursor of tab KEY shows, read-only. */
  let peek = $state.raw<{ key: string; path: string; line: number; text: string } | null>(null);
  let chat = $state<Chat>();
  let reload = $state(0);
  const stored = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
  const store = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch {} };
  let motion = $state(false); // view-change motion, on after the first load
  let topbar = $state(stored("sidebar", "1") === "1"); // key kept from the old sidebar toggle
  /** Zen mode (#848): hides the top bar and status bar; never persisted and leaves `topbar` alone. */
  let zen = $state(false);
  let recent = $state<string[]>(JSON.parse(stored("recent", "[]")));
  /** Pinned notes (this machine only), shown first in Ctrl+P in pin order; not capped, not reordered on open. */
  let pinned = $state<string[]>(parsePins(stored("pinned", "[]")));
  const savePinned = (p: string[]) => store("pinned", JSON.stringify((pinned = p)));
  /** Named positions (#672), this machine only; kept when their note is gone (shown dimmed). */
  let bookmarks = $state<Bookmark[]>(parseBookmarks(stored("bookmarks", "[]")));
  const saveBookmarks = (b: Bookmark[]) => store("bookmarks", JSON.stringify((bookmarks = b)));

  const tab = $derived(tabs[cur]);
  /** What the left pane shows: the other pane's tab while the right one is focused. */
  const leftTab = $derived(side ? tabs.find((t) => t.key === key2) : tab);
  // Window title follows the active tab (#589); IPC only when it changed, and a missing capability never breaks the page.
  let lastTitle = "";
  $effect(() => {
    const t = windowTitle(tab);
    document.title = t;
    if (t === lastTitle) return;
    lastTitle = t;
    try { getCurrentWindow().setTitle(t).catch(() => {}); } catch {}
  });
  // `zen_fullscreen` (#870): zen also makes the window fullscreen; IPC only when that changes, so a fullscreen of the user's own is left alone.
  let zenFull = false;
  $effect(() => {
    const fs = zen && !!cfg?.config.zen_fullscreen;
    if (fs === zenFull) return;
    zenFull = fs;
    try { getCurrentWindow().setFullscreen(fs).catch(() => {}); } catch {}
  });
  // `theme` (#1089): light/dark override of the OS, applied on load and on every settings change.
  $effect(() => {
    const t = cfg?.config.theme;
    applyTheme(t);
    // window frame (#1092): light/dark forces it, anything else hands it back to the OS
    try { getCurrentWindow().setTheme(t === "light" || t === "dark" ? t : null).catch(() => {}); } catch {}
  });
  /** Bumped by "looks-changed", so an edited user look file is read again. */
  let looksRev = $state(0);
  $effect(() => {
    const l = cfg?.config.look;
    void looksRev;
    applyLook(l);
    // A user look (<config>/looks/<name>.css) layers its CSS on top; built-ins and missing files leave none.
    if (!l) return setUserLook(null);
    invoke<string | null>("read_look", { name: l }).then((css) => cfg?.config.look === l && setUserLook(css), () => setUserLook(null)).then(checkDrawer);
  });
  $effect(() => applyLayout(cfg?.config.layout));
  const isText = (t?: Tab) => t?.kind === "file" || t?.kind === "report";
  const call = <T = any,>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);
  const pick = (o: PickOpts) => picker!.open(o);
  const ask = (prompt: string, initial = "", hint?: string) => pick({ prompt, initial, hint }) as Promise<string | null>;
  /** A path, completed from the disk as you type (#1683): Enter on a folder opens it, on a file (or Ctrl+Enter on
   *  the typed text) returns it. DIRS lists folders only. */
  async function askPath(prompt: string, hint: string, dirs = false): Promise<string | null> {
    for (let at = ""; ;) {
      const v: string | { into: string } | null = await pick({
        prompt, hint, initial: at, caret: true, allowCustom: true,
        source: async (prefix) => (await call<string[]>("path_complete", { prefix, dirsOnly: dirs })).map((p) => ({ label: p, value: /[\\/]$/.test(p) ? { into: p } : p })),
      });
      if (typeof v !== "object" || !v) return v;
      at = v.into;
    }
  }
  const sep = () => (cfg.notes.includes("\\") ? "\\" : "/");
  const join = (a: string, b: string) => a.replace(/[\\/]$/, "") + sep() + b;
  const base = (p: string) => p.split(/[\\/]/).pop()!;
  const rel = (p: string) => (p.startsWith(cfg.notes) ? p.slice(cfg.notes.length + 1) : p);
  const niceName = (p: string) => base(p).replace(/\.org(_archive)?$/, "").replace(/^\d{14}-/, "").replace(/_/g, " ");
  const pad = (n: number) => String(n).padStart(2, "0");
  const kw = () => ({ todo: cfg.config.todo_keywords as string[], done: cfg.config.done_keywords as string[] });
  /** UI zoom, owned here (not Tauri's hotkey script) so it survives restarts. */
  let zoom = parseZoom(stored("zoom", "1"));
  function zoomBy(dir: "in" | "out" | "reset") {
    zoom = nextZoom(zoom, dir);
    store("zoom", String(zoom));
    getCurrentWebview().setZoom(zoom).catch((e) => flash(`⚠ ${e}`));
  }
  const resetZoom = () => zoomBy("reset");
  /** Ctrl/Cmd + = / + / - / 0 by e.key (layouts differ on Shift), ahead of onKey so it works with a picker or dialog open. */
  function onZoomKey(e: KeyboardEvent) {
    const dir = !(e.ctrlKey || e.metaKey) || e.altKey ? null : e.key === "=" || e.key === "+" ? "in" : e.key === "-" ? "out" : e.key === "0" ? "reset" : null;
    if (!dir) return;
    e.preventDefault();
    e.stopPropagation();
    zoomBy(dir);
  }
  let wheelAcc = 0;
  function onZoomWheel(e: WheelEvent) {
    if (!e.ctrlKey || !e.deltaY) return;
    e.preventDefault();
    const [acc, dir] = wheelZoom(wheelAcc, e.deltaY);
    wheelAcc = acc;
    if (dir) zoomBy(dir);
  }
  const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

  let msgTimer: ReturnType<typeof setTimeout>;
  function flash(m: string) {
    message = m;
    if (isError(m)) lastError = m;
    clearTimeout(msgTimer);
    msgTimer = setTimeout(() => (message = ""), 6000);
  }

  /** The last ⚠ message shown in the message line, for "Report a bug". */
  let lastError = "";
  /** Run an action, surfacing errors in the message line. */
  function act(f: () => unknown) {
    Promise.resolve().then(f).catch((e) => flash(`⚠ ${e}`));
  }
  /** True while a pane-changing ex command (:sp :new :only :close) runs: the prompt closing refocuses the editor, and its focusin must not swap the panes back (#1028). */
  let exBusy = false;
  /** Like `act`, with `exBusy` set synchronously (before the prompt's focusin) and cleared once the command settles. */
  function exAct(f: () => unknown) {
    exBusy = true;
    act(async () => { try { await f(); } finally { exBusy = false; } });
  }
  const focusIn = (n: 0 | 1) => act(() => exBusy || focusPane(n, false));

  // ---------------------------------------------------------------- tabs & files

  /** The editor showing T, in either pane, if any. */
  const viewOf = (t: Tab) => (!isText(t) ? undefined : t === tabs[cur] ? view : key2 != null && t.key === key2 ? view2 : undefined);
  const stateOf = (t: Tab) => viewOf(t)?.state ?? t.state!;
  const fileTab = (path: string) => tabs.find((t) => t.kind === "file" && t.path === path);

  /** Status-bar word count of S. Typing and selecting recount 200 ms after the last change (from the then-current state);
   *  NOW (tab or state swap) and the first count of a tab are at once. The whole note is only recounted when its text changed. */
  let wordsTimer: ReturnType<typeof setTimeout> | undefined, wordsKey: string | undefined;
  function countWords(s: EditorState, docChanged = true, now = false) {
    if (view && s !== view.state) return; // the unfocused pane
    pos = lineCol(s.doc, s.selection.main.head);
    const key = tabs[cur]?.key;
    if (now || key !== wordsKey) { wordsKey = key; clearTimeout(wordsTimer); wordsTimer = undefined; recount(s, docChanged); }
    else if (docChanged || s.selection.ranges.some((r) => !r.empty)) { clearTimeout(wordsTimer); wordsTimer = setTimeout(() => { wordsTimer = undefined; if (view && tabs[cur]?.key === wordsKey) recount(view.state, true); }, 200); }
    else if (!wordsTimer) recount(s, false);
    narrowed = ed.narrowedTo(s);
    syncOutline(s, docChanged);
  }
  function recount(s: EditorState, docChanged: boolean) {
    const t = tabs[cur], org = !t?.path || /\.org(_archive)?$/.test(t.path);
    const nr = ed.narrowedRange(s), rk = nr ? `${nr.from}-${nr.to}` : "";
    if (docChanged || rk !== docWordsRange) {
      docWordsRange = rk;
      const all = s.doc.toString();
      docWords = wordCount(nr ? s.sliceDoc(nr.from, nr.to) : all, org);
      docGoal = !org || nr ? 0 : parseWordGoal(all) || (t?.path && cfg && t.path.includes(sep() + cfg.config.daily_dir + sep()) ? +cfg.config.journal_word_goal || 0 : 0);
    }
    words = wordsLabel(docWords, selectionWords(s, org), nr ? "heading" : "", docGoal);
    wordsDone = docGoal > 0 && docWords >= docGoal;
  }

  /** Outline panel (#915): headings of the focused note, rebuilt 200 ms after an edit (at once for another tab); the cursor only moves the highlight. */
  let showOutline = $state(stored("outline", "0") === "1" && !matchMedia("(max-width: 999px)").matches); // never a drawer over the note at start
  let outline = $state.raw<OutlineItem[]>([]);
  let outlineCursor = $state(-1);
  let outlineKey: string | undefined;
  let outlineTimer: ReturnType<typeof setTimeout> | undefined;
  const outlineActive = $derived(outline[headingAt(outline, outlineCursor)]?.line ?? -1);
  function syncOutline(s: EditorState, docChanged = true) {
    if (!showOutline) return;
    outlineCursor = s.doc.lineAt(s.selection.main.head).number - 1;
    const key = tabs[cur]?.key, build = () => (outline = buildOutline(s.doc.toString(), kw().todo ?? [], kw().done ?? []));
    clearTimeout(outlineTimer);
    if (key !== outlineKey) { outlineKey = key; build(); } else if (docChanged) outlineTimer = setTimeout(build, 200);
  }
  function toggleOutline() {
    store("outline", (showOutline = !showOutline) ? "1" : "0");
    outlineKey = undefined;
    if (showOutline && isText(tab)) syncOutline(view.state);
  }

  /** STARTUP: a first open, so the note's saved folds (#1236), else its `#+STARTUP:` ones; FOLDKEYS: folds carried over from the tab's old state. */
  function newState(key: string, text: string, path?: string, readOnly = false, startup = false, foldKeys?: string[]) {
    return ed.createState(text, {
      org: !path || /\.org(_archive)?$/.test(path),
      readOnly,
      startup,
      folds: foldKeys ?? (startup && path ? folds[path] : undefined),
      ...kw(),
      tagColors: cfg.config.tag_colors,
      path,
      onUpdate: countWords,
      onScroll: (v) => { if (v === view) scrollPos = bufferPos(v.scrollDOM.scrollTop, v.scrollDOM.clientHeight, v.scrollDOM.scrollHeight); },
      onChange: (u) => {
        const t = tabs.find((x) => x.key === key);
        if (t?.kind === "file") remapCrypt(t.path, u); // synced edits move its headings too
        if (t && t === tab) {
          let hit = false;
          u.changes.iterChangedRanges((fa, ta, fb, tb) => { hit ||= touchesBibKeyword(u.startState.doc, fa, ta) || touchesBibKeyword(u.state.doc, fb, tb); });
          if (hit && bibKeywords(u.state.doc.iterLines()) !== bibSent) bibRev++;
        }
        if (syncing) return;
        if (t?.crypt) t.dirty = true; // a decrypted tab only saves on :w (cryptSave)
        if (t?.kind !== "file") return;
        t.dirty = true;
        // Notes save themselves shortly after you stop typing, so tasks and links update live.
        // Config and the raw time log only save on :w / tab switch, since half-typed edits there break things.
        if (t.path!.startsWith(cfg.notes) && /\.org(_archive)?$/.test(t.path!)) {
          clearTimeout(saveTimers.get(key));
          saveTimers.set(key, setTimeout(() => act(() => saveTab(tabs.find((x) => x.key === key))), 700));
        }
      },
    });
  }

  /** Whether a line of DOC in FROM..TO is a `#+BIBLIOGRAPHY:` line or block delimiter (#1358, #1486). */
  function touchesBibKeyword(doc: EditorState["doc"], from: number, to: number) {
    for (let n = doc.lineAt(from).number, last = doc.lineAt(to).number; n <= last; n++) if (affectsBibKeywords(doc.line(n).text)) return true;
    return false;
  }

  /** Keep the decrypted tabs of note PATH on their heading's line as the note changes by U (#1172). */
  function remapCrypt(path: string | undefined, u: { changes: ChangeSet; startState: EditorState; state: EditorState }) {
    for (const { crypt: c } of tabs) if (c && c.path === path) c.line = remapLine(c.line, u.startState.doc, u.changes, u.state.doc);
  }
  /** Tab T's state (shown in no view) with CHANGES applied. */
  function updateOff(t: Tab, changes: ChangeSpec) {
    const tr = stateOf(t).update({ changes });
    remapCrypt(t.path, tr);
    return tr.state;
  }

  async function show(i: number) {
    if (key2 != null && tabs[i]) {
      if (isNarrow()) { // the right pane is hidden: its tab opens as a normal one, even before the effect below ran (#892)
        if (side) await focusPane(0, false);
        if (tabs[i].key === key2) closeSplit();
      }
      if (tabs[i].key === key2) return focusPane(side ^ 1); // never the same note in both panes (#874)
      if (side && !isText(tabs[i])) await focusPane(0); // views only show on the left
    }
    const old = tabs[cur];
    if (old && isText(old)) {
      old.state = view.state;
      await saveTab(old);
    }
    if (old && old !== tabs[i]) prevKey = old.key;
    cur = i;
    const t = tabs[i];
    if (motion) tick().then(() => replay(isText(t) ? (side ? splitEl : editorEl) : document.querySelector(`.pane > .view[data-key="${CSS.escape(t?.key ?? "")}"]`)));
    if (t?.state) {
      view.setState(t.state);
      ed.vimClearJumps();
      watchMode(view);
      mode = "normal";
      countWords(view.state, true, true);
      await tick();
      view.focus();
    }
    refreshBacklinks();
  }

  /** Mirror V's vim mode into the status bar while it is the focused pane (registered once per view). */
  const watchMode = (v: EditorView) => ed.onModeChange(v, (m) => v === view && (mode = m));

  /** Make pane P (0 left, 1 right) the focused one: `view`, `cur` and the status bar follow it. */
  async function focusPane(p: number, focus = true) {
    if (key2 == null || p === side) return;
    const k = tabs[cur]?.key ?? null;
    [view, view2] = [view2!, view];
    cur = tabs.findIndex((t) => t.key === key2);
    key2 = k;
    side = p;
    watchMode(view);
    mode = ed.vimMode(view);
    if (isText(tab)) countWords(view.state, true, true);
    refreshBacklinks();
    if (focus && isText(tab)) { await tick(); view.focus(); }
  }

  /** Split view (#874): open a picked note (the previous tab first) in the right pane; the focused pane's own note just stays. */
  async function openSplit() {
    const { sorted, titles } = await noteItems();
    const prev = tabs.find((t) => t.key === prevKey && t.kind === "file")?.path;
    const shown = [tab?.path, tabs.find((t) => t.key === key2)?.path]; // never the same note in both panes
    const ps = [...new Set([...(prev ? [prev] : []), ...sorted])].filter((p) => !shown.includes(p));
    const path = await pick({ prompt: "Open beside this note", items: ps.map((p) => ({ label: titles.get(p) ?? niceName(p), detail: rel(p), value: p as unknown })) });
    if (typeof path === "string") await beside(path);
  }

  /** Open PATH in the right pane, or as a tab when the window is too narrow for a split. */
  async function beside(path: string) {
    if (!isNarrow()) return showSplit(path);
    flash("Window too narrow for a split: opened as a tab");
    await openFile(path);
  }

  /** `:sp` / `:vs [NAME]`: the note NAME matches (as `:e`) beside this one; no NAME, the picker. */
  async function splitNote(name: string) {
    if (!name) return openSplit();
    const [files, titles] = await Promise.all([call<string[]>("list_files"), call<Record<string, string>>("note_titles")]);
    const f = findNote(name, files, new Map(Object.entries(titles)), cfg.notes);
    if (!f) return flash(`No note matches “${name}”`);
    if ([tab?.path, tabs.find((t) => t.key === key2)?.path].includes(f)) return flash(`${niceName(f)} is already shown`); // never the same note in both panes
    await beside(f);
  }

  /** `:r NAME`: the text of the note NAME matches (as `:e`), from its open tab if it has one. */
  async function readNote(name: string): Promise<string | null> {
    const [files, titles] = await Promise.all([call<string[]>("list_files"), call<Record<string, string>>("note_titles")]);
    const f = findNote(name, files, new Map(Object.entries(titles)), cfg.notes);
    if (!f) return void flash(`No note matches “${name}”`), null;
    return textOf(f);
  }

  /** `:new [TITLE]`: create a note (asking for TITLE when there is none) and open it beside this one, in insert mode. */
  async function newSplit(title: string) {
    title ||= (await ask("New note title"))?.trim() ?? "";
    if (!title) return;
    const n: NoteNode = await call("notes_new", { title });
    await beside(n.path);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    ed.insertMode(view);
  }

  /** `:close`: close the focused pane; the other pane's note stays shown. */
  async function closePane() {
    if (key2 == null || isNarrow()) return flash("Cannot close last window"); // narrow: the right pane is hidden
    // The ex prompt closing refocuses this pane; `exBusy` (see `exAct`) makes that focusin a no-op, and the swap
    // stays await-free as a second guard.
    focusPane(side ^ 1, false); // synchronous when not focusing
    await closeSplitSaved();
  }

  /** `:help`, Space ?: the tutorial note. */
  const openTutorial = async () => openFile((await call<[string, boolean]>("tutorial"))[0]);

  /** Show the note at PATH in the right pane (opening its tab if needed) and focus it unless FOCUS is false. */
  async function showSplit(path: string, focus = true) {
    await focusPane(0, false);
    let t = fileTab(path);
    if (!t) {
      const text: string = await call("read_file", { path });
      tabs.push((t = { key: path, title: niceName(path), kind: "file", path, dirty: false, saved: text, state: newState(path, text, path, false, true) }));
      t = tabs[tabs.length - 1]; // the reactive proxy
    }
    const old = tabs.find((x) => x.key === key2);
    if (old && view2) { old.state = view2.state; await saveTab(old); }
    if (!view2) view2 = new EditorView({ parent: splitEl!, state: t.state! });
    else view2.setState(t.state!);
    key2 = t.key;
    watchMode(view2);
    if (focus) await focusPane(1);
  }

  /** Window under the split breakpoint (1000px, as the links drawer): only the left pane shows; the right pane's tab stays open. */
  let narrow = $state(false);
  /** The live breakpoint, for decisions that can't wait for the `narrow` state to catch up (#892). */
  const isNarrow = () => matchMedia("(max-width: 999px)").matches;
  $effect(() => {
    const m = matchMedia("(max-width: 999px)"), f = () => ((narrow = m.matches), checkDrawer());
    f();
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  });
  $effect(() => { if (narrow && side) act(() => focusPane(0, false)); });
  /** Side panels sit left of the editor (`--layout-main: row-reverse`), so the narrow drawer opens from the left too. */
  let mainEl = $state<HTMLElement>();
  let drawerLeft = $state(false);
  const checkDrawer = () => void (drawerLeft = !!mainEl && getComputedStyle(mainEl).flexDirection === "row-reverse");
  $effect(() => { void [narrow, mainEl, cfg?.config.layout, cfg?.config.look]; tick().then(checkDrawer); });
  /** A resize recheck covers CSS changes that flip no `narrow`/config state (#1543). */
  $effect(() => { addEventListener("resize", checkDrawer); return () => removeEventListener("resize", checkDrawer); });

  /** Space w w: focus the other pane. */
  const swapPane = () => (isNarrow() ? undefined : focusPane(side ^ 1));

  /** Space w c: close the split, saving the right pane's note first. */
  async function closeSplitSaved() {
    const k = key2;
    closeSplit();
    if (isText(tab)) { await tick(); view.focus(); } // the closed pane held focus; without this the next `:` goes to the body
    await saveTab(tabs.find((x) => x.key === k));
  }

  /** Close the split: the focused pane's tab stays shown, in the left pane; the other pane's tab stays open. */
  function closeSplit() {
    if (key2 == null) return;
    const o = tabs.find((x) => x.key === key2);
    if (o && isText(o)) o.state = view2!.state;
    if (side) {
      const st = view.state;
      [view, view2] = [view2!, view];
      if (isText(tab)) view.setState(st);
      watchMode(view);
      mode = ed.vimMode(view);
      side = 0;
    }
    key2 = null;
  }

  /** The pane (0 left, 1 right) under window point AT. */
  const dropPane = (at: { x: number; y: number }) => (key2 != null && !isNarrow() && splitEl?.contains(document.elementFromPoint(at.x, at.y)) ? 1 : 0);

  /** Restart the view-enter animation on EL (it only replays on its own when display toggles, not note to note). */
  function replay(el?: Element | null) {
    if (!el) return;
    el.classList.remove("view-in");
    void (el as HTMLElement).offsetWidth;
    el.classList.add("view-in");
  }

  /** FORCE (from :w / Ctrl+S) also overwrites a file that changed on disk in a conflicting way, or recreates a deleted one.
   *  Saves of one tab run one at a time, so `saved` is what the disk should hold when each starts. */
  const saveQueue = ed.perKey();
  const saveTab = (t?: Tab, force = false) => {
    const r = t ? saveRoute(t, force) : "none";
    return r === "file" ? saveQueue(t!.key, () => writeTab(t!, force)) : r === "relock" ? cryptSave(t!) : Promise.resolve();
  };
  async function writeTab(t: Tab, force: boolean): Promise<void> {
    if (t.kind !== "file" || !(t.dirty || (t.missing && force)) || ((t.conflict || t.missing) && !force)) return;
    t.conflict = t.missing = false;
    clearTimeout(saveTimers.get(t.key));
    const text = stateOf(t).doc.toString();
    let warn: string;
    try {
      const w = () => call<string>("write_file", { path: t.path, text, expect: force ? undefined : t.saved });
      warn = await (t.path === cfg.config_path ? ownCfg(w) : w());
    } catch (e) {
      if (e !== "changed-on-disk") throw e;
      // Edited elsewhere since the last sync (the watcher hasn't caught up): merge or flag it, then save the result.
      const disk = ((await call("read_file", { path: t.path })) as string).replace(/\r\n?/g, "\n");
      if (disk !== t.saved) mergeFromDisk(t, disk);
      t.saved = disk;
      return writeTab(t, false);
    }
    t.saved = text;
    // Keystrokes typed while the write was in flight keep the tab dirty.
    if (stateOf(t).doc.toString() === text) t.dirty = false;
    if (t.path === cfg.log_path || t.path === cfg.projects_path) {
      const r: string = await call("tc_report", { kind: "doctor" });
      if (!r.includes("No issues")) flash("Saved — the time log or projects have problems, see Time → Check log");
    } else if (t.path === cfg.config_path) {
      cfg = await loadCfg();
      flash(warn ? `⚠ Settings reloaded. ${warn}` : "Settings reloaded.");
    }
    reload++;
    refreshBacklinks();
    refreshTc();
    init.emit("save", t.path);
  }

  async function saveAll() {
    for (const t of tabs) await saveTab(t);
  }

  /** Move the cursor to POS, widening a narrow that would hide it. */
  function jumpTo(pos: number) {
    const w = ed.revealEffects(view.state, pos);
    if (w.length) flash("Widened to show the target");
    view.dispatch({ selection: { anchor: pos }, effects: [...w, EditorView.scrollIntoView(pos, { y: "center" })] });
  }

  // Back/forward over jumps (links, headings, ...): in memory only.
  const navHist = nav.newHistory();
  let navigating = false;
  const navHere = (): nav.Pos | undefined => (tab?.kind === "file" && view ? { path: tab.path!, line: curLine0() } : undefined);
  /** Remember where a jump to PATH/LINE leaves from, unless it is a nearby move in the same note. */
  function navMark(path: string, line?: number) {
    const h = navHere();
    if (!navigating && h && (h.path !== path || (line != null && Math.abs(h.line - line) > 30))) nav.push(navHist, h);
  }
  async function navStep(dir: "back" | "forward") {
    for (;;) {
      const here = navHere() ?? { path: "", line: 0 };
      const p = nav[dir](navHist, here);
      if (!p) return flash(dir === "back" ? "Nothing to go back to" : "Nothing to go forward to");
      if (!tabs.some((t) => t.kind === "file" && t.path === p.path) && !(await call<boolean>("file_exists", { path: p.path }))) continue; // read_file gives "" for a missing note
      navigating = true;
      try { return await openFile(p.path, p.line); } catch { /* note gone: try the next */ } finally { navigating = false; }
    }
  }

  /** Files handed over on the command line (`margin note.org:12`); ones outside the notes dirs can't be loaded. */
  /** Files from the command line and margin:// links (`{id}` or a bad link's `{error}`, #1630). */
  async function openPaths(fs: { path: string; line: number | null; ok: boolean; id?: string; error?: string; capture?: Prefill }[]) {
    for (const f of fs) {
      if (f.error) flash(`⚠ ${f.error}`);
      else if (f.capture) await capture(false, f.capture);
      else if (f.id) await openId(f.id);
      else if (f.ok) await openFile(f.path, f.line ?? undefined).catch((e) => flash(`⚠ ${e}`));
      else flash(`${niceName(f.path)} is outside your notes folder`);
    }
  }

  async function openFile(path: string, line?: number) {
    navMark(path, line);
    let i = tabs.findIndex((t) => t.kind === "file" && t.path === path);
    const fresh = i < 0;
    if (fresh) {
      const text: string = await call("read_file", { path });
      tabs.push({ key: path, title: niceName(path), kind: "file", path, dirty: false, saved: text, state: newState(path, text, path, false, true) });
      i = tabs.length - 1;
    }
    await show(i);
    if (line != null) {
      const pos = view.state.doc.line(Math.min(line + 1, view.state.doc.lines)).from;
      jumpTo(pos);
    }
    if (fresh) init.emit("open", path); // like Emacs find-file-hook: when the note is loaded into a tab
    if (path.startsWith(cfg.notes) && path.endsWith(".org")) {
      recent = [path, ...recent.filter((p) => p !== path)].slice(0, 12);
      store("recent", JSON.stringify(recent));
    }
  }

  /** CRYPT (a decrypted heading) makes the tab editable; see cryptSave. */
  async function openReport(key: string, title: string, text: string, report?: Tab["report"], crypt?: Tab["crypt"]) {
    const state = newState(key, text, undefined, !crypt);
    let i = tabs.findIndex((t) => t.key === key);
    if (i < 0) {
      tabs.push({ key, title, kind: "report", dirty: false, state, report, crypt });
      i = tabs.length - 1;
    } else {
      Object.assign(tabs[i], { state, report, crypt, dirty: false });
      if (i === cur) cur = -1; // force the new state in
      else if (key === key2) view2!.setState(state);
    }
    await show(i);
  }

  /** A day for the Today tab to show (the month calendar's Enter); a new object each time, so the same day jumps again. */
  let agendaGoto = $state.raw<{ day: string } | null>(null);
  async function openView(kind: View) {
    let i = tabs.findIndex((t) => t.key === kind);
    if (i < 0) {
      tabs.push({ key: kind, title: { agenda: "Today", todo: "Tasks", time: "Time", projects: "Projects", ledger: "Ledger", habits: "Habits", calendar: "Calendar", settings: "Settings" }[kind], kind, dirty: false });
      i = tabs.length - 1;
    }
    await show(i);
  }

  // Saved views that don't fit in the top bar fold into its More button: FIT of them stay in the bar.
  let viewsEl = $state<HTMLElement>();
  let fit = $state(Infinity);
  const folded = $derived<{ name: string; query: string }[]>((cfg?.config.views ?? []).slice(fit));
  /** Fit saved views into the room the bar has (the views row plus the spacer after it), keeping room for More. */
  function fitViews() {
    if (!viewsEl) return;
    // A column (the rail layout) grows and scrolls instead: its width says nothing about room.
    if (getComputedStyle(viewsEl).flexDirection === "column") return void ((fit = Infinity), tick().then(placeInd));
    const btns = [...viewsEl.querySelectorAll<HTMLElement>(":scope > button")];
    const saved = btns.filter((b) => b.classList.contains("saved"));
    const more = btns.find((b) => b.classList.contains("more"))!;
    const gap = parseFloat(getComputedStyle(viewsEl).columnGap) || 0;
    const w = (b: HTMLElement) => b.offsetWidth + gap;
    let room = viewsEl.clientWidth + (viewsEl.nextElementSibling as HTMLElement).offsetWidth;
    for (const b of btns) if (b !== more && !saved.includes(b)) room -= w(b);
    let n = 0;
    for (; n < saved.length; n++) if ((room -= w(saved[n])) < (n < saved.length - 1 ? w(more) : 0)) break;
    fit = n;
    tick().then(placeInd);
  }
  // The open view's card in the bar: one indicator that slides to the `.on` button (More when the open view is folded).
  let ind = $state({ x: 0, y: 0, w: 0, h: 0, on: false });
  function placeInd() {
    const on = viewsEl?.querySelector<HTMLElement>(":scope > button.on:not(.fold)");
    ind = on ? { x: on.offsetLeft, y: on.offsetTop, w: on.offsetWidth, h: on.offsetHeight, on: true } : { ...ind, on: false };
  }
  $effect(() => {
    const nav = viewsEl;
    if (!nav) return;
    const ro = new ResizeObserver(fitViews);
    ro.observe(nav);
    ro.observe(nav.parentElement!);
    return () => ro.disconnect();
  });
  $effect(() => {
    void [JSON.stringify(cfg?.config.views), tab?.key, cfg?.config.layout]; // labels, the open view's weight and the layout change widths
    tick().then(fitViews);
  });
  async function moreViews() {
    const v = await pick({ prompt: "Saved views", items: folded.map((v) => ({ label: v.name, detail: v.query, value: v })) });
    if (v) await openSearch(v.name, v.query);
  }

  /** A task list filtered by QUERY (a saved view, or an ad-hoc search). */
  async function openSearch(title: string, query: string) {
    await call("search_todos", { query }); // report a bad query here rather than in an empty tab
    const key = `search:${query}`;
    let i = tabs.findIndex((t) => t.key === key);
    if (i < 0) {
      tabs.push({ key, title, kind: "todo", query, dirty: false });
      i = tabs.length - 1;
    }
    await show(i);
  }

  async function searchTasks() {
    const q = await ask("Search tasks", "", "e.g. todo:NEXT tag:work -tag:home pri:A file:inbox due:<=+7d scheduled:none \"some words\"");
    if (q?.trim()) await openSearch(q.trim(), q.trim());
  }

  async function saveView() {
    const query = tab?.query;
    if (query == null) return flash("Open a task search first (Space v f).");
    const old = cfg.config.views?.find((v: { query: string }) => v.query === query)?.name;
    const rename = old != null && (await pick({ prompt: `“${old}” already shows this search`, items: [{ label: "Rename existing view", value: "rename" }, { label: "Keep both", value: "both" }] }));
    if (rename === null) return;
    const name = await ask(rename === "rename" ? `Rename “${old}” to` : "Save this search as a view named", tab.title === query ? "" : tab.title, query);
    if (!name?.trim()) return;
    const warn: string = await ownCfg(() => call("save_view", { name: name.trim(), query, rename: rename === "rename" }));
    cfg = await loadCfg();
    flash(warn ? `⚠ Saved “${name.trim()}” to the top bar. ${warn}` : `Saved “${name.trim()}” to the top bar.`);
  }

  /** Setup prompts (first run, or from the palette); Esc at any step changes nothing. */
  async function setup() {
    const c = cfg.config;
    const hint = "Esc keeps the current settings";
    const notesDir = await ask("Setup: notes folder", c.notes_dir, hint);
    const dataDir = notesDir == null ? null : await ask("Setup: time-tracking folder", c.data_dir, hint);
    const profiles = dataDir == null ? null : await ask("Setup: profiles, comma-separated", c.profiles.join(", "), hint);
    if (profiles == null) return;
    const warn: string = await ownCfg(() => call("setup", { notesDir, dataDir, profiles }));
    cfg = await loadCfg();
    reload++;
    await refreshTc();
    flash(warn ? `⚠ Settings saved. ${warn}` : "Settings saved — Ctrl+, has the rest.");
  }

  /** The settings page's changed VALUES (and saved views or templates: TABLES); errors go back to the page. */
  async function saveSettings(values: Record<string, unknown>, reset: string[] = [], tables: Record<string, unknown> = {}) {
    const warn: string = await ownCfg(() => call("save_config", { values, reset, ...tables }));
    cfg = await loadCfg();
    reload++;
    await refreshTc();
    flash(warn ? `⚠ Settings saved. ${warn}` : "Settings saved.");
  }

  /** Write a missing config.toml from the current settings (Settings' button); errors go back to the page. */
  let ownCfgUntil = 0; // until when a config.toml watcher event is our own write's echo and needn't be announced
  /** Run a config-writing command, covering its in-flight time plus the watcher's debounce afterwards (not longer: a hand edit right after must still be announced). */
  async function ownCfg<T>(p: () => Promise<T>): Promise<T> {
    ownCfgUntil = Infinity;
    try { return await p(); } finally { ownCfgUntil = Date.now() + 600; }
  }
  async function recreateConfig() {
    const warn: string = await ownCfg(() => call("config_recreate"));
    cfg = await loadCfg();
    reload++;
    await refreshTc();
    syncFromDisk(); // an open config.toml tab shows the new file
    flash(warn ? `⚠ config.toml recreated. ${warn}` : "config.toml recreated from the current settings.");
  }

  /** Open config.toml, recreated from the current settings first if it's gone (saving an empty buffer would reset them). */
  async function editConfig() {
    cfg = await loadCfg();
    if (cfg.config_missing) await recreateConfig();
    await openFile(cfg.config_path);
  }

  // Search tabs take the name of the view with their query, or the query itself once no view has it.
  $effect(() => {
    for (const t of tabs) {
      if (t.query != null) t.title = cfg?.config.views?.find((v: { query: string }) => v.query === t.query)?.name ?? t.query;
    }
  });

  /** Recently closed tabs (newest last) for "Reopen closed tab": a file with its line, or a view / task search. */
  const closed: Entry[] = [];

  /** The open tabs (`restore_tabs`) for the next start: only paths and lines, never content; Today always opens first. */
  let restored = false; // nothing is written until the last session is back
  /** Folded headings per org note (#1236), in localStorage only: recorded on tab close and with the session. */
  let folds = parseFolds(stored("folds", ""));
  function saveFolds(ts: Tab[]) {
    for (const t of ts) {
      const st = t.kind === "file" && t.path && !t.missing && /\.org(_archive)?$/.test(t.path) ? viewOf(t)?.state ?? t.state : undefined;
      if (!st) continue;
      const keys = ed.foldsToKeep(st);
      if (keys) folds = putFolds(folds, t.path!, keys);
      else delete folds[t.path!];
    }
    store("folds", JSON.stringify(folds));
  }
  /** The open tabs as a session: notes under the notes folder (or the config / log / projects files) at their cursor line,
   *  views and searches; no report or agenda tabs. */
  function currentSession(): TabSession {
    const ok = (t: Tab) => (t.kind === "file" ? !t.missing && ([cfg.config_path, cfg.log_path, cfg.projects_path].includes(t.path) || t.path!.startsWith(cfg.notes)) : t.kind !== "report" && t.kind !== "agenda");
    const keep = tabs.filter(ok);
    const entries = keep.map((t): Entry => {
      if (t.kind !== "file") return { kind: t.kind as View, query: t.query, title: t.title };
      const st = stateOf(t);
      return { path: t.path!, line: st.doc.lineAt(st.selection.main.head).number - 1 };
    });
    const right = key2 != null && !narrow ? (side ? tabs[cur] : tabs.find((t) => t.key === key2)) : undefined; // the right pane's tab
    const split = right ? keep.indexOf(right) : -1;
    return { tabs: entries, active: keep.indexOf(split >= 0 ? leftTab! : tabs[cur]), split };
  }
  function saveSession() {
    saveFolds(tabs);
    if (restored && cfg?.config.restore_tabs) store("session", JSON.stringify(currentSession()));
  }
  let sessionTimer: ReturnType<typeof setTimeout>;
  $effect(() => {
    void [tabs.map((t) => t.key), cur];
    clearTimeout(sessionTimer);
    sessionTimer = setTimeout(saveSession, 1000);
  });

  /** Reopen the last session's tabs after Today and show its active one. */
  async function restoreSession() {
    if (cfg.config.restore_tabs) await openSession(parseSession(stored("session", "")));
    restored = true;
  }

  /** Open a session's tabs (missing notes are skipped, hidden areas stay closed), then show its active tab and split. */
  async function openSession({ tabs: entries, active, split }: TabSession) {
    const r = recent; // reopening shouldn't reorder Recent
    let at = -1, right = ""; // RIGHT: the split pane's note, when its tab came back
    for (const [i, c] of entries.entries()) {
      try {
        if ("path" in c) {
          if (!(await call<boolean>("file_exists", { path: c.path }))) continue; // a missing file would open empty
          await openFile(c.path, c.line);
        } else if (c.query != null) await openSearch(c.title, c.query);
        else if ((cfg.config.hidden_areas ?? []).includes(c.kind)) continue; // a hidden area's ledger / habits tab stays closed
        else await openView(c.kind);
        if (i === active) at = cur;
        if (i === split && "path" in c) right = c.path;
      } catch { /* e.g. a bad query or a path outside the folders */ }
    }
    if (entries.length) {
      store("recent", JSON.stringify((recent = r)));
      await show(at >= 0 ? at : 0);
      // the split comes back when both panes' notes did and the window is wide enough; focus stays left
      if (right && !narrow && tab?.path !== right) try { await showSplit(right, false); } catch { /* the note vanished */ }
    }
  }

  /** Named workspaces (#1300): the open tabs and split under a name; WORKSPACE is the one switched to last, whose tabs a switch saves first. */
  let workspaces = parseWorkspaces(stored("workspaces", ""));
  let workspace = stored("workspace", "");
  const saveWorkspaces = (ws: Workspaces, name = workspace) => {
    store("workspaces", JSON.stringify((workspaces = ws)));
    store("workspace", (workspace = name in ws ? name : ""));
  };
  async function saveWorkspaceAs() {
    const s = currentSession();
    if (!s.tabs.length) return flash("No tabs to save (Today and reports aren't kept)");
    const name = workspaceName(await ask("Save the open tabs as workspace", workspace));
    if (!name) return;
    if (name in workspaces && name !== workspace && !(await pick({ prompt: `Replace workspace “${name}”?`, items: [{ label: "Replace it", value: true }, { label: "Cancel", value: false }] }))) return;
    saveWorkspaces(putWorkspace(workspaces, name, s), name);
    flash(`Saved ${s.tabs.length} tab${s.tabs.length === 1 ? "" : "s"} as workspace ${name}`);
  }
  const pickWorkspace = async (prompt: string) => {
    const names = Object.keys(workspaces);
    if (!names.length) return (flash("No workspaces yet: “Workspace: save open tabs and split as…” adds one"), null);
    const n = (k: string) => workspaces[k].tabs.length;
    return (await pick({ prompt, items: names.map((k) => ({ label: k, detail: `${n(k)} tab${n(k) === 1 ? "" : "s"}${k === workspace ? " · current" : ""}`, value: k as unknown })) })) as string | null;
  };
  /** Save the current workspace's tabs, close all tabs (unsaved-edit prompts apply) and open workspace NAME after Today. */
  async function switchWorkspace() {
    const name = await pickWorkspace("Switch to workspace");
    if (!name) return;
    if (workspace) saveWorkspaces(putWorkspace(workspaces, workspace, currentSession()));
    const s = workspaces[name];
    if (!s) return; // it was the current one, and is empty now
    await closeOthers(true);
    if (!tabs.some((t) => t.kind === "agenda")) await openView("agenda");
    saveWorkspaces(workspaces, name);
    await openSession(s);
  }
  async function deleteWorkspace() {
    const name = await pickWorkspace("Delete workspace");
    if (!name) return;
    saveWorkspaces(dropWorkspace(workspaces, name));
    flash(`Deleted workspace ${name}`);
  }

  /** Keep only the recent and pinned notes (Ctrl P's order) and the closed tabs whose path passes KEEP (for trashed or vanished notes). */
  function pruneRecent(keep: (p: string) => boolean) {
    const r = recent.filter(keep);
    if (r.length < recent.length) store("recent", JSON.stringify((recent = r)));
    nav.drop(navHist, keep);
    const pn = pinned.filter(keep);
    if (pn.length < pinned.length) savePinned(pn);
    for (let i = closed.length; i--; ) {
      const c = closed[i];
      if ("path" in c && !keep(c.path)) closed.splice(i, 1);
    }
  }

  async function reopenTab() {
    for (let c; (c = closed.pop()); ) {
      try {
        if ("path" in c) await openFile(c.path, c.line);
        else if (c.query != null) await openSearch(c.title, c.query);
        else await openView(c.kind);
        return;
      } catch { /* e.g. the file is gone; try the one before */ }
    }
    flash("No closed tabs");
  }

  /** Unsaved edits in T that clash with the disk or whose file is gone (check after saving, which can flag them):
   *  ask whether to save or discard them. False = keep editing. PREFIX leads the prompt (e.g. "Quit: "). */
  const clashes = (t: Tab) => t.kind === "file" && (t.conflict || t.missing) && t.dirty;
  async function resolveClash(t: Tab, prefix = "") {
    if (!clashes(t)) return true;
    const c = await pick({
      prompt: `${prefix}“${t.title}” has unsaved edits and ${t.missing ? "is gone from disk" : "changed on disk"}`,
      items: [{ label: "Keep editing", value: "keep" }, { label: t.missing ? "Save mine (recreates the file)" : "Save mine (overwrites the disk version)", value: "save" }, { label: "Discard mine", value: "discard" }],
    });
    if (c === "save") await saveTab(t, true);
    return c === "save" || c === "discard";
  }

  /** Before quitting or restarting for an update: save everything, then ask about each tab whose edits clash with the disk.
   *  False = the user wants to keep editing (shown that tab). */
  async function readyToLeave(prefix: string, ask?: () => Promise<unknown>) {
    await saveAll();
    for (const t of tabs.filter(clashes)) {
      await ask?.();
      await show(tabs.indexOf(t));
      if (!(await resolveClash(t, prefix))) return false;
    }
    return true;
  }

  /** Save tab T, ask before dropping unsaved edits that clash with the disk, put it on the Reopen stack and remove it.
   *  `cur` stays on the same tab (-1 if T was current); the caller shows a tab afterwards. Returns T's old index, or -1 if it stays. */
  async function detachTab(t: Tab) {
    await saveTab(t);
    if (!(await resolveClash(t))) return -1;
    const i = tabs.indexOf(t);
    if (i < 0) return -1;
    if (t.kind === "file" && t.path) {
      const st = stateOf(t);
      saveFolds([t]);
      closed.push({ path: t.path, line: st.doc.lineAt(st.selection.main.head).number - 1 });
    } else if (t.kind !== "file" && t.kind !== "report") closed.push({ kind: t.kind, query: t.query, title: t.title });
    if (closed.length > 20) closed.shift();
    if (key2 != null && (t.key === key2 || t === tabs[cur])) {
      if (t === tabs[cur]) await focusPane(side ^ 1, false); // the other pane's note stays shown
      closeSplit(); // closing either pane's tab ends the split
    }
    const c = tabs[cur];
    tabs.splice(i, 1);
    cur = c === t ? -1 : tabs.indexOf(c);
    return i;
  }

  /** After closing tabs: show the current tab if it's still open, else the one before index I, else Agenda. */
  const showAfterClose = (i: number) => (!tabs.length ? openView("agenda") : show(cur >= 0 ? cur : Math.min(Math.max(i - 1, 0), tabs.length - 1)));

  async function closeTab(i = cur) {
    const t = tabs[i];
    const note = t?.crypt && fileTab(t.crypt.path);
    if (note) await saveQueue(note.key, async () => {}); // a :wq re-lock in flight lands first
    if (t?.crypt && t.dirty && !(await pick({ prompt: `Discard the unsaved edits to “${t.title}”?`, items: [{ label: "Discard them (the locked heading stays as it was)", value: true }] }))) return;
    if (t && (i = await detachTab(t)) >= 0) {
      if (t.kind === "file" && t.path) i -= await closeCryptTabs(t.path, i); // the note's decrypted views go with it
      await showAfterClose(i);
    }
  }

  /** Close the decrypted-heading tabs (of note PATH, or all); returns how many sat before index BEFORE. Doesn't show a tab afterwards. */
  async function closeCryptTabs(path?: string, before = 0) {
    let n = 0;
    for (const t of tabs.filter((t) => isCryptKey(t.key, path))) {
      if (tabs.indexOf(t) < before) n++;
      await detachTab(t);
    }
    return n;
  }
  /** The passphrase was forgotten (idle, hidden to the tray): so are the plaintext tabs. */
  async function cryptForget() {
    if (!tabs.some((t) => isCryptKey(t.key))) return;
    await closeCryptTabs();
    await showAfterClose(cur >= 0 ? cur : 0);
    flash("Decrypted tabs closed");
  }

  // Hiding an area in Settings closes its open tabs (#870), highest first; runs when the setting changes, not on tab changes.
  $effect(() => {
    const hidden: string[] = cfg?.config.hidden_areas ?? [];
    untrack(async () => {
      for (const t of tabs.filter((t) => hidden.includes(t.kind)).reverse()) await closeTab(tabs.indexOf(t));
    });
  });

  /** Close every tab but the current one (or ALL of them), highest first so each lands on the Reopen stack; conflict and deleted-with-edits tabs stay open.
   *  Shows a tab once at the end, so the editor and the backlinks update once. */
  async function closeOthers(all = false) {
    const keep = all ? undefined : tabs[cur];
    const at = cur;
    let kept = 0;
    for (const t of [...tabs].reverse()) {
      if (t === keep) continue;
      if (t.conflict || (t.missing && t.dirty)) kept++;
      else await detachTab(t);
    }
    if (kept) flash(`Kept ${kept} tab${kept > 1 ? "s" : ""} with conflicts or deleted files`);
    await showAfterClose(at + 1);
  }

  const cycleTab = (d: number) => tabs.length && show((cur + d + tabs.length) % tabs.length);

  /** Moves tab `from` to `to` (clamped), keeping the same tab active; the session effect saves the new order. */
  function moveTab(from: number, to: number) {
    to = Math.max(0, Math.min(tabs.length - 1, to));
    if (from === to || !tabs[from]) return;
    const active = tabs[cur];
    tabs.splice(to, 0, ...tabs.splice(from, 1));
    cur = tabs.indexOf(active);
  }

  /** Drag a tab sideways (pointer events: HTML5 drag doesn't fire on Windows while Tauri's file drop is on). */
  let dragTab = $state<{ from: number; over: number } | null>(null);
  function tabPointerDown(e: PointerEvent, from: number) {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".x")) return;
    const x0 = e.clientX;
    let moved = false;
    const over = (ev: PointerEvent) => {
      const els = [...document.querySelectorAll(".tabs .tab")];
      const i = els.findIndex((el) => ev.clientX < el.getBoundingClientRect().right);
      return i < 0 ? els.length - 1 : i;
    };
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 6) return;
      moved = true;
      dragTab = { from, over: over(ev) };
    };
    const up = (ev: PointerEvent) => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
      dragTab = null;
      if (!moved) return;
      const swallow = (c: Event) => c.stopPropagation(); // the release isn't a tab click
      addEventListener("click", swallow, true);
      setTimeout(() => removeEventListener("click", swallow, true));
      if (ev.type === "pointerup") moveTab(from, over(ev));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  }

  /** The tab shown before this one (`:b #`, `<C-^>`). */
  function alternateTab() {
    const i = altTab(prevKey, tabs, cur);
    i < 0 ? flash("No alternate tab") : act(() => show(i));
  }
  async function switchTab() {
    const i = await pick({ prompt: "Switch to tab", items: tabs.map((t, i) => ({ label: t.title, detail: t.path ? rel(t.path) : "", value: i })) });
    if (i != null) await show(i);
  }

  async function textOf(path: string): Promise<string> {
    const t = fileTab(path);
    return t ? stateOf(t).doc.toString() : await call("read_file", { path });
  }

  // Undo for edits made from the task views: each action records the files' previous text.
  type Group = { texts: { path: string; text: string; after: string }[]; bookmarks: { name: string; heading?: string }[] };
  let recording: Group | null = null;
  const undoStack: Group[] = [], redoStack: Group[] = [];
  /** The in-flight outer `recorded` call; `undo` waits for it so it never pops an older group mid-op. */
  let pending: Promise<void> | null = null;

  /** Run F as one undo group; a nested call joins the outer group. */
  async function recorded(f: () => Promise<void>) {
    if (recording) return f();
    const group: Group = (recording = { texts: [], bookmarks: [] });
    const run = (async () => {
      try {
        await f();
      } finally {
        if (group.texts.length || group.bookmarks.length) { pushCapped(undoStack, group); redoStack.length = 0; }
        recording = null;
      }
    })();
    pending = run.catch(() => {});
    return run;
  }

  /** Pop a group off FROM, write its texts back and push the texts it replaced onto TO (undo and redo are mirrors). */
  const travel = serial(async (from: Group[], to: Group[], none: string, done: string) => {
    await pending;
    const group = from.at(-1);
    if (!group) return flash(none);
    const cur = new Map<string, string | null>();
    for (const r of group.texts) cur.set(r.path, await textOf(r.path).catch(() => null));
    const bad = stale(group.texts, cur);
    if (bad.length) return flash(`⚠ ${rel(bad[0])} changed since; not ${done.toLowerCase().replace(".", "")}`);
    from.pop();
    const other: Group = { texts: [], bookmarks: group.bookmarks.map((b) => ({ name: b.name, heading: bookmarks.find((x) => x.name === b.name)?.heading })) };
    try {
      for (const r of [...group.texts].reverse()) {
        other.texts.push({ path: r.path, text: cur.get(r.path)!, after: r.text });
        await toFile(r.path, async () => r.text, false);
      }
      if (group.bookmarks.length) saveBookmarks(bookmarks.map((b) => { const o = group.bookmarks.find((x) => x.name === b.name); return o ? { ...b, heading: o.heading } : b; }));
    } catch (e) {
      from.push(group); // a failed write keeps the group; after a partial write a retry is refused as stale rather than doubled
      throw e;
    }
    pushCapped(to, other);
    flash(done);
  });
  const undo = () => travel(undoStack, redoStack, "Nothing to undo.", "Undone.");
  /** Put back what the last undo took away (`U` in the Agenda, Space n U); a new edit clears it. */
  const redo = () => travel(redoStack, undoStack, "Nothing to redo.", "Redone.");

  /** Apply an async text transform to a file, through its open tab if there is one. */
  async function toFile(path: string, f: (text: string) => Promise<string>, record = true) {
    const t = fileTab(path);
    const old = await textOf(path);
    const next = await f(old);
    if (next === old) return;
    if (record && recording) {
      const e = recording.texts.find((r) => r.path === path);
      if (e) e.after = next; else recording.texts.push({ path, text: old, after: next });
    }
    if (!t) {
      const warn: string = await call("write_file", { path, text: next });
      if (warn) flash(`⚠ ${warn}`);
      reload++;
      return;
    }
    const v = viewOf(t);
    if (v) ed.applyText(v, next);
    else t.state = updateOff(t, ed.diffChange(old, next));
    t.dirty = true;
    await saveTab(t);
  }

  // ---------------------------------------------------------------- tasks

  const curLine0 = () => view.state.doc.lineAt(view.state.selection.main.head).number - 1;
  const inFile = () => tab?.kind === "file";
  const editorLoc = (): Loc | null => (inFile() ? { path: tab.path!, line: curLine0() } : null);
  const heading = async (loc: Loc) => call<Parts | null>("org_heading", { text: await textOf(loc.path), line: loc.line });
  const edit = (loc: Loc, op: string, value?: string) => toFile(loc.path, (text) => call("org_edit", { text, line: loc.line, op, value }));
  const dateKind = (it?: AgendaItem) => (it && /deadline|overdue|warning/.test(it.kind) ? "DEADLINE" : "SCHEDULED");

  /** REPEAT adds Every day / Every week quick picks (for SCHEDULED/DEADLINE prompts). */
  function datePick(prompt: string, repeat = false, kind?: string, noDate = true) {
    return pick({
      prompt,
      items: [
        { label: "Today", value: "today" }, { label: "Tomorrow", value: "tomorrow" }, { label: "Next week", value: "next week" },
        { label: "In a week", value: "+1w" },
        ...(repeat ? [{ label: "Every day", value: "today +1d", detail: "repeats" }, { label: "Every week", value: "today +1w", detail: "repeats" }, { label: "Stop repeating", value: "norepeat", detail: "keeps the date" }] : []),
        ...(noDate ? [{ label: "No date", value: "rm", detail: "remove" }] : []),
      ],
      allowCustom: true,
      preview: (q) => call("date_preview", { input: q, kind }),
      hint: "or type fri, +3d, 12-24 14:00, fri +1w (repeat), fri -3d (warn)",
    }) as Promise<string | null>;
  }

  /** Past-day picker (log a session): Today, Yesterday and the last days by weekday; weekday names look back. */
  function pastDatePick(prompt: string) {
    const day = (n: number) => new Date(Date.now() - n * 86_400_000);
    return pick({
      prompt,
      items: [
        { label: "Today", value: "today" }, { label: "Yesterday", value: "-1d" },
        ...[2, 3, 4, 5, 6].map((n) => ({ label: day(n).toLocaleDateString("en-GB", { weekday: "long" }), value: `-${n}d`, detail: day(n).toLocaleDateString("sv-SE") })),
      ],
      allowCustom: true,
      preview: (q) => call("date_preview", { input: q, kind: "past" }),
      hint: "or type fri, -2d, 2026-10-12",
    }) as Promise<string | null>;
  }

  /** Editor path only (IT undefined; the agenda and bulk ops ask first): false when finishing the task at LOC (to TARGET) is
   *  cancelled because another open task blocks it (#754). */
  async function okToFinish(loc: Loc, it: AgendaItem | undefined, target: string | null | undefined) {
    const k = kw();
    if (it || !target || !k.done.includes(target)) return true;
    const h = await heading(loc);
    if (!h || (h.keyword && k.done.includes(h.keyword))) return true;
    const b = await call<{ title: string } | null>("org_blocked_at", { path: loc.path, text: await textOf(loc.path), line: loc.line });
    return !b || agendaApi.confirm(`Waits on "${b.title}": mark done anyway?`);
  }

  const taskOps: Record<string, (loc: Loc, it?: AgendaItem, arg?: number | string) => Promise<unknown>> = {
    async done(loc, it) {
      const h = await heading(loc);
      if (!h) return flash("Not on a task.");
      const k = kw(), to = h.keyword && k.done.includes(h.keyword) ? k.todo[0] : k.done[0];
      if (await okToFinish(loc, it, to)) await edit(loc, "keyword", to);
    },
    async state(loc, it) {
      const k = kw();
      const v = await pick({ prompt: "Set status", items: [...k.todo, ...k.done, { label: "No status (plain heading)", value: "" }] });
      if (v != null && (await okToFinish(loc, it, v))) await edit(loc, "keyword", v);
    },
    async cycle(loc, it, dir = 1) {
      const k = kw(), seq = [null, ...k.todo, ...k.done], h = it ? null : await heading(loc);
      if (h && !(await okToFinish(loc, it, seq[(seq.indexOf(h.keyword ?? null) + Number(dir) + seq.length) % seq.length]))) return;
      await edit(loc, "cycle", String(dir));
    },
    keyword: (loc, _it, k = "") => edit(loc, "keyword", String(k)),
    /** Waiting for (#808): set WAIT with whom it waits on (`:WAITING_ON:`) and an optional follow-up (SCHEDULED); one undo step. */
    async waiting(loc) {
      if (!(await heading(loc))) return flash("Not on a task.");
      const k = kw();
      if (!k.todo.some((x) => x === "WAIT" || x === "WAITING")) return flash("No WAIT keyword: add WAIT to your todo keywords in Settings.");
      const people = peopleFrom(await call<string[]>("org_tags"));
      const who = await pick({ prompt: "Waiting on whom?", items: [...people.map((n) => ({ label: `@${n}`, value: `@${n}` as unknown })), { label: "Nobody in particular", value: "" }], allowCustom: true, hint: "or type who/what and press Ctrl+↵" });
      if (who == null) return;
      const follow = await datePick("Follow up on (sets SCHEDULED; Esc keeps the current date)", false, "SCHEDULED", false);
      // The date first: it only adds lines below the heading, so LOC still finds the heading for the second edit.
      await recorded(async () => {
        if (follow != null) await setDate(loc, "SCHEDULED", follow);
        await edit(loc, "waiting", String(who));
      });
    },
    schedule: (loc) => planDate(loc, "SCHEDULED"),
    deadline: (loc) => planDate(loc, "DEADLINE"),
    async priority(loc) {
      const v = await pick({ prompt: "Priority", items: [{ label: "A — high", value: "A" }, { label: "B — medium", value: "B" }, { label: "C — low", value: "C" }, { label: "None", value: "" }] });
      if (v != null) await edit(loc, "priority", v);
    },
    "priority-up": (loc) => edit(loc, "priority-cycle", "1"),
    "priority-down": (loc) => edit(loc, "priority-cycle", "-1"),
    tags: (loc) => editTags(loc),
    /** Park as someday/maybe or activate again (#833): toggles the own `:someday:` tag. */
    async someday(loc) {
      const h = await heading(loc);
      if (!h) return flash("Not on a task.");
      const on = h.tags.some((t) => t.toLowerCase() === "someday");
      await edit(loc, "tags", (on ? h.tags.filter((t) => t.toLowerCase() !== "someday") : [...h.tags, "someday"]).join(":"));
      flash(on ? "Activated: back in Today and Tasks" : "Parked as someday/maybe (Someday/maybe review lists it)");
    },
    async effort(loc) {
      if (!(await heading(loc))) return flash("Not on a task.");
      // How past estimates ran (#1048), shown beside the presets; any failure just leaves the plain picker.
      let cal: ((m: number) => ReturnType<typeof calibrate>) | null = null, note = "";
      try {
        const [c, done] = await Promise.all([call<{ category: string }>("org_context", { path: loc.path, text: await textOf(loc.path), line: loc.line }), doneSince(90)]);
        cal = (m) => calibrate(done, c.category, m);
        const k = cal(60);
        if (k && Math.abs(k.ratio - 1) > 0.05) note = `Your estimates in ${k.scope === "project" ? c.category || "(no project)" : "all projects"} run at ${Math.round(k.ratio * 100)}% of plan (${k.n} tasks)`;
      } catch { /* plain picker */ }
      const v = await pick({
        prompt: "Effort estimate",
        items: ([["15 min", "0:15", 15], ["30 min", "0:30", 30], ["1 hour", "1:00", 60], ["2 hours", "2:00", 120], ["4 hours", "4:00", 240], ["None", "", 0]] as const).map(([label, value, m]) => {
          const k = note && m ? cal?.(m) : null;
          return { label, value, detail: k && k.adjusted !== m ? `${fmtEffort(m)} -> ~${fmtEffort(k.adjusted)}` : value || "remove" };
        }),
        allowCustom: true,
        hint: note ? `${note}; or type 1:30, 2h, 45min` : "or type 1:30, 2h, 45min",
      });
      if (v != null) await edit(loc, "effort", String(v));
    },
    async title(loc) {
      const h = await heading(loc);
      if (!h) return flash("Not on a task.");
      const t = await ask("Task title", h.title);
      if (t?.trim()) await recorded(() => retitle(loc, t));
    },
    async note(loc) {
      if (!(await heading(loc))) return flash("Not on a task.");
      const t = await ask("Note");
      if (t?.trim()) await edit(loc, "note", t);
    },
    link: (loc) => copyHeadingLink(loc),
    move: (loc) => moveTask(loc),
    copy: (loc) => copyTask(loc),
    clone: (loc) => cloneTask(loc),
    archive: (loc) => archiveTask(loc),
    later: (loc, it) => edit(loc, "shift", `${dateKind(it)} 1`),
    earlier: (loc, it) => edit(loc, "shift", `${dateKind(it)} -1`),
    /** Day plan nudge (#1366): IT's SCHEDULED / DEADLINE stamp gets time T on its own date; a repeat shown on another day is left alone. */
    async time(loc, it, t) {
      if (!it) return;
      const kind = it.kind === "deadline" ? "DEADLINE" : "SCHEDULED";
      const at = (await textOf(loc.path)).split("\n")[loc.line + 1]?.match(new RegExp(`${kind}:\\s*<(\\d{4}-\\d\\d-\\d\\d)`))?.[1];
      if (at !== it.date) return flash(`A repeat: move it on its own date${at ? ` (${at})` : ""}.`);
      await setDate(loc, kind, `${it.date} ${t}`);
    },
    clockIn: async (loc, it) => {
      const c = it ?? (await call<{ category: string; title: string }>("org_context", { path: loc.path, text: await textOf(loc.path), line: loc.line }));
      await clockIn(c.category, c.title);
    },
    open: (loc) => openFile(loc.path, loc.line),
  };

  /** Set the title of the heading at LOC to T and point the `[[*Old]]` / `[[file:…::*Old]]` links to it at the new title,
   *  in its note, the notes linking to it and unsaved tabs (call inside `recorded` so one undo restores them all). */
  async function retitle(loc: Loc, t: string) {
    const before = await textOf(loc.path);
    await edit(loc, "title", t);
    const k = kw(), plan = retitlePlan(before, await textOf(loc.path), loc.line, [...(k.todo ?? []), ...(k.done ?? [])]);
    const bp = typeof plan === "string" ? bracketRetitle(before, await textOf(loc.path), loc.line, [...(k.todo ?? []), ...(k.done ?? [])]) : plan;
    if (bp) {
      const rb = retitleBookmarks(bookmarks, loc.path, bp.old, bp.new);
      if (rb.some((b, i) => b !== bookmarks[i])) {
        recording?.bookmarks.push(...bookmarks.filter((b, i) => b !== rb[i]).map((b) => ({ name: b.name, heading: b.heading })));
        saveBookmarks(rb);
      }
    }
    if (typeof plan === "string") return flash(`Renamed; links to it left as they are (${plan}).`);
    if (!plan) return;
    const sessions = await retitleSessions(loc, before);
    const paths = new Set([loc.path, ...(await call<string[]>("retitle_candidates", { path: loc.path })), ...tabs.filter((x) => x.kind === "file" && x.dirty && !x.missing).map((x) => x.path!)]);
    let n = 0;
    for (const p of paths)
      await toFile(p, async (text) => {
        const r = await call<[string, number] | null>("retitle_links", { text, note: p, target: loc.path, old: plan.old, new: plan.new });
        if (!r) return text;
        n += r[1];
        return r[0];
      });
    if (n || sessions) flash(`Renamed — updated ${[n && `${n} link${n === 1 ? "" : "s"}`, sessions && `${sessions} clocked session${sessions === 1 ? "" : "s"}`].filter(Boolean).join(" and ")}.`);
  }

  /** After renaming the heading at LOC (BEFORE: its note before), offer to rename the time-log sessions clocked on
   *  the old title (in its project, as its clocked-time badge counts them) so they keep adding up on it. Returns how many were renamed. */
  async function retitleSessions(loc: Loc, before: string) {
    const at = (text: string) => call<{ category: string; title: string }>("org_context", { path: loc.path, text, line: loc.line });
    const [o, t] = [await at(before), await at(await textOf(loc.path))];
    const args = { category: o.category, old: o.title, new: t.title };
    const by = await call<Record<string, number>>("tc_rename_task", { ...args, apply: false });
    const n = Object.values(by).reduce((a, b) => a + b, 0);
    if (!n) return 0;
    const prompt = `Also rename ${n} clocked session${n === 1 ? "" : "s"} on ${Object.keys(by).join(", ")} from “${o.title}” to “${t.title}”? Undo won't change them back; the work diary keeps the old text.`;
    if (!(await pick({ prompt, items: [{ label: "Rename the sessions", value: true }, { label: "Leave them as they are", value: false }] }))) return 0;
    await call("tc_rename_task", { ...args, apply: true });
    await refreshTc();
    reload++;
    return n;
  }

  /** Copy an `[[id:…][Heading]]` link (DEEP: a `margin://open?id=…` link for other apps) to the heading
   *  at LOC, adding an :ID: property when it has none. */
  async function copyHeadingLink(loc: Loc, deep = false) {
    let id = "", title = "";
    await toFile(loc.path, async (text) => { const [t, i, ti] = await call<[string, string, string]>("notes_heading_id", { text, line: loc.line }); id = i; title = ti; return t; });
    try {
      await navigator.clipboard.writeText(deep ? `margin://open?id=${encodeURIComponent(id)}` : `[[id:${id}][${(title || loc.path.split("/").pop()!).replace(/\]/g, ")")}]]`);
      flash(`Copied ${deep ? "margin:// " : ""}link to ${title || "note"}`);
    } catch { flash("Couldn't copy to the clipboard."); }
  }

  /** `:BLOCKER:` (org-depend) on the heading at the cursor: pick the open task it waits for. The target's
   *  `:ID:` and the blocker link are one undo step. */
  const noHeading = "Put the cursor on a task heading first.";
  async function addBlocker() {
    const loc = editorLoc();
    if (!loc) return flash("Open a note and put the cursor on a task first.");
    const own = ed.headings(view.state).filter((h) => h.line <= loc.line).pop()?.line;
    if (own === undefined) return flash(noHeading);
    const tasks = (await call<AgendaItem[]>("todos")).filter((t) => !(t.path === loc.path && t.line === own));
    if (!tasks.length) return flash("No other open tasks.");
    const t = await pick({ prompt: "Blocked by…", items: tasks.map((t) => ({ label: t.title, detail: `${t.keyword ?? ""} · ${rel(t.path)}`, value: t })) });
    if (!t) return;
    // Checked before writing anything, so a no-op adds neither an :ID: nor an undo step.
    if ((await blockersAt(loc)).some((d) => d.at?.[0] === t.path && d.at?.[1] === t.line)) return flash(`Already blocked by ${t.title}`);
    let line = loc.line, title = "";
    await recorded(async () => {
      let id = "";
      await toFile(t.path, async (text) => {
        const [n, i, ti] = await call<[string, string, string]>("notes_heading_id", { text, line: t.line });
        // The new :ID: drawer pushes the cursor's heading down when it sits below the target in the same file.
        if (t.path === loc.path && t.line < loc.line) line += n.split("\n").length - text.split("\n").length;
        id = i; title = ti; return n;
      });
      await edit({ path: loc.path, line }, "blocker", `${id} ${title}`);
    });
    flash(`Blocked by ${title}`);
  }

  type Dep = { id: string; title: string; at: [string, number] | null };
  const blockersAt = async (loc: Loc) => call<Dep[]>("org_blockers", { path: loc.path, text: await textOf(loc.path), line: loc.line });

  /** Pick one of the `:BLOCKER:` entries of the heading at the cursor and drop it (the target keeps its `:ID:`). */
  async function removeBlocker() {
    const loc = editorLoc();
    if (!loc) return flash("Open a note and put the cursor on a task first.");
    const deps = await blockersAt(loc);
    if (!deps.length) return flash("No blockers here.");
    const d = await pick({ prompt: "Unblock from…", items: deps.map((d) => ({ label: d.title, detail: d.at ? rel(d.at[0]) : `no task with id ${d.id}`, value: d })) });
    if (!d) return;
    await recorded(() => edit(loc, "unblocker", d.id));
    flash(`No longer blocked by ${d.title}`);
  }

  /** Move the heading at the cursor (body and children) into a new note next to this one, leaving a link (org-roam-extract-subtree); `Space n u` puts it back. */
  async function extractNote() {
    const loc = editorLoc();
    if (!loc) return flash("Open a note and put the cursor on a heading first.");
    let path = "";
    await recorded(() => toFile(loc.path, async (text) => { const [s, p] = await call<[string, string]>("note_extract", { path: loc.path, text, line: loc.line }); path = p; return s; }));
    await openFile(path);
    flash(`Extracted into ${base(path)}`);
  }

  /** Run crypt command CMD, asking for the passphrase when none is cached (NEW: typed twice). Null when cancelled. */
  async function withPass<T>(cmd: string, args: Record<string, unknown>, fresh = false): Promise<T | null> {
    try { return await call<T>(cmd, args); } catch (e) { if (e !== "passphrase-needed") throw e; }
    const pass = await pick({ prompt: fresh ? "New passphrase for this heading" : "Passphrase", secret: true, hint: "kept in memory until you're idle" });
    if (!pass) return null;
    if (fresh && (await pick({ prompt: "Type the passphrase again", secret: true })) !== pass) return (flash("⚠ The passphrases don't match; nothing was locked."), null);
    return call<T>(cmd, { ...args, pass });
  }

  const CRYPT_NOTICE = [
    "The heading's body is encrypted with your passphrase. If you lose the passphrase, the text cannot be recovered: Margin keeps no copy of it.",
    "Before the first lock of a note, a copy of the note as it is now is kept on this computer only (the app's local data folder, never synced).",
    "Text that a backup already committed to git history stays readable there.",
  ].join("\n\n");

  /** Note tab T takes TEXT that a crypt command just wrote (call inside T's save queue), cursor on LINE. A fresh state:
   *  the plaintext leaves the buffer and its undo history (u can't bring it back to be autosaved). */
  function takeWritten(t: Tab, text: string, line: number) {
    clearTimeout(saveTimers.get(t.key));
    updateOff(t, ed.diffChange(stateOf(t).doc.toString(), text)); // only to move the decrypted tabs of its other headings
    const st = newState(t.key, text, t.path, false, false, ed.foldKeys(stateOf(t)));
    Object.assign(t, { state: st, saved: text, dirty: false, conflict: false });
    const v = viewOf(t);
    if (v) {
      v.setState(st);
      v.dispatch({ selection: { anchor: st.doc.line(Math.min(line + 1, st.doc.lines)).from } });
      watchMode(v);
      if (v === view) mode = "normal";
    }
    reload++;
  }

  /** Space n q (#1086): encrypt the body of the heading at the cursor on disk; the tab then shows only the locked block. */
  async function cryptLock() {
    const t = tab, line = inFile() ? ed.headingAtCursor(view.state) : -1;
    if (line < 0) return flash("Open a note and put the cursor on a heading first.");
    if (stored("crypt-notice", "") !== "1") {
      if (!(await pick({ prompt: "Lock this heading?", body: CRYPT_NOTICE, items: [{ label: "I understand, lock it", value: true }] }))) return;
      store("crypt-notice", "1");
    }
    // In the tab's save queue, so no autosave runs between the lock and the tab taking the locked text.
    await saveQueue(t.key, async () => {
      let r: [string, string | null] | null;
      try {
        r = await withPass("crypt_lock", { path: t.path, text: stateOf(t).doc.toString(), line, expect: t.saved }, true);
      } catch (e) {
        return flash(e === "changed-on-disk" ? "⚠ The note changed on disk; nothing was locked. Try again." : `⚠ ${e}`);
      }
      if (!r) return;
      takeWritten(t, r[0], line);
      flash(r[1] ? `🔒 Locked. Pre-encryption copy: ${r[1]}` : "🔒 Locked.");
    });
  }

  /** Space n K (#1155): change the passphrase of the locked heading at the cursor; the old one comes from the cache or a prompt. */
  async function cryptRekey() {
    const t = tab, line = inFile() ? ed.headingAtCursor(view.state) : -1;
    if (line < 0) return flash("Open a note and put the cursor on a locked heading first.");
    await saveQueue(t.key, async () => {
      const text = stateOf(t).doc.toString();
      if (!/^-----BEGIN MARGIN ENCRYPTED-----/m.test(text)) return flash("This note has no locked heading.");
      const nw = await pick({ prompt: "New passphrase for this heading", secret: true });
      if (!nw) return;
      if ((await pick({ prompt: "Type the passphrase again", secret: true })) !== nw) return flash("⚠ The passphrases don't match; nothing was changed.");
      const args = { path: t.path, text, line, expect: t.saved };
      let r: [string, string | null] | null = null;
      try {
        try { r = await call("crypt_rekey", { ...args, passes: [nw, null] }); } catch (e) {
          if (e !== "passphrase-needed") throw e;
          const old = await pick({ prompt: "Current passphrase", secret: true });
          if (!old) return;
          r = await call("crypt_rekey", { ...args, passes: [nw, old] });
        }
      } catch (e) {
        return flash(e === "changed-on-disk" ? "⚠ The note changed on disk; nothing was changed. Try again." : `⚠ ${e}`);
      }
      if (!r) return;
      takeWritten(t, r[0], line);
      flash("🔒 Passphrase changed.");
    });
  }

  /** Palette (#1168): decrypt the locked heading at the cursor back into the note as plain text and drop its `crypt` tag. */
  async function cryptRemove() {
    const t = tab, line = inFile() ? ed.headingAtCursor(view.state) : -1;
    if (line < 0) return flash("Open a note and put the cursor on a locked heading first.");
    const ct = findCryptTab(tabs, t.path!, line);
    if (ct?.dirty) return flash("⚠ The decrypted tab has unsaved edits; save (:w) or close it first.");
    const body = "The heading's text is written back into the note unencrypted: readable on disk, in sync and in git backups again.";
    if (!(await pick({ prompt: "Remove the encryption from this heading?", body, items: [{ label: "Yes, store it as plain text", value: true }] }))) return;
    let done = false;
    await saveQueue(t.key, async () => {
      let r: string | null;
      try {
        r = await withPass<string>("crypt_remove", { path: t.path, text: stateOf(t).doc.toString(), line, expect: t.saved });
      } catch (e) {
        return flash(e === "changed-on-disk" ? "⚠ The note changed on disk; nothing was changed. Try again." : `⚠ ${e}`);
      }
      if (r == null) return;
      takeWritten(t, r, line);
      done = true;
    });
    if (!done) return;
    if (ct && tabs.includes(ct)) await detachTab(ct); // its text is in the note now
    flash("🔓 Encryption removed.");
  }

  /** :w / Ctrl+S in decrypted tab T (#1154): encrypt its text back into the locked heading, in the note tab's save
   *  queue. Fails with nothing written if the heading no longer decrypts to what T opened with. */
  async function cryptSave(t: Tab) {
    const c = t.crypt!, note = fileTab(c.path);
    if (!note) return flash("⚠ The note isn't open; nothing was saved.");
    const plain = stateOf(t).doc.toString();
    if (plain === c.plain) return ((t.dirty = false), flash("No changes to lock."));
    await saveQueue(note.key, async () => {
      let r: string | null;
      if (c.line < 0) return flash("⚠ The locked heading was deleted from the note; nothing was saved. Copy your edits out of this tab.");
      try {
        r = await withPass<string>("crypt_relock", { path: c.path, text: stateOf(note).doc.toString(), line: c.line, expect: note.saved, edit: [c.plain, plain] });
      } catch (e) {
        return flash(e === "changed-on-disk" ? "⚠ The note changed on disk; nothing was saved. Try again." : `⚠ ${e}`);
      }
      if (r == null) return;
      takeWritten(note, r, c.line);
      c.plain = plain;
      if (stateOf(t).doc.toString() === plain) t.dirty = false;
      flash("🔒 Saved and locked.");
    });
  }

  /** Space n Q: show the locked heading at the cursor decrypted, in its own tab (never in the note's buffer); :w re-locks it. */
  async function cryptView() {
    const line = inFile() ? ed.headingAtCursor(view.state) : -1;
    if (line < 0) return flash("Open a note and put the cursor on a locked heading first.");
    const ct = findCryptTab(tabs, tab.path!, line);
    if (ct?.dirty) return show(tabs.indexOf(ct)); // unsaved edits there: don't replace them with the disk's text
    const plain = await withPass<string>("crypt_unlock", { text: view.state.doc.toString(), line });
    if (plain == null) return;
    const title = view.state.doc.line(line + 1).text.replace(/^\*+\s+/, "").replace(/\s+:[\w@#%:]+:\s*$/, "");
    await openReport(ct?.key ?? cryptKey(tabs, tab.path!, line), `🔓 ${title}`, plain, undefined, { path: tab.path!, line, plain });
  }

  function atCursor(op: string, arg?: number) {
    const loc = editorLoc();
    if (!loc) return flash("Open a note and put the cursor on a task first.");
    return Promise.resolve(taskOps[op](loc, undefined, arg)).then(() => {
      if (tab === fileTab(loc.path)) ed.updateCookies(view);
    });
  }

  async function goToHeading() {
    if (!inFile()) return flash("Open a note first.");
    const hs = ed.headings(view.state);
    if (!hs.length) return flash("This note has no headings.");
    const h = await pick({ prompt: "Go to heading", items: hs.map((h) => ({ label: `${"  ".repeat(h.level - 1)}${h.text}`, value: h })) });
    if (h) await openFile(tab.path!, h.line);
  }

  /** Jump to any heading of any note (leader `n H`). */
  async function goToHeadingAnywhere() {
    const targets = (await call<Target[]>("org_targets")).filter((t) => t.line != null);
    if (!targets.length) return flash("No headings in any note.");
    const t = await pick({ prompt: "Go to heading in any note", items: targets.map((t) => ({ label: t.label, value: t })) });
    if (t) await openFile(t.path, t.line!);
  }

  /** Sort the children of the heading at the cursor (top-level headings above the first one). */
  async function sortHeadings() {
    if (!inFile()) return flash("Open a note first.");
    const by = await pick({ prompt: "Sort headings by", items: ["title", "priority", "status", "scheduled", "deadline"] });
    if (by == null) return;
    const dir = await pick({ prompt: `Sort by ${by}`, items: [{ label: "Ascending", value: "" }, { label: "Descending", value: "-" }] });
    if (dir == null) return;
    const line = curLine0();
    await toFile(tab.path!, (text) => call("org_sort", { text, line, key: by + dir }));
  }

  async function insertTable() {
    if (!inFile()) return flash("Open a note first.");
    const s = await tableDialog!.open();
    if (s) ed.insertTable(view, s.cols, s.rows, s.header);
  }

  /** The formula dialog for the table at the cursor (Space T f, the toolbar's "Formulas…"). */
  async function tableFormulas() {
    const t = inFile() && ed.tableFormulas(view);
    if (!t) return flash("Put the cursor in a table first.");
    const fm = await formulaDialog!.open(t);
    if (fm != null) ed.setTableFormulas(view, fm);
    view.focus();
  }
  ed.tableHooks.formulas = tableFormulas;

  async function insertCodeBlock() {
    if (!inFile()) return flash("Open a note first.");
    const lang = await pick({ prompt: "Code block language", items: ["python", "javascript", "typescript", "rust", "shell", "sql", "json", "yaml", "html", "css", "go", "java", "c", "elisp", "text"], allowCustom: true });
    if (lang != null) ed.insertBlock(view, "src", lang === "text" ? "" : lang);
  }

  async function insertWebLink() {
    if (!inFile()) return flash("Open a note first.");
    const sel = ed.lineSelection(view); // a one-line selection becomes the link text
    const url = await ask("Link address (URL)");
    if (!url) return;
    const desc = await ask("Link text (optional)", sel?.text);
    if (desc == null) return;
    if (sel) ed.replaceRange(view, sel.from, sel.to, linkFor(url, desc));
    else ed.insertText(view, linkFor(url, desc));
    view.focus();
  }

  /** Space i U: the clipboard URL (else one asked for) as [[url][page title]]; a bare [[url]] when the title can't be fetched. */
  async function insertTitledLink() {
    if (!inFile()) return flash("Open a note first.");
    const link = await clipLink();
    if (link) ed.insertText(view, link);
    view.focus();
  }

  /** Code (note path, language, exact text) the user agreed to run this session; changed code asks again. */
  const babelOk = new Set<string>();
  /** Ctrl+Enter / Space i r in a #+begin_src block, on a #+CALL: line or in an inline src_ / call_ form: run it (`runAt` the cursor). Elsewhere:
   *  false, so Ctrl+Enter keeps its default. */
  function runBlock() {
    const pos = () => view.state.selection.main.head;
    if (!inFile() || !babelJob(view.state.doc.toString(), pos(), tab.path!.replace(/[\\/][^\\/]*$/, ""))) return false;
    return runAt(pos);
  }

  /** Whether LANG is listed under “Run code blocks” (babel_languages). */
  const langOk = (lang: string) => ((cfg.config.babel_languages ?? []) as string[]).some((l) => l.trim().toLowerCase() === lang.toLowerCase());

  /** Asks before running CODE (WHAT: how the prompt names it, DIR: its :dir, STDIN: its input) unless KEY was agreed
   *  this session; :eval query (EV) always asks and is never remembered. False: cancelled. */
  async function agreed(path: string, key: string, what: string, dir: string, code: string, stdin: string | undefined, ev: string): Promise<boolean> {
    if (ev !== "query" && babelOk.has(key)) return true;
    const go = await pick({ prompt: `Run ${what} in ${path.replace(/[\\/][^\\/]*$/, "")}${dir ? "/" + dir : ""}? It runs as you, with a 10 s limit:`, body: (code || "(empty)") + (stdin != null ? `\n\n― its input (:stdin) ―\n${stdin}` : ""), items: [{ label: "Run", value: true }, { label: "Cancel", value: false }] });
    view.focus();
    if (go !== true) return false;
    if (ev !== "query") babelOk.add(key);
    return true;
  }

  /** Run the block or #+CALL: line at POS() (only languages in babel_languages) with its `:var`s and put its output
   *  in the #+RESULTS: under it, one undo step. A `:var` naming a block without results runs that block first. POS is
   *  asked again after the run, so a batch re-finds its block by index. BATCH (run all): LABEL prefixes messages,
   *  `:eval no` and a named block already run in DONE are skipped quietly, and a cancel counts as a failure. */
  async function runAt(pos: () => number, batch?: { label: string; done: Set<string> }): Promise<"ran" | "cached" | "skipped" | "failed"> {
    // text and note of the current doc, rebuilt only when the (immutable) doc changed
    let sd: typeof view.state.doc | undefined, st = "", sn = noteArgs("");
    const snap = () => { if (sd !== view.state.doc) { sd = view.state.doc; st = sd.toString(); sn = noteArgs(st); } return { text: st, note: sn }; };
    const at = () => { const p = pos(); if (p < 0) return null; const { text, note } = snap(); return babelJob(text, p, tab.path!.replace(/[\\/][^\\/]*$/, ""), note); };
    const path = tab.path!, pre = batch?.label ?? "", fail = (m: string) => (flash(pre + m), "failed" as const);
    for (let dep = true; dep; ) {
      const job = at();
      if (!job) return batch ? fail("the block is gone; stopped.") : "failed";
      if ("error" in job) return fail(job.error);
      const run = "need" in job ? job.need : job, { src } = run;
      dep = "need" in job;
      if (batch && !dep && run.name && batch.done.has(run.name)) return "skipped"; // already ran as a :var dependency
      const lang = src.lang.toLowerCase(), what = `${dep ? `“${run.name}” (a :var needs its results first)` : `this ${src.lang} block`}`;
      const args = jobArgs(snap().text, run, snap().note), ev = evalMode(args);
      if (ev === "no") return batch && !dep ? "skipped" : fail(`${dep ? `“${run.name}”` : "This block"} has :eval no, so it doesn't run.`);
      if (lang === "mermaid") return fail("Mermaid blocks don't run: the diagram shows under the block.");
      if (!langOk(lang))
        return fail(`${src.lang ? `${src.lang} blocks` : "Blocks without a language"} don't run: list ${lang || "sh"} under “Run code blocks” in Settings (Space f c).`);
      const dir = args.dir?.trim() ?? "";
      const table = resultsTable(args) || run.header != null; // :results table, or a :var table's header to put back
      // :results file: the code gets the checked absolute path as `file`, the result links it (relative to the note's folder)
      const ft = fileTarget(args), fp = typeof ft === "string" ? await call<{ path: string; exists: boolean }>("babel_file", { note: path, rel: ft }).catch((e) => String(e)) : null;
      if (ft && typeof ft === "object") return fail(ft.error);
      if (typeof fp === "string") return fail(fp);
      const vs = fp ? withFile(run.vars, fp.path) : run.vars;
      const body = wrapCode(run.code, args), key = `${path}\n${lang}\n${dir}\n${body}`, code = valueCode(src.lang, body, args.results, varsFor(src.lang, vs), table); // :noweb expanded, so an edited <<ref>> asks again
      // :cache yes (not on a #+CALL: line or inline, nor :results silent / none, which keep no results): unchanged → no run.
      const cache = args.cache?.trim().toLowerCase() === "yes" && run.at === src && !run.inline && (dep || !["silent", "none"].includes(resultsMode(args)));
      const old = cache ? resultsAt(snap().text, src.end)?.hash : undefined, hash = cache ? await cacheKey(run.code, run.vars, args, run.stdin) : "";
      if (cache && !dep && old === hash) { flash(pre + "Cached (unchanged)."); return "cached"; }
      if (!(await agreed(path, key, what, dir, code, run.stdin, ev))) return batch ? fail("cancelled; stopped.") : "failed";
      flash(`${pre}Running ${dep ? `“${run.name}”` : `the ${src.lang} block`}…`);
      const r = await call<{ output: string; exit: number | null }>("babel_run", { note: path, dir, lang: src.lang, code, stdin: run.stdin ?? null });
      // :post NAME(x=*this*): NAME runs on the result (then its own :post), and its output is the result; when one
      // can't run, fails or is cancelled, the result before it is written (no cache hash) and the error shows.
      let postErr = "";
      for (let a = args, chain = run.name ? [run.name] : []; r.exit === 0 && a.post?.trim(); ) {
        const pj = postJob(snap().text, a.post, table ? tableOutput(r.output, run.header) ?? r.output : r.output, chain, path.replace(/[\\/][^\\/]*$/, ""), snap().note);
        if ("error" in pj) { postErr = pj.error; break; }
        const pa = jobArgs(snap().text, pj, snap().note), pev = evalMode(pa), pd = pa.dir?.trim() ?? "", pb = wrapCode(pj.code, pa), who = `:post “${pj.name}”`;
        const no = pev === "no" ? "has :eval no" : !langOk(pj.src.lang) ? `is ${pj.src.lang || "no"} code, not listed under “Run code blocks” in Settings` : "";
        if (no) { postErr = `${who} ${no}; the result is the block's own.`; break; }
        const pc = valueCode(pj.src.lang, pb, pa.results, varsFor(pj.src.lang, pj.vars), resultsTable(pa));
        if (!(await agreed(path, `${path}\n${pj.src.lang.toLowerCase()}\n${pd}\n${pb}`, `${who} on the result`, pd, pc, pj.stdin, pev))) { postErr = `${who} cancelled; the result is the block's own.`; break; }
        flash(`${pre}Running ${who}…`);
        const pr = await call<{ output: string; exit: number | null }>("babel_run", { note: path, dir: pd, lang: pj.src.lang, code: pc, stdin: pj.stdin ?? null });
        if (pr.exit !== 0) { postErr = `${who} ${pr.exit == null ? "was stopped" : `exited with ${pr.exit}`}; the result is the block's own.`; break; }
        r.output = pr.output;
        a = pa;
        chain = [...chain, pj.name];
      }
      // Edited or switched away while it ran: only write when POS still asks for the same run.
      const again = tab?.path === path ? at() : null, now = again && ("need" in again ? again.need : "src" in again ? again : null);
      if (!now || now.code !== run.code || now.src.lang !== src.lang || now.name !== run.name || varsFor(src.lang, now.vars) !== varsFor(src.lang, run.vars) || now.stdin !== run.stdin)
        return fail("The block changed while it ran; result not written.");
      if (run.name) batch?.done.add(run.name);
      // :results silent / none leave the note alone (a dependency always writes, or :var could never read it).
      const mode = dep ? "replace" : resultsMode(jobArgs(snap().text, now, snap().note));
      if (mode === "silent" || mode === "none") {
        if (postErr) return fail("⚠ " + postErr);
        flash(pre + resultsStatus(mode, r.exit, r.output));
        return r.exit === 0 ? "ran" : "failed";
      }
      if (r.exit === 0 && typeof ft === "string" && resultsFile(args) === "output") { // :results output file: stdout goes into :file, the result links it
        const e = await call("babel_write_file", { note: path, rel: ft, content: r.output }).then(() => "", (e) => String(e));
        if (e) return fail(e);
      }
      const t = table && r.exit === 0 && !fp ? tableOutput(r.output, now.header) : null; // anything else stays `: ` lines
      const link = r.exit === 0 && typeof ft === "string" ? ft : ""; // a failed run writes its output instead
      // Inline: one line after the form (no :wrap, table or append), else #+RESULTS: under the block / #+CALL: line.
      const { text: cur, note: cn } = snap(), ba = blockArgs(cur, now.src, cn);
      view.dispatch({ changes: now.inline ? inlineResult(cur, now.inline, r.output, link) : resultsChange(cur, now.at, t ?? r.output, now.name, mode === "append", resultsWrap(ba), r.exit === 0 && !postErr ? hash : "", t != null, link, now.header != null, resultsDrawer(ba)) });
      if (r.exit !== 0) return fail(`⚠ ${dep ? `“${run.name}”` : "The block"} ${r.exit == null ? "was stopped" : `exited with ${r.exit}`}.`);
      if (postErr) return fail("⚠ " + postErr);
      const made = !link || (await call<{ exists: boolean }>("babel_file", { note: path, rel: link }).then((f) => f.exists, () => false));
      flash(pre + (made ? (now.inline && !link && /\n\s*\S/.test(r.output.trim()) ? "Ran it; only the first output line fits inline." : "Ran the block.") : `⚠ Ran the block, but it didn't make ${link}.`));
    }
    return "ran";
  }

  /** Palette: run every code block and `#+CALL:` line of the note (SUBTREE: under the heading at the cursor) in order, like
   *  org-babel-execute-buffer / -subtree (mermaid and `:eval no` skipped); stops at the first that fails or is cancelled. */
  async function runAll(subtree: boolean) {
    if (!inFile()) return flash("Open a note first.");
    const path = tab.path!, all = runOrder(view.state.doc.toString()), r = subtree ? ed.narrowRange(view.state, view.state.selection.main.head) : null;
    if (subtree && !r) return flash("Put the cursor under a heading first.");
    const ks = all.flatMap((p, k) => (!r || (p >= r.from && p < r.to) ? [k] : []));
    if (!ks.length) return flash(`No code blocks to run in this ${subtree ? "subtree" : "note"}.`);
    const batch = { label: "", done: new Set<string>() }, n = { ran: 0, cached: 0 };
    let od: typeof view.state.doc | undefined, oo: number[] = [];
    const order = () => { if (od !== view.state.doc) { od = view.state.doc; oo = runOrder(view.state.doc.toString()); } return oo; }; // per doc version
    for (const k of ks) {
      const p = tab?.path === path ? order()[k] : undefined;
      if (p == null) return flash("The note changed; stopped running code blocks.");
      batch.label = `Block at line ${view.state.doc.lineAt(p).number}: `;
      const s = await runAt(() => order()[k] ?? -1, batch);
      if (s === "failed") return;
      if (s !== "skipped") n[s]++;
    }
    flash(`Ran ${n.ran} block${n.ran === 1 ? "" : "s"}${n.cached ? `, ${n.cached} cached` : ""}.`);
  }

  /** Palette: org-babel-tangle the note's (unsaved too) `:tangle` blocks into files beside it. Files whose content
   *  would change are listed first (Cancel preselected) and kept as `<file>.bak`. */
  async function tangleNote() {
    if (!inFile()) return flash("Open a note first.");
    const note = tab.path!, files = tangleFiles(view.state.doc.toString(), base(note));
    if ("error" in files) return flash(files.error);
    if (!files.length) return flash("No code blocks with :tangle in this note.");
    const lose = await call<string[]>("babel_tangle", { note, files, write: false });
    if (lose.length) {
      const go = await pick({ prompt: `Overwrite ${lose.length} changed file${lose.length > 1 ? "s" : ""}? Each is kept as <file>.bak first:`, body: lose.join("\n"), items: [{ label: "Cancel", value: false }, { label: "Overwrite", value: true }] });
      view.focus();
      if (go !== true) return;
    }
    await call("babel_tangle", { note, files, write: true });
    const n = files.reduce((a, f) => a + f.blocks, 0);
    flash(`Tangled ${n} block${n > 1 ? "s" : ""} to ${files.length} file${files.length > 1 ? "s" : ""}`);
  }

  /** The clipboard URL (else one asked for) as [[url][page title]], a bare [[url]] when the title can't be fetched; null if cancelled. */
  async function clipLink() {
    const clip = await navigator.clipboard.readText().catch(() => "");
    const url = asWebUrl(clip) ?? asWebUrl((await ask("Link address (http/https URL)", clip.trim().split(/\s/)[0])) ?? "");
    if (!url) return null;
    const title = await call<string>("fetch_title", { url }).catch((e) => (flash(`No page title: ${e}`), ""));
    return linkFor(url, title);
  }

  /** Alt+H/J/K/L act on the table when the cursor is in one, otherwise on headings. */
  const tableOr = (op: Parameters<typeof ed.tableOp>[1], other: () => unknown) => () => ed.tableOp(view, op) || other();
  const tableCmd = (op: Parameters<typeof ed.tableOp>[1]) => () => (inFile() && ed.tableOp(view, op)) || flash("Put the cursor in a table first.");
  let monoFont = $state(stored("mono-font", "0") === "1");

  /** The date prompt of `s` / `d`; N > 1 names the marked tasks it applies to. */
  const askDate = (kind: "SCHEDULED" | "DEADLINE", n = 1) =>
    datePick(kind === "SCHEDULED" ? `Schedule${n > 1 ? ` ${n} tasks` : ""} for` : `Due date${n > 1 ? ` for ${n} tasks` : ""}`, true, kind);
  const setDate = (loc: Loc, kind: string, input: string) => toFile(loc.path, (text) => call("org_planning", { text, line: loc.line, kind, input }));
  async function planDate(loc: Loc, kind: "SCHEDULED" | "DEADLINE") {
    const input = await askDate(kind);
    if (input != null) await setDate(loc, kind, input);
  }

  /** Move every overdue SCHEDULED task to one picked day, keeping time and repeater; one undo step (#599). */
  async function moveOverdue() {
    const due = await call<[string, number][]>("overdue_scheduled");
    if (!due.length) return flash("Nothing overdue.");
    const n = `${due.length} overdue task${due.length === 1 ? "" : "s"}`;
    const input = await datePick(`Move ${n} to`, false, "SCHEDULED", false);
    if (input == null) return;
    // bottom-up: the reschedule log adds lines, which would shift the later tasks of a file
    await recorded(async () => { for (const [path, line] of [...due].sort((a, b) => b[1] - a[1])) await edit({ path, line }, "move", `SCHEDULED ${input}`); });
    flash(`Moved ${n} — u (or Space n u) undoes.`);
  }

  /** Day plan (#1365): pick one of GS (asked when several) and an untimed task of DAY for it (AGENDA's, or an undated NEXT
   *  one from `todos`); it gets SCHEDULED at the gap start (to start + effort), its deadline untouched. One undo step. */
  async function planGap(day: string, gs: Gap[], agenda: AgendaItem[]) {
    if (!gs.length) return flash("No free gap");
    const g = gs.length === 1 ? gs[0] : ((await pick({ prompt: "Plan which free time?", items: gs.map((g) => ({ label: gapLabel(g), value: g })) })) as Gap | null);
    if (!g) return;
    const done = kw().done, isDone = (it: AgendaItem) => !!it.keyword && done.includes(it.keyword);
    const cs = candidates(agenda, await call<AgendaItem[]>("todos"), day, isDone, cfg.config.stuck_next_keywords ?? [], g);
    if (!cs.length) return flash("No untimed task to plan: schedule one for this day, or add a NEXT task");
    const it = (await pick({ prompt: `Plan ${gapLabel(g)}`, items: cs.map(({ it, fits }) => ({ label: it.title, value: it, dim: !fits,
      detail: [it.effort ? fmtEffort(it.effort) : "", fits ? "" : "too long", it.date === day ? "" : it.keyword ?? ""].filter(Boolean).join(" · ") })) })) as AgendaItem | null;
    if (it) await recorded(() => setDate(it, "SCHEDULED", `${day} ${stampFor(g, it.effort)}`).then(() => {}));
  }

  /** Park (`:someday:` tag), drop (CANCELLED) or split (prompt for a subtask title; added as last child) a stuck task (#1061, #1098) as one undo group; false if cancelled. */
  async function stuckApply(loc: Loc, a: StuckAction): Promise<boolean> {
    const h = await heading(loc);
    if (a === "split") {
      const t = (await ask("Subtask title"))?.trim();
      if (!t) return false;
      await recorded(() => edit(loc, "child", t));
      return true;
    }
    // A done keyword on a repeating task advances it, so end the series first (no-op without a repeater).
    if (a === "drop") await recorded(async () => { for (const k of ["SCHEDULED", "DEADLINE"]) await setDate(loc, k, "norepeat"); await edit(loc, "keyword", cancelKeyword(kw().done)!); });
    else if (h) await recorded(() => edit(loc, "tags", [...h.tags, "someday"].join(":")));
    return true;
  }

  /** Evening shutdown (#757): today's open scheduled/due tasks one keypress each (done, tomorrow, next week, a date, leave),
   *  each step one undo group; Esc stops (applied steps stay). Ends with a summary that can go into today's journal. */
  async function shutdown() {
    const t = new Date(), today = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const tasks = shutdownTasks(await call<AgendaItem[]>("agenda", { start: today, days: 1 }), kw().todo);
    if (!tasks.length) return flash("Nothing left for today.");
    const label = { done: "Done", tomorrow: "Tomorrow", week: "Next week", date: "Pick a date…", skip: "Leave it" };
    const keyOf = Object.fromEntries(Object.entries(shutdownKeys).map(([k, a]) => [a, k]));
    const items = (Object.keys(label) as ShutdownAction[]).map((a) => ({ label: `${keyOf[a]}  ${label[a]}`, value: a }));
    let done = 0, moved = 0, parked = 0, dropped = 0, stopped = false;
    for (const [i, it] of tasks.entries()) {
      const sm = stuckMenu(it.pushed, kw().done);
      const a: ShutdownAction | StuckAction | null = await pick({ prompt: `Shutdown ${i + 1}/${tasks.length}: ${it.title}`, items: [...items, ...sm.items], keys: { ...shutdownKeys, ...sm.keys }, hint: `${it.plan === "DEADLINE" ? "due" : "scheduled"} · ${rel(it.path)}` });
      if (!a) { stopped = true; break; }
      if (a === "skip") continue;
      if (a === "park" || a === "drop") {
        const loc = { path: it.path, line: it.line }, before = (await textOf(it.path)).split("\n").length;
        try {
          if ((await heading(loc))?.title !== it.title) { flash(`⚠ “${it.title}” changed meanwhile; skipped.`); continue; }
          if (!(await stuckApply(loc, a))) continue;
          if (a === "park") parked++; else if (a === "drop") dropped++;
        } catch (e) { flash(`⚠ ${e}; skipped.`); continue; }
        const delta = (await textOf(it.path)).split("\n").length - before;
        if (delta) for (const o of tasks.slice(i + 1)) if (o.path === it.path && o.line > it.line) o.line += delta;
        continue;
      }
      const input = a === "tomorrow" ? "tomorrow" : a === "week" ? "next week" : a === "date" ? await datePick(`Move “${it.title}” to`, false, it.plan, false) : null;
      if (a !== "done" && input == null) continue;
      const loc = { path: it.path, line: it.line }, before = (await textOf(it.path)).split("\n").length;
      try {
        if ((await heading(loc))?.title !== it.title) { flash(`⚠ “${it.title}” changed meanwhile; skipped.`); continue; }
        await recorded(() => (a === "done" ? edit(loc, "keyword", kw().done[0]) : edit(loc, "move", `${it.plan} ${input}`)));
        if (a === "done") done++; else moved++;
      } catch (e) { flash(`⚠ ${e}; skipped.`); continue; }
      // A done repeater can add log lines: keep the later tasks of this file on their headings.
      const delta = (await textOf(it.path)).split("\n").length - before;
      if (delta) for (const o of tasks.slice(i + 1)) if (o.path === it.path && o.line > it.line) o.line += delta;
    }
    const tc = await call<{ week: WeekDay[] }>("tc_dashboard").catch(() => ({ week: [] as WeekDay[] }));
    const sum = summarise(done, moved, worked(tc.week, today), parked, dropped);
    if (stopped) return flash(`Shutdown stopped: ${sum}`);
    if (!(await pick({ prompt: sum, items: [{ label: "Add to today's journal", value: true }, { label: "Close", value: false }] }))) return;
    const path: string = await call("capture_path", { file: journalFile(), journal: true });
    await recorded(() => toFile(path, (text) => call("capture_insert", { text, heading: null, entry: `* ${pad(t.getHours())}:${pad(t.getMinutes())} Shutdown: ${sum}` })));
    flash("Shutdown summary added to today's journal.");
  }

  /** Inbox: process (#1137): the open top-level inbox entries oldest first, one key each (see inbox.ts), each step one undo
   *  group; Esc stops. The list is re-read after every step (refiles and new keywords/dates move lines); a step that leaves
   *  the file as it was (a cancelled picker) stays on the entry. Ends with a summary that can go into today's journal. */
  async function processInbox() {
    const path: string = await call("capture_path", { file: cfg.config.inbox });
    const entries = async () => entryKeys(await call<{ title: string; line: number; keyword: string | null; tags: string[] }[]>("inbox_entries", { text: await textOf(path) }));
    const label = { today: "Today", tomorrow: "Tomorrow", date: "Pick a date…", refile: "Refile…", tags: "Tags…", park: "Park (someday)", drop: cancelKeyword(kw().done) ? "Drop (cancel)" : "Drop (archive)", skip: "Leave it" };
    const keyOf = Object.fromEntries(Object.entries(inboxKeys).map(([k, a]) => [a, k]));
    const items = (Object.keys(label) as InboxAction[]).map((a) => ({ label: `${keyOf[a]}  ${label[a]}`, value: a }));
    const n: InboxCounts = { scheduled: 0, refiled: 0, tagged: 0, parked: 0, dropped: 0 }, seen = new Set<string>();
    let left = (await entries()).filter((e) => !seen.has(e.key)), stopped = false;
    if (!left.length) return flash("Inbox is empty.");
    for (; left.length; left = (await entries()).filter((e) => !seen.has(e.key))) {
      const it = left[0], loc = { path, line: it.line };
      const a: InboxAction | null = await pick({ prompt: `Inbox ${seen.size + 1}/${seen.size + left.length}: ${it.title}`, items, keys: inboxKeys, hint: [it.keyword, ...it.tags.map((t) => `:${t}:`)].filter(Boolean).join(" ") || "note" });
      if (!a) { stopped = true; break; }
      if (a === "skip") { seen.add(it.key); continue; }
      const before = await textOf(path);
      try {
        if ((await heading(loc))?.title !== it.title) { flash(`⚠ “${it.title}” changed meanwhile; skipped.`); seen.add(it.key); continue; }
        if (a === "today" || a === "tomorrow" || a === "date") {
          const input = a === "date" ? await datePick(`Schedule “${it.title}” for`, false, "SCHEDULED", false) : a;
          if (input == null) continue;
          // a plain note becomes a task first, so it shows in the agenda
          await recorded(async () => { if (!it.keyword) await edit(loc, "keyword", kw().todo[0]); await setDate(loc, "SCHEDULED", input); });
        } else if (a === "refile") {
          const t = await askTarget([loc]);
          if (!t) continue;
          await recorded(() => refile(loc, t));
        } else if (a === "tags") await recorded(() => editTags(loc));
        else if (a === "drop" && !cancelKeyword(kw().done)) await recorded(() => archiveTask(loc));
        else await stuckApply(loc, a);
      } catch (e) { flash(`⚠ ${e}; skipped.`); seen.add(it.key); continue; }
      if ((await textOf(path)) === before) continue;
      seen.add(it.key);
      n[({ today: "scheduled", tomorrow: "scheduled", date: "scheduled", refile: "refiled", tags: "tagged", park: "parked", drop: "dropped" } as const)[a]]++;
    }
    const sum = summariseInbox(n);
    if (stopped) return flash(`Inbox stopped: ${sum}`);
    if (!(await pick({ prompt: sum, items: [{ label: "Add to today's journal", value: true }, { label: "Close", value: false }] }))) return;
    const t = new Date(), journal: string = await call("capture_path", { file: journalFile(), journal: true });
    await recorded(() => toFile(journal, (text) => call("capture_insert", { text, heading: null, entry: `* ${pad(t.getHours())}:${pad(t.getMinutes())} Inbox: ${sum}` })));
    flash("Inbox summary added to today's journal.");
  }

  /** Morning plan (#846), shutdown's twin: overdue, due-soon (3 days) and undated A/B tasks one keypress each (today,
   *  tomorrow, a date, leave); each sets SCHEDULED (any DEADLINE stays) as one undo group; Esc stops. */
  async function planDay() {
    const t = new Date(), today = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const q = (p: string) => call<AgendaItem[]>("search_todos", { query: `scheduled:none due:none blocked:no pri:${p} -tag:someday` });
    const [ag, a, b] = await Promise.all([call<AgendaItem[]>("agenda", { start: today, days: 4 }), q("a"), q("b")]);
    const tasks = planCandidates(ag, [...a, ...b], today, kw().todo);
    if (!tasks.length) return flash("Nothing to plan.");
    const label = { today: "Today", tomorrow: "Tomorrow", date: "Pick a date…", skip: "Leave it" };
    const keyOf = Object.fromEntries(Object.entries(morningKeys).map(([k, a]) => [a, k]));
    const items = (Object.keys(label) as MorningAction[]).map((a) => ({ label: `${keyOf[a]}  ${label[a]}`, value: a }));
    const why = { overdue: "overdue", soon: "due soon", undated: "no date" };
    let planned = 0, stopped = false;
    for (const [i, it] of tasks.entries()) {
      const sm = stuckMenu(it.pushed, kw().done);
      const a: MorningAction | StuckAction | null = await pick({ prompt: `Plan ${i + 1}/${tasks.length}: ${it.title}`, items: [...items, ...sm.items], keys: { ...morningKeys, ...sm.keys }, hint: `${it.label || why[it.why]} · ${rel(it.path)}` });
      if (!a) { stopped = true; break; }
      if (a === "skip") continue;
      if (a === "park" || a === "drop") {
        const loc = { path: it.path, line: it.line }, before = (await textOf(it.path)).split("\n").length;
        try {
          if ((await heading(loc))?.title !== it.title) { flash(`⚠ “${it.title}” changed meanwhile; skipped.`); continue; }
          if (!(await stuckApply(loc, a))) continue;
        } catch (e) { flash(`⚠ ${e}; skipped.`); continue; }
        const delta = (await textOf(it.path)).split("\n").length - before;
        if (delta) for (const o of tasks.slice(i + 1)) if (o.path === it.path && o.line > it.line) o.line += delta;
        continue;
      }
      const input = a === "date" ? await datePick(`Schedule “${it.title}” for`, false, "SCHEDULED", false) : a;
      if (input == null) continue;
      const loc = { path: it.path, line: it.line }, before = (await textOf(it.path)).split("\n").length;
      try {
        if ((await heading(loc))?.title !== it.title) { flash(`⚠ “${it.title}” changed meanwhile; skipped.`); continue; }
        await recorded(() => setDate(loc, "SCHEDULED", input));
        if (a === "today") planned++;
      } catch (e) { flash(`⚠ ${e}; skipped.`); continue; }
      // A new SCHEDULED line shifts the later tasks of this file.
      const delta = (await textOf(it.path)).split("\n").length - before;
      if (delta) for (const o of tasks.slice(i + 1)) if (o.path === it.path && o.line > it.line) o.line += delta;
    }
    const [now, tc, done] = await Promise.all([call<AgendaItem[]>("agenda", { start: today, days: 1 }), call<{ week: WeekDay[] }>("tc_dashboard").catch(() => ({ week: [] as WeekDay[] })), doneSince(90).catch(() => [])]);
    const tot = estimates(done).total;
    const sum = planSummary(planned, shutdownTasks(now, kw().todo).reduce((s, x) => s + (x.effort ?? 0), 0), worked(tc.week, today).expected, tot.n >= 3 ? tot.spent / tot.est : null);
    if (stopped) return flash(`Plan stopped: ${sum}`);
    if (!(await pick({ prompt: sum, items: [{ label: "Add to today's journal", value: true }, { label: "Close", value: false }] }))) return;
    const path: string = await call("capture_path", { file: journalFile(), journal: true });
    await recorded(() => toFile(path, (text) => call("capture_insert", { text, heading: null, entry: `* ${pad(t.getHours())}:${pad(t.getMinutes())} Plan: ${sum}` })));
    flash("Plan added to today's journal.");
  }

  async function editTags(loc: Loc) {
    const h = await heading(loc);
    if (!h) return flash("Not on a task.");
    const tags = await pickTags(h.tags);
    if (tags) await edit(loc, "tags", tags.join(":"));
  }

  /** Toggle known or typed tags, starting from TAGS, until ✓ Done; null when cancelled. */
  async function pickTags(tags: string[]): Promise<string[] | null> {
    const all: string[] = await call("org_tags");
    const DONE = {};
    for (;;) {
      const names = [...new Set([...tags, ...all])];
      const v = await pick({
        prompt: `Tags: ${tags.length ? tags.join(", ") : "none"}`,
        items: [{ label: "✓ Done", value: DONE }, ...names.map((t) => ({ label: `${tags.includes(t) ? "☑" : "☐"} ${t}`, value: t }))],
        allowCustom: true,
        hint: "pick to toggle · type a new tag and press Ctrl+↵",
      });
      if (v == null) return null;
      if (v === DONE || v === "") return tags;
      const t = String(v).trim().replace(/\s+/g, "_");
      tags = tags.includes(t) ? tags.filter((x) => x !== t) : [...tags, t];
    }
  }

  /** `+ tag` / `- tag` for a bulk `#` on LOCS (#638): add any known or typed tag to all, or remove one some of them have. */
  async function askTagChange(locs: Loc[]): Promise<TagChange | null> {
    const own = [...new Set((await Promise.all(locs.map(heading))).flatMap((h) => h?.tags ?? []))];
    const all: string[] = await call("org_tags");
    const v = await pick({
      prompt: `Tags of ${locs.length} tasks`,
      items: [...own.map((tag) => ({ label: `- ${tag}`, value: { add: false, tag }, detail: "remove from all" })),
        ...[...new Set([...own, ...all])].map((tag) => ({ label: `+ ${tag}`, value: { add: true, tag }, detail: "add to all" }))],
      allowCustom: true,
      hint: "type +tag or -tag and press Ctrl+↵",
    });
    if (v == null || typeof v !== "string") return v;
    const tag = v.trim().replace(/^[+-]\s*/, "").replace(/\s+/g, "_");
    return tag ? { add: !/^-/.test(v.trim()), tag } : null;
  }

  /** Pick a move target, leaving out the headings at SKIP. */
  async function askTarget(skip: Loc[]): Promise<Target | null> {
    const targets: Target[] = await call("org_targets");
    return pick({
      prompt: skip.length > 1 ? `Move ${skip.length} tasks to…` : "Move to…",
      items: targets.filter((x) => !skip.some((l) => x.path === l.path && x.line === l.line)).map((x) => ({ label: x.label, value: x })),
      hint: "a file puts it at the top level; a heading files it underneath",
    });
  }

  async function moveTask(loc: Loc) {
    const t = await askTarget([loc]);
    if (!t) return;
    await refile(loc, t);
    flash(`Moved to ${t.label}`);
  }

  async function refile(loc: Loc, t: Target) {
    if (t.path === loc.path) await toFile(loc.path, (text) => call("org_refile_same", { text, line: loc.line, dstLine: t.line }));
    else {
      const src = await textOf(loc.path);
      let newSrc = src;
      await toFile(t.path, async (dst) => {
        const [s, d] = await call<[string, string]>("org_refile", { src, line: loc.line, dst, dstLine: t.line });
        newSrc = s;
        return d;
      });
      await toFile(loc.path, async () => newSrc);
    }
  }

  /** Run F once per file on its outermost marked lines (so a batch keeps source order, #650). */
  async function fileMany(items: AgendaItem[], f: (path: string, lines: number[], text: string) => Promise<unknown>) {
    for (const path of [...new Set(orderForEdit(items).map((i) => i.path))]) {
      const text = await textOf(path);
      await f(path, outermost(text, items.filter((i) => i.path === path).map((i) => i.line)), text);
    }
  }

  /** A bulk op on marked tasks; the ops that prompt ask once (#638). False when cancelled or refused: nothing is written. */
  async function runMany(op: string, items: AgendaItem[], arg?: string) {
    const locs: Loc[] = items.map((it) => ({ path: it.path, line: it.line }));
    // STEP edits one task in its file's in-progress text, so each file is read and written once (#677)
    const orgEdit = (text: string, it: AgendaItem, o: string, value?: string): Promise<string> => call("org_edit", { text, line: it.line, op: o, value });
    let step: ((text: string, it: AgendaItem) => Promise<string>) | undefined =
      op === "later" || op === "earlier" ? (text, it) => orgEdit(text, it, "shift", `${dateKind(it)} ${op === "later" ? 1 : -1}`)
      : op === "priority-up" || op === "priority-down" ? (text, it) => orgEdit(text, it, "priority-cycle", op === "priority-up" ? "1" : "-1")
      : op === "keyword" ? (text, it) => orgEdit(text, it, "keyword", String(arg ?? ""))
      : undefined;
    if (op === "schedule" || op === "deadline") {
      const kind = op === "schedule" ? "SCHEDULED" : "DEADLINE", input = await askDate(kind, items.length);
      if (input == null) return false;
      step = (text, it) => call("org_planning", { text, line: it.line, kind, input });
    } else if (op === "tags") {
      const c = await askTagChange(locs);
      if (!c) return false;
      step = async (text, it) => {
        const h = await call<Parts | null>("org_heading", { text, line: it.line });
        return h ? orgEdit(text, it, "tags", tagChange(h.tags, c).join(":")) : text;
      };
    } else if (op === "move") {
      const t = await askTarget(locs);
      if (!t) return false;
      const keep = new Set<string>();
      for (const p of new Set(locs.map((l) => l.path)))
        for (const line of outermost(await textOf(p), locs.filter((l) => l.path === p).map((l) => l.line))) keep.add(markKey({ path: p, line }));
      items = items.filter((it) => keep.has(markKey(it)));
      // the target file's own marks go first: cutting them shifts the target line the other files then use (#662)
      const own = items.filter((it) => it.path === t.path).map((it) => it.line);
      let dstLine = t.line;
      await recorded(async () => {
        if (own.length) await toFile(t.path, async (text) => {
          const [s, d] = await call<[string, number | null]>("org_refile_same_many", { text, lines: own, dstLine });
          return (dstLine = d, s);
        });
        await fileMany(items.filter((it) => it.path !== t.path), (path, lines, text) => toFile(t.path, async (dst) => {
          const [s, d] = await call<[string, string]>("org_refile_many", { src: text, lines, dst, dstLine });
          return (await toFile(path, async () => s), d);
        }));
      });
      return true;
    } else if (op === "archive") {
      await recorded(() => fileMany(items, (path, lines, text) => toFile(path + "_archive", async (dst) => {
        const [s, d] = await call<[string, string]>("org_archive_many", { src: text, lines, dst, srcPath: path });
        return (await toFile(path, async () => s), d);
      })));
      return true;
    }
    if (op === "done" || op === "column") {
      const k = kw(), tg = bulkTargets(op, items.map((x) => x.keyword), arg, k.todo, k.done), ts = new Map(items.map((it, i) => [markKey(it), tg[i]]));
      step = async (text, it) => { const t = ts.get(markKey(it)); return t ? orgEdit(text, it, "keyword", t) : text; };
    }
    const f = step;
    await recorded(async () => {
      if (!f) for (const it of orderForEdit(items)) await taskOps[op]({ path: it.path, line: it.line }, it, arg);
      else for (const [path, its] of byFile(items)) await toFile(path, async (text) => { for (const it of its) text = await f(text, it); return text; });
    });
    return true;
  }

  /** Insert copies of the subtree at LOC after it, each with its dates moved one more step (org-clone-subtree-with-time-shift); `u` undoes. */
  async function cloneTask(loc: Loc) {
    if (!(await heading(loc))) return flash("Not on a task.");
    const n = await ask("Number of copies", "1");
    if (!n?.trim()) return;
    const step = await ask("Shift each copy by", "+1w", "+1d, +2w, +1m or +1y");
    if (!step?.trim()) return;
    await toFile(loc.path, (text) => call("org_clone", { text, line: loc.line, n: Math.max(0, Math.trunc(Number(n)) || 0), step }));
    flash(`Cloned ${n.trim()}× shifting by ${step.trim()}`);
  }

  /** Copy the subtree at LOC under a picked file/heading (org-refile-copy); only the destination is written, so `u` undoes it. */
  async function copyTask(loc: Loc) {
    const targets: Target[] = await call("org_targets");
    const t: Target | null = await pick({ prompt: "Copy to…", items: targets.map((x) => ({ label: x.label, value: x })), hint: "a file puts the copy at the top level; a heading files it underneath" });
    if (!t) return;
    if (t.path === loc.path) await toFile(loc.path, (text) => call("org_refile_copy_same", { text, line: loc.line, dstLine: t.line }));
    else {
      const src = await textOf(loc.path);
      await toFile(t.path, (dst) => call("org_refile_copy", { src, line: loc.line, dst, dstLine: t.line }));
    }
    flash(`Copied to ${t.label}`);
  }

  async function archiveTask(loc: Loc) {
    const src = await textOf(loc.path);
    let newSrc = src;
    await toFile(loc.path + "_archive", async (dst) => {
      const [s, d] = await call<[string, string]>("org_archive", { src, line: loc.line, dst, srcPath: loc.path });
      newSrc = s;
      return d;
    });
    await toFile(loc.path, async () => newSrc);
    flash(`Archived to ${base(loc.path)}_archive`);
  }

  /** Archive every done subtree of the open note; one `u` restores both files. */
  async function archiveDone() {
    if (!inFile()) return flash("Open a note first.");
    const path = tab.path!, src = await textOf(path);
    let newSrc = src, n = 0;
    await recorded(async () => {
      await toFile(path + "_archive", async (dst) => {
        let d: string;
        [newSrc, d, n] = await call<[string, string, number]>("org_archive_done", { src, dst, srcPath: path });
        return d;
      });
      await toFile(path, async () => newSrc);
    });
    flash(n ? `Archived ${n} done task${n === 1 ? "" : "s"} to ${base(path)}_archive` : "No done tasks in this note.");
  }

  async function newTask(scheduled = "") {
    const files = (await call<string[]>("list_files")).map(rel);
    const inbox = cfg.config.inbox;
    await taskDialog!.open({ files: [inbox, ...files.filter((f) => f !== inbox)], scheduled }, async (spec) => {
      const entry: string = await call("task_entry", { title: spec.title, priority: spec.priority, tags: spec.tags, scheduled: spec.scheduled, deadline: spec.deadline });
      const path: string = await call("capture_path", { file: spec.file });
      await recorded(() => toFile(path, (text) => call("capture_insert", { text, heading: null, entry })));
      flash(`✓ Added “${spec.title}” to ${spec.file}`);
      reload++;
    });
  }

  type Tpl = { key: string; name: string; file: string; heading: string | null; datetree?: boolean; body: string };
  const tplItems = (tpls: Tpl[]) => tpls.map((t) => ({ label: `${t.key}  ${t.name}`, detail: t.file || cfg.config.inbox, value: t }));

  /** Capture with a template (settings or templates folder): ask its prompts, file it, open at %?. */
  async function captureTemplate() {
    const tpls = await call<Tpl[]>("capture_templates");
    if (!tpls.length) return flash("No capture templates: add [[templates]] to config.toml (Space f C) or .org files in notes/templates/.");
    const t: Tpl | null = await pick({ prompt: "Capture with template", items: tplItems(tpls) });
    if (t) await fileTemplate(t);
  }

  /** Quick capture: a task, or a template if there are any. HIDDEN: the window was hidden, so hide it again.
   *  PRE (a margin://capture link): its template, else the picker, with the prefill kept. */
  async function capture(hidden: boolean, pre?: Prefill) {
    const tpls = await call<Tpl[]>("capture_templates");
    const t: Tpl | "task" | null = (pre && prefillTemplate(tpls, pre)) || (tpls.length ? await pick({ prompt: "Capture", items: [{ label: "Task", detail: cfg.config.inbox, value: "task" }, ...tplItems(tpls)] }) : "task");
    if (t === "task") await newTask();
    else if (t) await fileTemplate(t, hidden, pre);
    if (hidden) await getCurrentWindow().hide();
  }

  /** Ask template BODY's prompts: %^{Name} as text (clip-link from the clipboard), %^t / %^T with the date picker
   *  (asked again while unreadable), %^g with the tag picker. Null when one is cancelled. */
  async function askPrompts(body: string, pre?: Prefill): Promise<Record<string, string> | null> {
    const answers: Record<string, string> = {};
    const prompts = await call<{ name: string; kind: string }[]>("template_prompts", { body });
    const given = pre ? prefillAnswers(prompts.filter((p) => p.kind === "text").map((p) => p.name), pre) : {};
    for (const p of prompts) {
      let a: string | null;
      if (p.kind === "tags") a = (await pickTags([]))?.join(":") ?? null;
      else if (p.kind === "text") a = p.name in given ? await ask(p.name, given[p.name]) : p.name === "clip-link" ? await clipLink() : await ask(p.name);
      else while ((a = await datePick(p.kind === "date" ? "Date" : "Date and time", false, undefined, false)) != null && (await call<string>("date_preview", { input: a })).startsWith("✗"));
      if (a == null) return null;
      answers[p.name] = a;
    }
    return answers;
  }

  /** File template T; HIDDEN (quick capture from a hidden window): don't open the file, just flash. */
  async function fileTemplate(t: Tpl, hidden = false, pre?: Prefill) {
    const s = view.state.selection.main;
    let selection = !hidden && inFile() ? view.state.sliceDoc(s.from, s.to) : "";
    const silent = pre && silentAnswers(!!cfg.config.deep_link_silent, await call("template_prompts", { body: t.body }), pre);
    const answers = silent || (await askPrompts(t.body, pre));
    if (!answers) return;
    const path: string = await call("capture_path", { file: t.file || cfg.config.inbox });
    // %a / %f: where the capture started, read from the open buffer (no :ID: is added to it).
    const src = !hidden && inFile() ? tab.path! : "";
    let link = src ? hereLink(path, src, view.state.doc.toString(), curLine0(), [...(kw().todo ?? []), ...(kw().done ?? [])]) : "";
    if (pre) ({ selection, link } = prefillVars(pre)); // a margin://capture link replaces where the capture started
    const file = src.split(/[\\/]/).pop() ?? "";
    let at = [0, 0];
    await recorded(() =>
      toFile(path, async (text) => {
        const [next, line, col] = await call<[string, number, number]>("capture_template", { text, heading: t.heading ?? null, body: t.body, answers, selection, link, file, datetree: !!t.datetree });
        at = [line, col];
        return next;
      }),
    );
    if (!hidden) {
      await openFile(path, at[0]);
      view.dispatch({ selection: { anchor: view.state.doc.line(at[0] + 1).from + at[1] }, scrollIntoView: true });
    }
    flash(`✓ Captured “${t.name}” to ${rel(path)}`);
  }

  /** Fetch the [[feeds]] and file their new items (one undo group, none when QUIET: a background run must not join or add one); they count as seen only once filed. */
  async function fetchFeeds(quiet = false) {
    if (!cfg.config.feeds?.length) return quiet || flash("No feeds yet: add RSS or Atom URLs in Settings → Feeds.");
    if (!quiet) flash("Fetching feeds…");
    type Fetched = { items: { file: string; heading: string; entry: string }[]; seen: Record<string, string[]>; errors: string[] };
    const r = await call<Fetched>("fetch_feeds");
    const run = async () => {
      for (const file of new Set(r.items.map((i) => i.file))) {
        const path: string = await call("capture_path", { file });
        await toFile(path, async (text) => {
          for (const i of r.items) if (i.file === file) text = await call("capture_insert", { text, heading: i.heading, entry: i.entry });
          return text;
        }, !quiet);
      }
    };
    await (quiet ? run() : recorded(run));
    await call("mark_feeds_seen", { seen: r.seen });
    const n = r.items.length;
    if (quiet && !n && !r.errors.length) return;
    flash(`${n ? `✓ ${n} new item${n === 1 ? "" : "s"}` : "No new items"}${r.errors.length ? ` · ⚠ ${r.errors.join("; ")}` : ""}`);
  }

  let feedsBusy = false, feedsTried = 0, feedsFlashed = 0;
  /** The minute tick's background fetch: when `feeds_auto_hours` is up, nothing is open and none runs; a failure waits for the next interval. */
  async function autoFeeds() {
    const h = cfg?.config?.feeds_auto_hours;
    if (feedsBusy || !h || picker?.isOpen() || menu?.isOpen() || taskDialog?.isOpen() || tableDialog?.isOpen() || formulaDialog?.isOpen() || drill?.isOpen() || metrics?.isOpen() || whatsNewDlg?.isOpen() || rhythm?.isOpen() || activity?.isOpen()) return;
    const last = await call<number | null>("feeds_last");
    if (!feedsDue(Math.max(last ?? 0, feedsTried / 1000), h, Date.now() / 1000)) return;
    feedsBusy = true;
    try {
      const targets: string[] = await Promise.all([...new Set((cfg.config.feeds ?? []).map((f: { file: string }) => f.file))].map((file) => call<string>("capture_path", { file })));
      if (feedsBlocked(targets, tabs.flatMap((t) => (t.kind === "file" && t.path ? [t.path] : [])))) return;
      feedsTried = Date.now();
      await fetchFeeds(true);
    } catch (e) { if (Date.now() - feedsFlashed > 864e5) (feedsFlashed = Date.now(), flash(`⚠ feeds: ${e}`)); } finally { feedsBusy = false; }
  }

  /** Recurring ledger entries (#1182): once per day and whenever the rules change, file what is due into the inbox for review or the ledger. */
  let recurringDone = "";
  async function autoRecurring() {
    const c = cfg?.config;
    const key = JSON.stringify([new Date().toDateString(), c?.ledger_recurring, c?.ledger_review_recurring]);
    if (!c?.ledger_recurring?.length || key === recurringDone) return;
    recurringDone = key;
    const [ledger, inbox] = await Promise.all([call<string>("capture_path", { file: c.ledger_file }), call<string>("capture_path", { file: c.inbox })]);
    type Due = { entries: string[]; review: boolean; errors: string[]; marks: Record<string, string> };
    const r = await call<Due>("ledger_recurring", { ledger: await textOf(ledger), inbox: await textOf(inbox) });
    if (r.entries.length) await toFile(r.review ? inbox : ledger, (text) => call("ledger_recurring_file", { text, entries: r.entries, review: r.review }), false);
    await call("ledger_recurring_mark", { marks: r.marks });
    const n = r.entries.length, what = `${n} recurring ledger entr${n === 1 ? "y" : "ies"}`;
    if (r.errors.length) flash(`⚠ ${r.errors.join("; ")}`);
    else if (n) flash(r.review ? `✓ ${what} to review in the inbox: Ledger: accept import entry at cursor files one` : `✓ ${what} added to the ledger`);
  }

  async function insertDate() {
    if (!inFile()) return;
    const input = await datePick("Insert date", false, undefined, false);
    if (input == null) return;
    ed.insertText(view, await call("date_stamp", { input }));
    view.focus();
  }

  // ---------------------------------------------------------------- notes

  /** Jump between the footnote at the cursor and its definition; false when not on one. */
  function followFootnote() {
    const f = ed.followFootnote(view);
    if (f && !f.moved) flash(f.def ? `Nothing references fn:${f.label}` : `No definition for fn:${f.label}`);
    return !!f;
  }

  /** Open the note or heading with `:ID:` ID. */
  async function openId(id: string) {
    const n = (await call<NoteNode[]>("notes_nodes")).find((n) => n.id === id);
    return n ? openFile(n.path, n.line) : flash(`No note with id:${id}`);
  }

  async function followLink(target = ed.linkAtCursor(view)) {
    if (!target) return followFootnote() || flash("No link here.");
    target = expandLink(target, linkAbbrevs(view.state.doc.toString()));
    if (target.startsWith("id:")) return openId(target.slice(3));
    if (/^https?:\/\//.test(target)) return openUrl(target);
    // A bare `[[Goals]]` is a fuzzy link into this note first (anchor, #+NAME, heading), a file otherwise.
    const fz = fuzzyTarget(view.state.doc.toString(), target, [...(kw().todo ?? []), ...(kw().done ?? [])]);
    if (fz != null) { navMark(tab.path ?? "", fz); ed.recordJump(view); return jumpTo(view.state.doc.line(fz + 1).from); }
    const { file, search } = splitTarget(target);
    const dir = tab?.path ? tab.path.replace(/[\\/][^\\/]*$/, "") : cfg.notes;
    if (file) await openFile(/^([\\/]|[A-Za-z]:)/.test(file) ? file : resolvePath(dir, file, sep()));
    if (!search) return;
    const line = findTarget(view.state.doc.toString(), search, [...(kw().todo ?? []), ...(kw().done ?? [])]);
    if (line == null) return flash(`No match for "${search}" in ${tab?.title ?? "note"}`);
    if (!file) { navMark(tab.path ?? "", line); ed.recordJump(view); } // Ctrl+O comes back from an in-note link
    const pos = view.state.doc.line(line + 1).from;
    jumpTo(pos);
  }

  /** Show the target of the link at the cursor read-only beside the editor (#849); Enter there opens it, Esc closes. */
  async function peekLink(target = ed.linkAtCursor(view)) {
    if (!inFile()) return flash("Open a note first.");
    if (!target) return flash("No link here.");
    target = expandLink(target, linkAbbrevs(view.state.doc.toString()));
    const fz = fuzzyTarget(view.state.doc.toString(), target, [...(kw().todo ?? []), ...(kw().done ?? [])]);
    if (fz != null) { // a bare fuzzy link: peek the buffer at that line (1-based search = line number)
      const b = peekBuffer(view.state.doc.toString(), String(fz + 1), [...(kw().todo ?? []), ...(kw().done ?? [])]);
      if (b) return void (peek = { key: tab.key, path: tab.path ?? "", ...b });
    }
    const link = peekTarget(target);
    if (!link) return flash("Web links can't be peeked; Enter opens them.");
    // A note open with unsaved edits peeks from its buffer, not the disk (#871).
    if (!link.startsWith("id:")) {
      const { file, search } = splitTarget(link);
      const cur = tab.path ?? "", dir = cur.replace(/[\\/][^\\/]*$/, "");
      const path = !file ? cur : /^([\\/]|[A-Za-z]:)/.test(file) ? file : resolvePath(dir, file, sep());
      // A radio target (`::<<<Term>>>`) isn't a heading/id/line search, so the backend can't resolve it: always peek from the buffer.
      const radio = search.startsWith("<<<");
      const t = tabs.find((t) => t.kind === "file" && (t.dirty || radio) && t.path === path);
      if (radio && !t) return flash(`No match for "${search}"`);
      if (t) {
        const b = peekBuffer(stateOf(t).doc.toString(), search, [...(kw().todo ?? []), ...(kw().done ?? [])]);
        return b ? void (peek = { key: tab.key, path, ...b }) : flash(`No match for "${search}" in ${t.title}`);
      }
    }
    const r = await call<{ path: string; line: number; text: string }>("transclude_text", { link, props: null, from: tab.path });
    peek = { key: tab.key, ...r };
  }

  /** Peek the bibliography entry of the cite at the cursor (#1335); its `path` is `@key`, which Enter doesn't open. */
  function peekCite(c: { key: string; entry?: BibEntry }) {
    if (!c.entry) return flash(`@${c.key} is not in the bibliography`);
    const e = c.entry, text = [`* ${e.title || e.key}`, e.author, e.year, e.container].filter(Boolean).join("\n");
    peek = { key: tab.key, path: `@${c.key}`, line: 0, text: `${text}\n\n${citeText(e)}` };
  }

  function closePeek(open = false) {
    const p = peek;
    peek = null;
    if (open && p && !p.path.startsWith("@")) act(() => openFile(p.path, p.line));
    else view.focus();
  }

  /** Mounts the peek's read-only view and focuses it, so Esc and Enter reach the panel. */
  function peekView(el: HTMLElement, p: { path: string; text: string }) {
    const v = new EditorView({ parent: el, state: ed.peekState(p.text || "(empty)", { ...kw(), path: p.path }) });
    el.focus();
    return { destroy: () => v.destroy() };
  }

  $effect(() => { if (peek && peek.key !== tab?.key) peek = null; });

  async function noteItems() {
    const [files, nodes, t] = await Promise.all([call<string[]>("list_files"), call<NoteNode[]>("notes_nodes"), call<Record<string, string>>("note_titles")]);
    const titles = new Map(Object.entries(t));
    return { files, nodes, titles, sorted: orderNotes(files, recent, pinned) };
  }

  async function quickOpen() {
    const { files, nodes, titles, sorted } = await noteItems();
    const items = [
      ...sorted.map((p) => ({ label: `${pinned.includes(p) ? "★ " : ""}${titles.get(p) ?? niceName(p)}`, detail: rel(p), value: p as unknown })),
      ...nodes.filter((n) => n.line > 0).map((n) => ({ label: n.title, detail: `heading in ${rel(n.path)}`, value: n as unknown })),
    ];
    const r = await pick({ prompt: "Open a note — or type a title to create one", items, allowCustom: true, hint: "Ctrl+↵ creates a note with the typed title" });
    if (r == null || r === "") return;
    if (typeof r === "object") return openFile(r.path, r.line);
    if (files.includes(r)) return openFile(r);
    await createNote(r);
  }

  /** Pin or unpin the open note (#616). */
  function pinNote() {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const was = pinned.includes(tab.path!);
    savePinned(togglePin(pinned, tab.path!));
    flash(`${was ? "Unpinned" : "Pinned"} ${tab.title}`);
  }

  /** Pick one of the pinned notes that still exist, in pin order. */
  async function pinnedNotes() {
    const [files, t] = await Promise.all([call<string[]>("list_files"), call<Record<string, string>>("note_titles")]);
    const ps = pinned.filter((p) => files.includes(p));
    if (!ps.length) return flash("No pinned notes");
    const r = await pick({ prompt: "Pinned notes", items: ps.map((p) => ({ label: t[p] ?? niceName(p), detail: rel(p), value: p as unknown })) });
    if (r) await openFile(r as string);
  }

  const kwAll = () => [...(kw().todo ?? []), ...(kw().done ?? [])];

  /** Bookmark the cursor position under a name (Space m m); the same name replaces the old one. */
  async function addBookmarkHere() {
    if (!inFile()) return flash("Open a note first.");
    const path = tab.path!, line = curLine0(), text = view.state.doc.toString();
    const b0 = bookmarkAt("", path, text, line, kwAll());
    const name = (await ask("Bookmark name", b0.heading ? bareTitle(b0.heading) : tab.title))?.trim();
    if (!name) return;
    const had = bookmarks.some((b) => b.name === name);
    saveBookmarks(addBookmark(bookmarks, { ...b0, name }));
    flash(`${had ? "Replaced" : "Added"} bookmark ${name}`);
  }

  /** Pick a bookmark, resolved against its note's current text; stale ones (note, heading or line gone) are dimmed. */
  async function pickBookmark(prompt: string): Promise<{ b: Bookmark; line: number; stale: boolean } | null> {
    if (!bookmarks.length) return (flash("No bookmarks yet: Space m m adds one"), null);
    const items = await Promise.all(bookmarks.map(async (b) => {
      const r = resolveBookmark(b, await textOf(b.file).catch(() => null), kwAll());
      return { label: b.name, detail: `${rel(b.file)}${b.heading ? ` › ${bareTitle(b.heading)}` : `:${b.line + 1}`}${r.stale ? " (stale)" : ""}`, dim: r.stale, value: { b, ...r } as unknown };
    }));
    return pick({ prompt, items });
  }

  async function jumpBookmark() {
    const r = await pickBookmark("Jump to bookmark");
    if (!r) return;
    try { await openFile(r.b.file, r.line); } catch { return flash(`${rel(r.b.file)} is gone`); }
    if (r.stale) flash(r.b.heading ? `Heading "${bareTitle(r.b.heading)}" not found; jumped to the saved line` : "The saved line is past the end of the note");
  }

  async function deleteBookmark() {
    const r = await pickBookmark("Delete bookmark");
    if (!r) return;
    saveBookmarks(removeBookmark(bookmarks, r.b.name));
    flash(`Deleted bookmark ${r.b.name}`);
  }

  async function findOrphans() {
    const o = await call<[string, string][]>("notes_orphans");
    if (!o.length) return flash("No orphan notes");
    const r = await pick({ prompt: "Notes with no links in or out", items: o.map(([p, title]) => ({ label: title || niceName(p), detail: rel(p), value: p as unknown })) });
    if (r) await openFile(r as string);
  }

  /** Links that lead nowhere (#737); Enter opens the source at the link. */
  async function findBrokenLinks() {
    const o = await call<{ path: string; line: number; title: string; target: string; reason: string }[]>("notes_broken_links");
    if (!o.length) return flash("No broken links");
    const r = await pick({ prompt: "Broken links", items: o.map((b) => ({ label: `[[${b.target}]] · ${b.reason}`, detail: `${rel(b.path)}:${b.line + 1}`, value: b as unknown })) });
    if (r) { const b = r as (typeof o)[number]; await openFile(b.path, b.line); }
  }

  /** Web link checks of this session, by URL, so a rerun only checks new links (#1325). */
  const linkChecks = new Map<string, LinkStatus>();
  /** Space n W: check the web links in notes (#1325), 6 at a time, asking first above 200; lists dead and moved
   *  ones. Enter opens the note at the link, Ctrl+R rewrites a moved one via the text replace preview. */
  async function checkWebLinks() {
    const links = await call<WebLink[]>("notes_web_links");
    if (!links.length) return flash("No web links in notes");
    const todo = links.filter((l) => !linkChecks.has(l.url));
    if (todo.length > 200 && (await pick({ prompt: `Check ${todo.length} web links? Each linked host gets a request.`, items: [{ label: "Check them", value: true }, { label: "Cancel", value: null }] })) !== true) return;
    let stop = false, open = !!todo.length, n = 0;
    if (open) pick({ prompt: `Checking ${todo.length} web links…`, hint: "Esc stops; the links checked so far are listed", items: [{ label: "Stop", value: null }] }).then(() => { if (open) [stop, open] = [true, false]; });
    await pool(todo, 6, async (l) => {
      linkChecks.set(l.url, await call<LinkStatus>("link_status", { url: l.url }).catch((e) => ({ kind: "dead" as const, reason: String(e) })));
      flash(`Checked ${++n} of ${todo.length} web links`);
    }, () => stop);
    if (open) { open = false; picker!.close(); }
    const bad = failing(links, linkChecks);
    const unchecked = links.filter((l) => !linkChecks.has(l.url)).length;
    if (!bad.length) return flash(`All ${links.length - unchecked} checked web links work${unchecked ? `; ${unchecked} not checked` : ""}`);
    const r = await pick({ prompt: `Web links: ${bad.length} dead or moved of ${links.length}${unchecked ? ` (${unchecked} not checked)` : ""}`, hint: "Ctrl+R rewrites a moved link (preview first)", actions: { r: "rewrite" },
      items: bad.map((b) => ({ label: linkLabel(b.link, b.status), detail: `${rel(b.link.path)}:${b.link.line + 1}`, warn: b.status.kind === "dead", value: b as unknown })) });
    if (!r) return;
    const { action, value } = (typeof r === "object" && "action" in r ? r : { action: null, value: r }) as { action: string | null; value: (typeof bad)[number] };
    if (!action) return openFile(value.link.path, value.link.line);
    if (value.status.kind !== "moved") return flash("Only a moved link can be rewritten");
    await replaceInNotes(rewrite(value.link.url, value.status.to));
  }

  /** `:crypt:` headings whose body isn't locked (#1169); Enter opens the note at the heading. */
  async function findUnlockedCrypt() {
    const o = await call<{ path: string; line: number; title: string; text: string }[]>("notes_crypt_unlocked");
    if (!o.length) return flash("All :crypt: headings are locked");
    const r = await pick({ prompt: ":crypt: headings that aren't locked (Space n q locks one)", items: o.map((h) => ({ label: h.text, detail: `${rel(h.path)}:${h.line + 1}`, value: h as unknown })) });
    if (r) { const h = r as (typeof o)[number]; await openFile(h.path, h.line); }
  }

  /** Open tasks with open subtasks but no next action (#671). */
  async function stuckProjects() {
    const o = await call<{ path: string; line: number; title: string; open: number }[]>("org_stuck");
    if (!o.length) return flash("No stuck projects");
    const r = await pick({ prompt: "Stuck projects: no next action", items: o.map((s) => ({ label: s.title, detail: `${rel(s.path)} · ${s.open} open`, value: s as unknown })) });
    if (r) { const s = r as (typeof o)[number]; await openFile(s.path, s.line); }
  }

  /** Waiting for (#808): WAIT tasks by whom they wait on, with age and follow-up; Enter opens one. */
  async function waitingView() {
    const o = await call<Waiting[]>("waiting_for");
    if (!o.length) return flash("Nothing waiting: Space x W marks a task as waiting on someone.");
    const r = await pick({ prompt: "Waiting for", items: waitingRows(o, new Date().toLocaleDateString("sv-SE"), rel) });
    if (r) await openFile(...(r as [string, number]));
  }

  /** `:GOAL:` headings with their subtask progress and days to target (#739). */
  async function goalsView() {
    type G = { path: string; line: number; title: string; done: number; total: number; percent: number | null; days_left: number | null; bad_target: boolean; status: "on_track" | "at_risk" | null; spent: number };
    const o = await call<G[]>("org_goals");
    if (!o.length) return flash("No goals: tag a heading :GOAL:");
    const items = o.map((g) => ({ label: g.title, detail: `${g.total ? `${g.done}/${g.total} done (${g.percent}%)` : "no tasks"} · ${goalWhen(g)}${g.status ? ` · ${g.status == "at_risk" ? "at risk" : "on track"}` : ""}${g.spent ? ` · ${hm(g.spent / 60)} clocked` : ""} · ${rel(g.path)}`, warn: g.bad_target || (g.days_left ?? 0) < 0 || g.status == "at_risk", value: g as unknown }));
    const r = await pick({ prompt: "Goals", items });
    if (r) { const g = r as G; await openFile(g.path, g.line); }
  }

  /** Notes by last change, newest first (#619). */
  async function recentlyChanged() {
    const o = await call<[string, string, number][]>("notes_recent");
    if (!o.length) return flash("No notes");
    const now = Date.now() / 1000;
    const r = await pick({ prompt: "Recently changed notes", items: o.map(([p, title, t]) => ({ label: title || niceName(p), detail: `${rel(p)} · ${ago(t, now)}`, value: p as unknown })) });
    if (r) await openFile(r as string);
  }

  /** Space n *: opens a random note, older ones likelier; Space n Z lists notes untouched for a year (#758). */
  async function staleNotes(random: boolean) {
    const o = await call<[string, string, number][]>("notes_stale", { minAgeDays: random ? 0 : 365 });
    const now = Date.now() / 1000;
    if (random) { const p = pickStale(o.filter((n) => n[0] != tab?.path), now, Math.random()); return p ? openFile(p) : flash("No stale notes."); }
    if (!o.length) return flash("No stale notes.");
    const r = await pick({ prompt: "Stale notes", items: o.map(([p, title, t]) => ({ label: title || niceName(p), detail: `${rel(p)} · ${ago(t, now)}`, value: p as unknown })) });
    if (r) await openFile(r as string);
  }

  /** Space n V: the open note's git commits; pick one to see its diff against the buffer, then restore it (an undoable edit) or copy it (#768). */
  async function noteHistory() {
    if (!inFile()) return flash("Open a note first.");
    const t = tab, now = Date.now() / 1000;
    let revs: [string, number, string, number, number, string][];
    try { revs = await call("note_history", { path: t.path }); } catch (e) { return flash(`${e}`); }
    if (!revs.length) return flash("No commits touch this note yet.");
    const r = await pick({ prompt: "Note history", items: revs.map(([sha, time, subject, add, del, old]) => ({ label: subject || sha.slice(0, 8), detail: `${ago(time, now)} · +${add} −${del} · ${sha.slice(0, 8)}`, value: [sha, old] as unknown })) });
    if (!r || t !== tab) return;
    const [sha, old] = r as [string, string];
    const text: string = await call("note_version", { path: t.path, sha, old });
    const how = await pick({ prompt: `Version ${sha.slice(0, 8)}`, hint: "− now  + that version", body: lineDiff(view.state.doc.toString(), text) || "(same as now)", keys: { r: "restore", c: "copy" },
      items: [{ label: "Restore it into the editor (u undoes)", value: "restore" }, { label: "Copy its text", value: "copy" }] });
    if (how === "copy") return navigator.clipboard.writeText(text).then(() => flash(`Copied version ${sha.slice(0, 8)}`), () => flash("Couldn't copy to the clipboard."));
    if (how === "restore" && t === tab) { ed.applyText(view, text); flash(`Restored version ${sha.slice(0, 8)} (u undoes)`); }
  }

  /** Review the due `:drill:` flashcards of a deck (all, a note or a tag; #703, #1651); each grade writes the card's
   *  schedule to its drawer (undo: Space n u). */
  async function reviewDrill() {
    const t = new Date(), today = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const all = drillDecks(await call<Card[]>("drill_cards"), cfg.notes);
    if (!all[0].cards.length) return flash("No flashcards (tag a heading :drill:, its text is the answer)");
    // One note and no tags: every deck is "All", so there is nothing to pick.
    const deck = all.length <= 2 ? all[0] : await pick({ prompt: "Review a deck", items: all.map((d) => ({ label: d.label, value: d, detail: `${drillDue(d.cards, today).length} due of ${d.cards.length}` })) });
    if (!deck) return;
    // New cards reviewed today, per machine (not in the notes, #1651).
    const saved = JSON.parse(localStorage.getItem("drill-new") || "{}"), seen = new Set<Card>();
    let introduced = saved.date === today ? +saved.n || 0 : 0;
    const { cards, held } = capNew(drillDue(deck.cards, today), introduced, +(cfg?.config.drill_new_per_day ?? 20));
    const info = `${deck.label} · ${forecastLine(drillForecast(deck.cards, today), held)}`;
    if (!cards.length) return flash(`No flashcards due · ${info}${held ? ` · ${held} new held back until tomorrow` : ""}`);
    const { n, skipped, edit: card } = await drill!.open(cards, async (c, g) => {
      // The file may have changed since the cards were collected: only grade the same heading.
      if ((await heading(c))?.title !== c.title) return flash(`Skipped "${c.title}": the note changed`), false;
      const line = c.line, before = (await textOf(c.path)).split("\n").length;
      const ok = await recorded(() => edit(c, "prop", drillProps(drillGrade(c, g, today)))).then(() => true, (e) => (flash(`${e}`), false));
      // The first grade adds property lines: keep the later cards of this note on their headings.
      drillShift(all[0].cards, c.path, line, (await textOf(c.path)).split("\n").length - before);
      if (ok && !c.due && !seen.has(c)) seen.add(c), localStorage.setItem("drill-new", JSON.stringify({ date: today, n: ++introduced }));
      return ok;
    }, info, async (c) => {
      if ((await heading(c))?.title !== c.title) return flash(`Skipped "${c.title}": the note changed`), false;
      const before = (await textOf(c.path)).split("\n").length;
      const ok = await recorded(() => edit(c, "prop", drillBury(c, today)!)).then(() => true, (e) => (flash(`${e}`), false));
      drillShift(all[0].cards, c.path, c.line, (await textOf(c.path)).split("\n").length - before);
      return ok;
    });
    if (n || skipped) flash(`Reviewed ${n} card${n === 1 ? "" : "s"}${skipped ? `, skipped ${skipped}` : ""}`);
    if (card) await openFile(card.path, card.line);
  }

  /** Pick a tag used in notes, then a note or heading carrying it (#609). */
  async function browseTags() {
    const tags = await call<[string, number][]>("notes_tags");
    if (!tags.length) return flash("No tags in your notes");
    const tag = await pick({ prompt: "Browse notes by tag", hint: "Ctrl+R renames or merges the selected tag", actions: { r: "rename" }, items: tags.map(([t, n]) => ({ label: `${t} · ${n}`, value: t as unknown })) });
    if (tag?.action) return renameTag(tag.value);
    if (!tag) return;
    const hits = await call<[string, number, string][]>("notes_tagged", { tag });
    const r = await pick({
      prompt: `Tagged :${tag}:`,
      items: hits.map(([p, line, title]) => ({ label: title || niceName(p), detail: line ? `heading in ${rel(p)}` : rel(p), value: [p, line] as unknown })),
    });
    if (r) await openFile(...(r as [string, number]));
  }

  type TagRename = { places: number; notes: number; views: number; skipped: string[]; errors: string[]; copies: string | null };
  /** Rename tag OLD (picked if not given) across notes and saved views, or merge it into an existing tag (#785).
   *  Shows the count first; notes with unsaved edits are skipped, the changed notes' old copies go to .trash. */
  async function renameTag(old?: string) {
    old ??= (await pick({ prompt: "Rename or merge a tag", items: (await call<[string, number][]>("notes_tags")).map(([t, n]) => ({ label: `${t} · ${n}`, value: t as unknown })) })) ?? undefined;
    if (!old) return;
    const name = ((await ask(`Rename :${old}: to`, old, "an existing tag merges; letters, digits, _ @ # %")) ?? "").trim().replace(/^:+|:+$/g, "");
    if (!name || name === old) return;
    const skip = tabs.filter((t) => t.kind === "file" && t.dirty).map((t) => t.path!); // never overwrite unsaved edits
    const args = { old, new: name, skip };
    const s = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
    const p = await call<TagRename>("tag_rename", { ...args, apply: false }).catch((e) => (flash(`⚠ ${e}`), null));
    if (!p) return;
    const left = p.skipped.length ? `; skips ${p.skipped.map(rel).join(", ")} (unsaved edits: save them first)` : "";
    if (!p.places && !p.views) return flash(`Nothing to rename${left}`);
    const what = `${s(p.places, "tagged heading/file")} in ${s(p.notes, "note")}, ${s(p.views, "saved view")}`;
    const ok = await pick({ prompt: `Rename :${old}: to :${name}:? ${what}${left}`, hint: "old copies of the notes go to .trash", items: [{ label: "Rename", value: true }, { label: "Cancel", value: false }] });
    if (!ok) return;
    const r = await ownCfg(() => call<TagRename>("tag_rename", { ...args, apply: true })).catch((e) => (flash(`⚠ ${e}`), null));
    if (!r) return;
    if (r.views) cfg = await loadCfg();
    await retagTabs(old, name);
    syncFromDisk();
    const bad = [...r.skipped.map((x) => `skipped ${rel(x)}`), ...r.errors].join("; ");
    flash(`Renamed :${old}: to :${name}: in ${s(r.places, "place")} in ${s(r.notes, "note")} and ${s(r.views, "view")}${r.copies ? `; old copies in ${rel(r.copies)}` : ""}${bad ? `; ${bad}` : ""}`);
  }

  /** Undo a tag rename (#816): puts back the notes it changed that weren't edited since; saved views stay renamed. */
  async function undoTagRename() {
    type Undo = { folder: string; old: string; new: string; notes: number; secs: number };
    const items = (await call<(Undo & { kind: string })[]>("tag_renames")).map((u) => ({
      label: `${u.kind === "text" ? `“${u.old}” → “${u.new}”` : `:${u.old}: → :${u.new}:`} · ${u.notes} note${u.notes === 1 ? "" : "s"}`,
      detail: new Date(u.secs * 1000).toLocaleString(),
      value: u.folder as unknown,
    }));
    if (!items.length) return flash("No tag rename or text replace to undo");
    const folder = await pick({ prompt: "Undo a tag rename or text replace", hint: "notes edited since are left alone; saved views keep the new name", items });
    if (!folder) return;
    const skip = tabs.filter((t) => t.kind === "file" && t.dirty).map((t) => t.path!); // never overwrite unsaved edits
    const r = await call<{ restored: string[]; conflicts: string[]; errors: string[]; undo: string | null }>("tag_rename_undo", { folder, skip })
      .catch((e) => (flash(`⚠ ${e}`), null));
    if (!r) return;
    syncFromDisk();
    const left = r.conflicts.length ? `; left alone (edited since or unsaved): ${r.conflicts.map(rel).join(", ")}` : "";
    flash(`Restored ${r.restored.length} note${r.restored.length === 1 ? "" : "s"}${r.undo ? `; renamed versions in ${rel(r.undo)}` : ""}${left}${r.errors.length ? `; ${r.errors.join("; ")}` : ""}`);
  }

  type TextReplace = { hits: ReplaceHit[]; lines: number; notes: number; stale: string[]; skipped: string[]; errors: string[]; copies: string | null };
  /** Space n S: replace literal text in all notes after a preview of every changed line, each ticked until ↵
   *  unticks it (#872). Notes with unsaved edits are skipped; old copies go to .trash (undo like a tag rename). */
  async function replaceInNotes(pre?: [string, string]) {
    const find = pre ? pre[0] : await ask("Replace in all notes", "", "literal text on one line");
    if (!find) return;
    const repl = pre ? pre[1] : await ask(`Replace “${find}” with`, find);
    if (repl == null) return;
    const skip = () => tabs.filter((t) => t.kind === "file" && t.dirty).map((t) => t.path!); // never overwrite unsaved edits
    const s = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
    // The preview lists 298 hits at most, with lines/notes counting all; past 297 the apply is "all" (#902).
    const args = (caseOn: boolean, accept: [string, number, string][] | "all" | null) =>
      ({ find, replace: repl, opts: { case: caseOn, word, links }, skip: skip(), accept, limit: 298 });
    let caseOn = true, word = false, links = !!pre, p: TextReplace | null = null, off = new Set<string>(), at = 0;
    for (;;) {
      p ??= await call<TextReplace>("notes_replace", args(caseOn, null)).catch((e) => (flash(`⚠ ${e}`), null));
      if (!p) return;
      const left = p.skipped.length ? `; skips ${p.skipped.map(rel).join(", ")} (unsaved edits: save them first)` : "";
      if (!p.lines && !caseOn && !word && links) return flash(`No “${find}” in any note${left}`); // while a narrowing option is on, a toggle is offered
      const big = p.lines > 297; // the Picker lists 300: show a sample, apply to all
      const n = p.lines - off.size, notes = p.notes;
      const r = await pick({ prompt: `Replace “${find}” with “${repl}”: ${big ? `all ${s(n, "line")}` : `${s(n, "line")} of ${p.lines}`} in ${s(notes, "note")}${big ? "; only the first 297 are listed, so lines can't be unticked" : ""}${left}`,
        hint: big ? "applies to all matches on disk; old copies go to .trash (undo: Tags: undo a rename or text replace)" : "↵ on a line ticks or unticks it; old copies go to .trash", at, items: [
          { label: big ? `Replace all ${s(n, "line")} in ${s(notes, "note")}` : `Replace ${s(n, "line")}`, value: "apply" },
          { label: `Match case: ${caseOn ? "on" : "off"}`, value: "case" },
          { label: `Whole word: ${word ? "on" : "off"}`, value: "word" },
          { label: `Link targets and IDs: ${links ? "included" : "skipped"}`, value: "links" },
          { label: "Cancel", value: null },
          ...p.hits.slice(0, 297).map((h, i) => ({ label: `${off.has(hitKey(h)) ? "☐" : "☑"} ${changeLabel(h[2], h[3])}`, detail: `${rel(h[0])}:${h[1] + 1}`, dim: off.has(hitKey(h)), value: i })),
        ] });
      if (typeof r === "number") {
        const k = hitKey(p.hits[r]);
        if (!big && !off.delete(k)) off.add(k);
        at = r + 5;
      } else if (r === "case") [caseOn, p, off, at] = [!caseOn, null, new Set(), 1];
      else if (r === "word") [word, p, off, at] = [!word, null, new Set(), 2];
      else if (r === "links") [links, p, off, at] = [!links, null, new Set(), 3];
      else if (r !== "apply") return;
      else if (!n) at = 0;
      else break;
    }
    const r = await call<TextReplace>("notes_replace", args(caseOn, p.lines > 297 ? "all" : accepted(p.hits, off))).catch((e) => (flash(`⚠ ${e}`), null));
    if (!r) return;
    syncFromDisk();
    const bad = [...r.skipped.map((x) => `skipped ${rel(x)} (unsaved edits)`), ...r.stale.map((x) => `changed since the preview: ${rel(x)}`), ...r.errors].join("; ");
    flash(`Replaced “${find}” on ${s(r.lines, "line")} in ${s(r.notes, "note")}${r.copies ? `; old copies in ${rel(r.copies)}` : ""}${bad ? `; ${bad}` : ""}`);
  }

  /** Rewrite `tag:OLD` to NEW in the open task-search tabs; a tab whose new query is already open is closed (#824). */
  async function retagTabs(old: string, name: string) {
    const ts = tabs.filter((t) => t.kind === "todo" && t.query != null);
    if (!ts.length) return;
    const qs = await call<(string | null)[]>("retag_queries", { queries: ts.map((t) => t.query!), old, new: name }).catch(() => []);
    for (const [i, t] of ts.entries()) {
      const q = qs[i];
      if (q == null) continue;
      const key = `search:${q}`;
      if (tabs.some((x) => x !== t && x.key === key)) await closeTab(tabs.indexOf(t));
      else Object.assign(t, { query: q, key });
    }
  }

  /** Pick a person (`@name` tag, or type one; WHO skips the picker), then one of their open tasks or a line mentioning them (#704). */
  async function personView(who?: string) {
    const today = new Date().toLocaleDateString("sv-SE");
    let v: unknown = who;
    if (who == null) {
      const people = peopleFrom(await call<string[]>("org_tags"));
      const items = byLastContact(people, people.length ? await call<LastContact>("people_last", { names: people }) : {}, today);
      v = await pick({ prompt: "Person", items, allowCustom: true, hint: people.length ? "longest out of touch first · or type a name and press Ctrl+↵" : "no :@name: tags yet; type a name and press Ctrl+↵" });
    }
    const name = v == null ? "" : personName(String(v));
    if (!name) return;
    const pv = await call<Parameters<typeof personRows>[0] & { last?: { date: string; source: string } | null }>("person_view", { name });
    const rows = personRows(pv, rel, today);
    if (!rows.length) return flash(`Nothing for @${name} yet: tag a task :@${name}: or write @${name} in a note`);
    const r = await pick({ prompt: `@${name}`, items: rows, body: lastLine(pv.last, today) });
    if (r) await openFile(...(r as [string, number]));
  }

  /** Create note TITLE (seeded with template BODY expanded with ANSWERS) and open it in insert mode at the
   * end of the template's %? line, else at the end. */
  async function createNote(title: string, body?: string, answers?: Record<string, string>) {
    const n: NoteNode = await call("notes_new", { title, body, answers });
    await openFile(n.path);
    const d = view.state.doc;
    view.dispatch({ selection: { anchor: n.line ? d.line(Math.min(n.line + 1, d.lines)).to : d.length }, scrollIntoView: true });
    ed.insertMode(view);
    return n;
  }

  /** Space n n: pick a template from templates/notes/ (when there are any), then the title and its %^{} prompts. */
  async function newNote() {
    const tpls = await call<Tpl[]>("note_templates");
    let t: Tpl | null = null;
    if (tpls.length) {
      const v = await pick({ prompt: "New note from template", items: [{ label: "Empty note", value: "" as unknown }, ...tpls.map((t) => ({ label: t.name, value: t as unknown }))] });
      if (v == null) return;
      t = (v as Tpl) || null;
    }
    const title = await ask("New note title");
    if (!title) return;
    const answers = t ? await askPrompts(t.body) : {};
    if (!answers) return;
    await createNote(title, t?.body, answers);
  }

  /** Flash and return true when the tab's unsaved edits clash with the disk copy (rename/trash would lose them). */
  function refuseConflict(t: { conflict?: boolean; dirty?: boolean }): boolean {
    if (!(t.conflict && t.dirty)) return false;
    flash("Resolve the conflict first: :w keeps yours, Space f r loads theirs");
    return true;
  }

  /** Path of a note being renamed right now; `pruneMissing` skips it. */
  let renaming = "";

  /** Rename the open note in its folder (to TO, else a prompted name); the backend fixes the [[file:]] links to it. */
  async function renameNote(to?: string) {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const t = tab, from = t.path!;
    let name = (to ?? (await ask("Rename note to", base(from))))?.trim();
    if (!name || name === base(from)) return;
    if (!/\.org(_archive)?$/.test(name)) name += ".org";
    const r = await relocateNote(t, () => call<[string, string[]]>("rename_note", { from, name }));
    if (!r) return;
    const n = r[1].filter((p) => p !== r[0]).length;
    flash(`Renamed to ${base(r[0])}${n ? ` — updated links in ${n} note${n > 1 ? "s" : ""}` : ""}`);
  }

  /** Copy the open note (unsaved edits included) into a new note beside it, with fresh IDs, and open it. */
  async function duplicateNote() {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const t = tab;
    const title = (await ask("Duplicate note as", `${t.title} copy`))?.trim();
    if (!title) return;
    const [p] = await call<[string, string]>("note_duplicate", { path: t.path, text: stateOf(t).doc.toString(), title });
    await openFile(p);
  }

  /** Move the open note to another folder under the notes folder (a typed one is created); the backend fixes links to and from it. */
  async function moveNote() {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const t = tab, from = t.path!;
    const here = rel(from).split(/[\\/]/).slice(0, -1).join("/");
    const folders = noteFolders((await call<string[]>("list_files")).map(rel), cfg.config.attachments_dir, cfg.config.images_dir).filter((f) => f !== here);
    const items = folders.map((f) => ({ label: f ? `${f}/` : "(notes folder)", value: f || "." }));
    const typed = await pick({ prompt: `Move “${t.title}” to folder`, items, allowCustom: true, hint: "type a path + Ctrl+↵ for a new folder" });
    if (typed == null || typed === "") return;
    const dir = folderName(typed as string);
    if (dir == null) return flash(`“${typed}” isn't a folder inside the notes folder`);
    const to = dir ? join(cfg.notes, dir.split("/").join(sep())) : cfg.notes;
    const r = await relocateNote(t, () => call<[string, string[]]>("move_note", { from, dir: to }));
    if (!r) return;
    const n = r[1].filter((p) => p !== r[0]).length;
    flash(`Moved to ${dir ? `${dir}/` : "the notes folder"}${n ?` — updated links in ${n} note${n > 1 ? "s" : ""}` : ""}`);
  }

  /** Meeting note (#1227): pick one of today's calendar events (or an ad-hoc meeting); opens `meetings/YYYY-MM-DD title.org`, created if new. */
  async function meetingNote(day: string | null = null): Promise<void> {
    type Ev = { start: string; end: string; summary: string; attendees: string[] };
    const r = await call<{ date: string; configured: boolean; events: Ev[]; warning: string | null }>("meeting_events", { date: day });
    const isToday = day == null, on = isToday ? "today" : `on ${r.date}`;
    const hm = (s: string) => s.slice(11, 16);
    const items = [...r.events.map((e) => ({ label: `${hm(e.start)}–${hm(e.end)}  ${e.summary}`, detail: e.attendees.join(", "), value: e as unknown })), { label: "Ad-hoc meeting…", value: "adhoc" }, { label: "Other day…", value: "other" }];
    const hint = r.warning ?? (r.configured ? (r.events.length ? undefined : `No events ${on}`) : `Set activity_calendar to list ${isToday ? "today's" : "the day's"} events`);
    const e = await pick({ prompt: isToday ? "Meeting note for" : `Meeting note for ${r.date}`, items, hint });
    if (!e) return;
    if (e === "other") {
      const d = (await ask("Day (+1, fri, 2026-11-12)"))?.trim();
      return d ? meetingNote(d).catch((x) => void flash(String(x))) : undefined;
    }
    const ev = e === "adhoc" ? null : (e as Ev);
    const title = ev ? ev.summary : (await ask("Meeting title"))?.trim();
    if (!title) return;
    return openMeeting(title, ev, r.date, isToday);
  }
  /** Open (creating if new) the meeting note for TITLE (calendar event EV, or ad-hoc) on DATE; a new one today offers the clock. */
  async function openMeeting(title: string, ev: { start: string; end: string; attendees: string[] } | null, date: string, isToday: boolean): Promise<void> {
    const m = await call<{ path: string; created: boolean }>("meeting_note", { title, start: ev?.start ?? (isToday ? null : `${date}T${new Date().toTimeString().slice(0, 8)}`), end: ev?.end ?? null, attendees: ev?.attendees ?? [] });
    await openFile(m.path);
    if (!m.created || !isToday) return;
    // a new meeting today: offer to track it (Esc on the project picker skips), unless a timer already runs
    await refreshTc();
    if (tc.project != null) return flash(`Already tracking ${tc.project}`);
    await clockIn(undefined, title);
  }

  /** Merge the open note into another one (#847): it becomes a top-level section there, links, pins and bookmarks follow, and it goes to .trash. */
  async function mergeNote() {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const t = tab, from = t.path!, trash = join(cfg.notes, ".trash");
    const { sorted, titles } = await noteItems();
    const items = sorted.filter((p) => p !== from && !p.startsWith(trash)).map((p) => ({ label: titles.get(p) ?? niceName(p), detail: rel(p), value: p as unknown }));
    const into = (await pick({ prompt: `Merge “${t.title}” into note`, items })) as string | null;
    if (!into) return;
    await saveAll(); // the merge reads both notes from disk
    const target = tabs.find((x) => x.path === into);
    if (refuseConflict(t) || (target && refuseConflict(target))) return;
    type Merge = { title: string; links: number; changed: string[]; line: number };
    const [m] = await call<[Merge, string | null]>("merge_note", { from, into, apply: false });
    const links = m.links ? ` ${m.links} link${m.links > 1 ? "s" : ""} to it will point there.` : "";
    const name = titles.get(into) ?? niceName(into);
    const ok = await pick({ prompt: `Append “${t.title}” to “${name}” as the section “${m.title}”?${links} The note goes to .trash (Space n R restores it).`, items: [{ label: "Cancel", value: false }, { label: "Merge", value: true }] });
    if (!ok) return;
    const [r] = await call<[Merge, string | null]>("merge_note", { from, into, apply: true });
    t.dirty = false; // trashed: closing must not recreate it
    await closeTab(tabs.indexOf(t));
    if (pinned.includes(from)) savePinned([...new Set(pinned.map((p) => (p === from ? into : p)))]);
    if (bookmarks.some((b) => b.file === from)) saveBookmarks(mergeBookmarks(bookmarks, from, into, r.title, r.line));
    const rw = renameInWorkspaces(workspaces, from, into);
    if (rw !== workspaces) saveWorkspaces(rw);
    pruneRecent((p) => p !== from);
    syncFromDisk();
    await syncChain; // reload the target and linking notes before showing the section
    await openFile(into, r.line);
    flash(`Merged into ${name}${r.links ? ` — updated ${r.links} link${r.links > 1 ? "s" : ""}` : ""}`);
  }

  /** Save, run the rename/move OP on tab T's note, then re-key T, Recent and closed tabs to its new path; undefined on a conflict. */
  async function relocateNote(t: Tab, op: () => Promise<[string, string[]]>): Promise<[string, string[]] | undefined> {
    const from = t.path!;
    await saveAll(); // links are rewritten on disk
    if (refuseConflict(t)) return; // saveAll skips conflict tabs, so the buffer is not what the disk holds
    renaming = from; // the watcher's sync must not prune FROM before the remaps below
    let to: string, changed: string[];
    try {
      [to, changed] = await op();
    } finally {
      renaming = "";
    }
    // Re-key the tab: a fresh editor state, since autosave looks tabs up by key.
    const old = stateOf(t), text = old.doc.toString(), v = viewOf(t);
    if (v && v === view2) key2 = to;
    // A sync during the move may have flagged the old path as missing; the trailing sync re-checks.
    Object.assign(t, { key: to, path: to, title: niceName(to), state: newState(to, text, to, false, false, ed.foldKeys(old)), saved: text, dirty: false, conflict: false, missing: false });
    if (v) {
      v.setState(t.state!);
      ed.vimClearJumps();
      v.dispatch({ selection: old.selection });
      watchMode(v);
    }
    if (v && v === view) {
      mode = "normal";
      countWords(view.state, true, true);
    }
    nav.rename(navHist, from, to);
    delete folds[from];
    saveFolds([t]); // the saved folds move with the note
    recent = recent.map((p) => (p === from ? to : p));
    store("recent", JSON.stringify(recent));
    if (pinned.includes(from)) savePinned(pinned.map((p) => (p === from ? to : p)));
    if (bookmarks.some((b) => b.file === from)) saveBookmarks(moveBookmarks(bookmarks, from, to));
    const rw = renameInWorkspaces(workspaces, from, to);
    if (rw !== workspaces) saveWorkspaces(rw);
    for (const c of closed) if ("path" in c && c.path === from) c.path = to; // so "Reopen closed tab" finds it
    syncFromDisk();
    return [to, changed];
  }

  /** Move the open note to <notes>/.trash/ after a confirm naming how many notes link to it (links are left as they are). */
  async function trashNote() {
    if (!inFile() || !tab.path!.startsWith(cfg.notes)) return flash("Open a note first.");
    const t = tab, path = t.path!;
    const n = new Set((await call<Hit[]>("notes_backlinks", { path })).map((h) => h.path)).size;
    const links = n ? ` ${n} note${n > 1 ? "s link" : " links"} to it; those links will break.` : "";
    const ok = await pick({ prompt: `Move “${t.title}” to the notes .trash folder?${links}`, items: [{ label: "Cancel", value: false }, { label: "Move to .trash", value: true }] });
    if (!ok) return;
    await saveTab(t);
    if (refuseConflict(t)) return; // the save can itself raise the conflict; trashing would drop the edits
    const to = await call<string>("trash_note", { path });
    t.dirty = false; // nothing left to save: closing must not recreate it
    await closeTab(tabs.indexOf(t));
    pruneRecent((p) => p !== path);
    flash(`🗑 Moved to ${rel(to)}`);
  }

  /** Pick a note from <notes>/.trash (newest first) and move it back to where it came from. */
  async function restoreNote() {
    const items = (await call<[string, number][]>("trashed_notes")).map(([p, secs]) => ({
      label: rel(p).replace(/^\.trash[\\/]/, "").replace(/\.org(\.\d+)?$/, ".org"),
      detail: `trashed ${new Date(secs * 1000).toLocaleString()}`,
      value: p,
    }));
    if (!items.length) return flash("Nothing in .trash");
    const from = await pick({ prompt: "Restore note from .trash", items });
    if (!from) return;
    const to = await call<string>("restore_note", { path: from });
    await openFile(to);
    flash(`Restored ${rel(to)}`);
  }

  /** What a link from note FROM can point at: notes with an ID, other notes, then headings without an :ID: (as `::*Title`). */
  function linkTargets(from: string, { nodes, sorted, titles }: Awaited<ReturnType<typeof noteItems>>, targets: Target[]) {
    const withId = new Set(nodes.filter((n) => n.line === 0).map((n) => n.path));
    const heads = linkHeadings(targets, new Set(nodes.map((n) => `${n.path}:${n.line}`)));
    return [
      ...nodes.map((n) => ({ label: n.title, detail: rel(n.path), target: linkTarget(from, { id: n.id }) })),
      ...sorted.filter((p) => !withId.has(p) && p !== from).map((p) => ({ label: titles.get(p) ?? niceName(p), detail: rel(p), target: linkTarget(from, { path: p }) })),
      ...heads.map((h) => ({ label: h.bare, detail: h.label, target: linkTarget(from, { path: h.path, head: h.bare }) })),
    ];
  }

  /** Candidates for the editor's inline completion (#899), fetched once per disk change (`syncFromDisk` drops them). */
  let completionData: Promise<[Awaited<ReturnType<typeof noteItems>>, Target[], string[]]> | null = null;
  async function completions() {
    const from = tab?.path ?? "";
    completionData ??= Promise.all([noteItems(), call<Target[]>("org_targets"), call<string[]>("org_tags")]).catch((e) => { completionData = null; throw e; });
    const [items, targets, tags] = await completionData;
    return { links: linkTargets(from, items, targets).map((c) => ({ label: c.label, detail: c.detail, link: linkFor(c.target, c.label) })), people: peopleFrom(tags), tags };
  }

  async function insertLink() {
    if (!inFile()) return flash("Open a note first.");
    const loc = { path: tab.path!, pos: view.state.selection.main.head };
    const sel = ed.lineSelection(view); // a one-line selection becomes the link text and is replaced
    const [notes, targets] = await Promise.all([noteItems(), call<Target[]>("org_targets")]);
    const items = linkTargets(loc.path, notes, targets).map((c) => ({ label: c.label, detail: c.detail, value: c as unknown }));
    const r = await pick({ prompt: "Link to note — or type a title to create one", items, allowCustom: true, hint: "Ctrl+↵ creates a new note" });
    if (r == null || r === "") return;
    let link: string;
    if (typeof r === "object") link = linkFor(r.target, sel?.text ?? r.label);
    else {
      const n: NoteNode = await call("notes_new", { title: r });
      link = linkFor(`id:${n.id}`, sel?.text ?? n.title);
      flash(`Created note “${r}”`);
    }
    if (sel) ed.replaceRange(view, sel.from, sel.to, link);
    else view.dispatch({ changes: { from: loc.pos, insert: link }, selection: { anchor: loc.pos + link.length } });
    view.focus();
  }

  /** Insert `#+TRANSCLUDE: [[…]]` for a picked note or heading on its own line below the cursor (#784). */
  async function insertTransclusion() {
    if (!inFile()) return flash("Open a note first.");
    const from = tab.path!;
    const [notes, targets] = await Promise.all([noteItems(), call<Target[]>("org_targets")]);
    const t = await pick({ prompt: "Transclude a heading or note", items: linkTargets(from, notes, targets).map((c) => ({ label: c.label, detail: c.detail, value: c.target })) });
    if (!t) return;
    const ln = view.state.doc.lineAt(view.state.selection.main.head), line = ed.transcludeLine(t);
    const [at, insert] = ln.text.trim() ? [ln.to, `\n${line}`] : [ln.from, line];
    view.dispatch({ changes: { from: at, to: ln.text.trim() ? at : ln.to, insert }, selection: { anchor: at + insert.length } });
    view.focus();
  }

  async function search() {
    let latest = "";
    const h: Hit | null = await pick({
      prompt: "Search all notes",
      hint: '"phrase" · -exclude · in:folder · re:regex · case:match · ~meaning',
      source: async (q) => {
        latest = q;
        if (q.trim().length < 2) return [];
        try {
          if (q.trimStart().startsWith("~")) {
            // ~: by meaning from the semantic index (#1017). Each call embeds the query, so wait out more typing first.
            const query = q.trimStart().slice(1).trim();
            if (!query) return [];
            await new Promise((r) => setTimeout(r, 400));
            if (latest !== q) return []; // typed on: the Picker drops this result anyway
            const found = await call<(Hit & { heading: string; score: number })[]>("semantic_search", { query, k: 20 });
            if (!found.length) return [{ label: "Nothing in the semantic index matches", dim: true, value: null }];
            return found.map((h) => ({ label: h.text || h.heading || h.title, detail: `${[h.title, h.heading].filter(Boolean).join(" › ")} · ${h.score.toFixed(2)}`, value: h as Hit | null }));
          }
          return (await call<Hit[]>("notes_search", { query: q })).map((h) => ({ label: h.text, detail: `${h.title} · line ${h.line + 1}`, value: h as Hit | null }));
        } catch (e) {
          return [{ label: String(e), dim: true, value: null }]; // bad re: pattern: a row, not a flash per keystroke
        }
      },
    });
    if (h) await openFile(h.path, h.line);
  }

  /** Space s r: the notes closest in meaning to this one, from the semantic index; Enter jumps to the section (#1016). */
  async function relatedNotes() {
    if (!inFile()) return flash("Open a note first.");
    const found: (Hit & { heading: string; score: number })[] = await call("ai_related", { path: tab.path, k: 15 }); // why not (off, no Ollama) is flashed by act
    if (!found.length) return flash("Nothing related yet: the note isn't in the semantic index (or it is being updated).");
    const h = await pick({ prompt: "Related notes (by meaning)", items: found.map((h) => ({ label: h.title, detail: `${h.heading ? `${h.heading} · ` : ""}${h.score.toFixed(2)}`, value: h as unknown })) });
    if (h) await openFile((h as Hit).path, (h as Hit).line);
  }

  /** Space s o: lines of this note matching a search (words, "phrase", -word, /regex/), with heading paths; Enter jumps (#769). */
  async function occur() {
    if (!inFile()) return flash("Open a note first");
    const text = view.state.doc.toString();
    const l = await pick({
      prompt: "Occur in this note",
      hint: '"phrase" · -exclude · /regex/',
      source: async (q) => {
        if (!q.trim()) return [];
        try {
          return (await call<{ line: number; text: string; path: string[] }[]>("notes_occur", { text, query: q })).map((h) => ({ label: h.text, detail: `${h.path.map(bareTitle).join(" › ")}${h.path.length ? " · " : ""}line ${h.line + 1}`, value: h.line as unknown }));
        } catch (e) {
          return [{ label: String(e), dim: true, value: null as unknown }];
        }
      },
    });
    if (typeof l === "number") await openFile(tab.path!, l);
  }

  async function refreshBacklinks() {
    const path = tab?.kind === "file" ? tab.path : null;
    [backlinks, mentions, graph] = await Promise.all([
      showBacklinks && path ? call("notes_backlinks", { path }) : [],
      showBacklinks && path ? call("notes_unlinked", { path }) : [],
      showGraph && path ? call("notes_graph", { path }) : null,
    ]);
  }

  /** Turn an unlinked mention of the current note into an [[id:]] link, giving the note an ID first if needed. Undoable. */
  async function linkMention(m: Mention) {
    if (!inFile()) return;
    const path = tab.path!;
    let id = (await call<NoteNode[]>("notes_nodes")).find((n) => n.path === path && n.line === 0)?.id;
    await recorded(async () => {
      if (!id) await toFile(path, async (text) => { const [t, i] = await call<[string, string]>("notes_ensure_id", { text }); id = i; return t; });
      await toFile(m.path, async (text) => {
        const lines = text.split("\n"), l = lines[m.line] ?? "";
        if (l.trim() !== m.text) throw new Error("That line changed — try again.");
        lines[m.line] = `${l.slice(0, m.col)}[[id:${id}][${l.slice(m.col, m.col + m.len)}]]${l.slice(m.col + m.len)}`;
        return lines.join("\n");
      });
    });
    flash(`Linked in ${m.title} — Space n u undoes it`);
    await refreshBacklinks();
  }

  async function pickBacklink() {
    if (!inFile()) return;
    const hits: Hit[] = await call("notes_backlinks", { path: tab.path });
    if (!hits.length) return flash("Nothing links here yet.");
    const h = await pick({ prompt: "Notes linking here", items: hits.map((h) => ({ label: h.title, detail: h.text, value: h })) });
    if (h) await openFile(h.path, h.line);
  }

  const journalFile = () => `${cfg.config.daily_dir}/%Y-%m-%d.org`;

  async function journal(dateInput?: string) {
    await openFile(await call("capture_path", { file: journalFile(), dateInput, journal: true }));
    view.dispatch({ selection: { anchor: view.state.doc.length }, scrollIntoView: true });
  }

  /** Open the previous/next existing journal entry, counted from the current journal tab's day, else today. */
  async function journalStep(dir: 1 | -1) {
    const daily: string = cfg.config.daily_dir, t = new Date();
    const from = tab?.path && journalNeighbour([tab.path], daily, "0000-00-00", 1) ? base(tab.path).slice(0, 10) : `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const f = journalNeighbour(await call<string[]>("list_files"), daily, from, dir);
    if (f) await openFile(f);
    else flash(`No ${dir < 0 ? "earlier" : "later"} journal entry`);
  }

  /** Pick among this day's journal entries from earlier years/months and open it. */
  async function journalOnThisDay() {
    const t = new Date(), today = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const hits = onThisDay(await call<string[]>("list_files"), cfg.config.daily_dir, today);
    if (!hits.length) return flash("No earlier entries for this day");
    const f = await pick({ prompt: "Journal: on this day", items: hits.map((h) => ({ label: `${h.date} · ${h.ago}`, detail: rel(h.path), value: h.path })) });
    if (f) await openFile(f);
  }

  async function journalPick() {
    const d = await datePick("Open journal for");
    if (d && d !== "rm") await journal(d);
  }

  async function journalEntry() {
    const text = await ask("Add a line to today's journal");
    if (!text) return;
    const path: string = await call("capture_path", { file: journalFile(), journal: true });
    const t = new Date();
    await toFile(path, (txt) => call("capture_insert", { text: txt, heading: null, entry: `* ${pad(t.getHours())}:${pad(t.getMinutes())} ${text}` }));
    flash("Added to today's journal.");
  }

  /** Quick-add a ledger entry (`12.50 lunch @anna #food`) under its month in the ledger file. */
  async function ledgerAdd() {
    const input = await ask("Ledger entry", "", `amount (+ = income) [currency] text @payee #category, e.g. 12.50 lunch @anna #food; ${cfg.config.ledger_currency} by default`);
    if (!input?.trim()) return;
    await call("ledger_add", { text: "", input }); // a typo is reported before the file is created
    const path: string = await call("capture_path", { file: cfg.config.ledger_file });
    let line = "";
    await recorded(() => toFile(path, async (text) => { const [next, l] = await call<[string, string]>("ledger_add", { text, input }); line = l; return next; }));
    flash(`✓ ${line}`);
  }

  /** The ledger's entries in a date range as CSV (#791). */
  async function ledgerExport() {
    const start = await datePick("Export ledger from");
    if (start == null) return;
    const end = await datePick("Export ledger to");
    if (end == null) return;
    const path = await ask("Save CSV as", join(cfg.export, "ledger.csv"));
    if (path) flash(await call("ledger_csv", { start, end, path }));
  }

  /** A Markdown/Obsidian folder imported as org notes under `imported/<name>/` (#900): counts first, source only read. */
  async function mdImport() {
    const dir = await askPath("Markdown folder to import", "a folder of .md notes (e.g. an Obsidian vault) · ↵ opens a folder · Ctrl+↵ imports the typed one", true);
    if (!dir?.trim()) return;
    type Summary = { notes: string[]; links: number; files: number; skipped: string[]; target: string };
    const p = await call<Summary>("md_import", { dir, dry: true });
    if (!p.notes.length) return flash(`No Markdown notes in ${dir}.`);
    const body = [...p.notes.slice(0, 30), p.notes.length > 30 ? "…" : "", ...(p.skipped.length ? ["", "Skipped (not text):", ...p.skipped] : [])].join("\n");
    const go = await pick({ prompt: `Import ${p.notes.length} note${p.notes.length === 1 ? "" : "s"} into ${p.target}? (${p.links} links rewritten, ${p.files} files copied, ${p.skipped.length} skipped; the folder is only read)`, body, items: [{ label: "Import", value: "go" }] });
    if (go !== "go") return;
    const r = await call<Summary>("md_import", { dir, dry: false });
    if ((await pick({ prompt: `✓ ${r.notes.length} notes imported into ${r.target}`, body: r.notes.join("\n"), items: [{ label: "Show in file manager", value: "show" }] })) === "show") revealItemInDir(r.target);
  }

  /** Kindle `My Clippings.txt` / Readwise CSV highlights as one note per book under `Reading/` (#1040): counts first,
   *  existing notes only appended to. */
  async function highlightsImport() {
    const path = await askPath("Highlights to import", "a Kindle My Clippings.txt or a Readwise .csv export · ~/ for home");
    if (!path?.trim()) return;
    type Summary = { books: { title: string; author: string; file: string; new: number; dupes: number; created: boolean }[]; new: number; dupes: number };
    const line = (b: Summary["books"][number]) => `${b.file}: ${b.new} new${b.dupes ? `, ${b.dupes} already there` : ""}${b.created && b.new ? " (new note)" : ""}`;
    const p = await call<Summary>("highlights_import", { path, dry: true });
    if (!p.books.length) return flash(`No highlights in ${path}.`);
    if (!p.new) return flash(`Nothing new: all ${p.dupes} highlights are already imported.`);
    const books = p.books.filter((b) => b.new);
    const go = await pick({ prompt: `Import ${p.new} highlight${p.new === 1 ? "" : "s"} into ${books.length} book note${books.length === 1 ? "" : "s"}? (${p.dupes} already there; notes are only appended to)`, body: books.map(line).join("\n"), items: [{ label: "Import", value: "go" }, { label: "Import as flashcards", value: "drill", detail: "also tags the newly imported highlights :drill: (ones already there are left alone)" }] });
    if (go !== "go" && go !== "drill") return;
    const r = await call<Summary>("highlights_import", { path, dry: false, drill: go === "drill" });
    const done = r.books.filter((b) => b.new);
    const open = await pick({ prompt: `✓ ${r.new} highlights imported`, items: done.map((b) => ({ label: b.title, value: b.file, detail: line(b) })) });
    if (open) await openFile(join(cfg.notes, open));
  }

  /** A todo.txt / Todoist CSV / Taskwarrior JSON task list as a new note `imported/<name>.org` (#1677, #1681): counts first, source only read. */
  async function taskImport() {
    const path = await askPath("Tasks to import", "a todo.txt file, a Todoist project .csv export or a Taskwarrior `task export` .json · ~/ for home");
    if (!path?.trim()) return;
    type Summary = { format: string; tasks: number; done: number; dated: number; priorities: number; skipped: number; file: string };
    const p = await call<Summary>("task_import", { path, dry: true });
    if (!p.tasks) return flash(`No tasks in ${path}.`);
    const go = await pick({ prompt: `Import ${p.tasks} task${p.tasks === 1 ? "" : "s"} (${p.format}) into ${p.file}?`, body: `${p.done} done, ${p.dated} with dates, ${p.priorities} with priorities, ${p.skipped} skipped; the file is only read`, items: [{ label: "Import", value: "go" }] });
    if (go !== "go") return;
    const r = await call<Summary>("task_import", { path, dry: false });
    flash(`✓ ${r.tasks} tasks imported into ${r.file}`);
    await openFile(join(cfg.notes, r.file));
  }

  /** A bank CSV's new rows proposed in the inbox as `* TODO Review ledger import` headings (#791), after a preview
   *  whose column mapping can be changed. */
  async function ledgerImport() {
    const path = await askPath("Bank CSV to import", "a .csv file · ~/ for home");
    if (!path?.trim()) return;
    let spec: string | null = null;
    for (;;) {
      const p = await call<{ spec: string; remembered: boolean; rows: [string, boolean][]; new: number; dupes: number; skipped: number }>("ledger_import_preview", { path, spec });
      spec = p.spec;
      const body = [`Columns: ${p.spec}${p.remembered ? "  (remembered)" : ""}`, "", ...p.rows.map(([l, d]) => `${l}${d ? "   (already there)" : ""}`), p.new + p.dupes > p.rows.length ? "…" : ""].join("\n");
      const go = await pick({
        prompt: `Import ${p.new} new entr${p.new === 1 ? "y" : "ies"} into the inbox? (${p.dupes} already there, ${p.skipped} rows without a date or amount)`, body,
        items: [...(p.new ? [{ label: "Import for review", value: "go" }] : []), { label: "Change columns…", value: "edit", detail: p.spec }],
      });
      if (go === "go") break;
      if (go !== "edit") return;
      const next = await ask("Columns (1-based)", p.spec, "date=1 amount=3 text=2+4 [currency=5] delimiter=, ; | tab decimal=. , [dates=mdy] (amount=3-4: out, in)");
      if (next == null) return;
      spec = next;
    }
    const inbox: string = await call("capture_path", { file: cfg.config.inbox });
    let n = [0, 0];
    await recorded(() => toFile(inbox, async (text) => { const [next, added, dupes] = await call<[string, number, number]>("ledger_import", { text, path, spec }); n = [added, dupes]; return next; }));
    flash(`✓ ${n[0]} ledger entr${n[0] === 1 ? "y" : "ies"} to review in the inbox${n[1] ? ` (${n[1]} skipped as already there)` : ""}: Ledger: accept import entry at cursor files one`);
  }

  /** The ledger entry under the heading at the cursor (an imported proposal) filed into the ledger, the heading removed. */
  async function ledgerAccept() {
    const loc = editorLoc();
    if (!loc) return flash("Open the inbox and put the cursor on a ledger import entry.");
    const ledger: string = await call("capture_path", { file: cfg.config.ledger_file });
    let rest = "", line = "";
    await recorded(async () => {
      await toFile(ledger, async (l) => { [rest, l, line] = await call<[string, string, string]>("ledger_accept", { text: await textOf(loc.path), line: loc.line, ledger: l }); return l; });
      await toFile(loc.path, async () => rest);
    });
    flash(`✓ ${line}`);
  }

  /** Every open import proposal in the inbox filed into the ledger at once (#837); one undo step. */
  async function ledgerAcceptAll() {
    const [ledger, inbox] = await Promise.all([call<string>("capture_path", { file: cfg.config.ledger_file }), call<string>("capture_path", { file: cfg.config.inbox })]);
    let rest = "", n = 0;
    await recorded(async () => {
      await toFile(ledger, async (l) => { [rest, l, n] = await call<[string, string, number]>("ledger_accept_all", { text: await textOf(inbox), ledger: l }); return l; });
      if (n) await toFile(inbox, async () => rest);
    });
    flash(n ? `✓ ${n} ledger entr${n === 1 ? "y" : "ies"} filed from the inbox` : "No ledger import entries to accept in the inbox.");
  }

  /** The ledger's month view; only once the ledger file exists. */
  async function openLedger() {
    const [path] = await call<[string | null]>("ledger_month", { month: "" }); // capture_path would create it
    if (path) await openView("ledger");
    else flash("No ledger yet: Space f l adds the first entry.");
  }

  /** Log a daily metric (mood, energy, sleep…) into today's journal file's top property drawer (`:MOOD: 4`). */
  async function journalMetric() {
    const name = await pick({ prompt: "Log metric", hint: "pick one, or type a new name (add it to Settings > Daily metrics to keep it)", items: cfg.config.metrics, allowCustom: true }) as string | null;
    if (!name?.trim()) return;
    const value = await ask(`${name.trim()} today`);
    if (!value?.trim()) return;
    const path: string = await call("capture_path", { file: journalFile(), journal: true });
    await toFile(path, (text) => call("org_edit", { text, line: 0, op: "file-prop", value: `${name}=${value}` }));
    flash(`Logged ${name.trim()}: ${value.trim()}`);
  }

  /** Trend of the logged daily metrics next to hours clocked (#721); Enter opens a journal day. */
  const metricTrend = () => metrics!.open((days) => call("metric_trend", { days }), (d) => act(() => journal(d)));

  /** Move the previous entry's open checkboxes and TODO subtrees into today's journal (one undo step). */
  async function journalCarryOver() {
    const t = new Date(), today = `${t.getFullYear()}-${pad(t.getMonth() + 1)}-${pad(t.getDate())}`;
    const prev = journalNeighbour(await call<string[]>("list_files"), cfg.config.daily_dir, today, -1);
    if (!prev) return flash("No earlier journal entry");
    const date = base(prev).slice(0, 10), k = kw(), { items } = extractOpen(await textOf(prev), k.todo, k.done);
    if (!items.length) return flash(`Nothing open in the ${date} entry`);
    await recorded(async () => {
      const path: string = await call("capture_path", { file: journalFile(), journal: true });
      await toFile(path, (text) => call("capture_insert", { text, heading: null, entry: carryEntry(date, items) }));
      await toFile(prev, async (text) => extractOpen(text, k.todo, k.done).kept);
    });
    flash(`Carried over ${items.length} item${items.length === 1 ? "" : "s"} from ${date}`);
  }

  /** This week's review in today's journal entry (#670); a re-run replaces only its `# review-begin`..`# review-end` block. */
  async function weeklyReview() {
    const t = new Date(), day = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
    const w0 = weekStartOf(t, cfg?.config.week_start), off = (n: number) => day(new Date(w0.getFullYear(), w0.getMonth(), w0.getDate() + n));
    const q = (query: string) => call<AgendaItem[]>("search_todos", { query });
    const [closed, sched, due, next, inbox, dash, goals, someday, open, ledger] = await Promise.all([
      q(`closed:>=${off(0)} closed:<=${off(6)}`), q(`scheduled:<${day(t)} -tag:someday`), q(`due:<${day(t)} -tag:someday`), q(`scheduled:>=${off(7)} scheduled:<=${off(13)} -tag:someday`),
      call<number>("inbox_count"), call<{ projects: { project: string; worked: number }[] }>("tc_dashboard"),
      call<Goal[]>("org_goals"), q("tag:someday"), q("-tag:someday"),
      (cfg.config.hidden_areas ?? []).includes("ledger") ? [[], []] as LedgerWeek : call<LedgerWeek>("ledger_week", { from: off(0) }).catch((): LedgerWeek => [[], []]),
    ]);
    const done = doneLog(closed.filter((i) => i.keyword && kw().done.includes(i.keyword))), seen = new Set<string>();
    const overdue = [...sched, ...due].filter((i) => !i.habit && !seen.has(`${i.path}\n${i.line}`) && !!seen.add(`${i.path}\n${i.line}`));
    await fileReview("week", reviewRange("week", t, cfg?.config.week_start), reviewBody(done, dash.projects, overdue, next.filter((i) => !i.habit), inbox, goals, someday.length, open, ledger));
  }

  /** This month's review (#1220): done tasks by category, hours per project against expected, goals and the ledger against last month. */
  async function monthlyReview() {
    const r = reviewRange("month", new Date());
    const [closed, hours, goals, ledger] = await Promise.all([
      call<AgendaItem[]>("search_todos", { query: `closed:>=${r.from} closed:<=${r.to}` }), call<ProjectHours>("tc_project_hours", { from: r.from, to: r.to }), call<Goal[]>("org_goals"),
      (cfg.config.hidden_areas ?? []).includes("ledger") ? [[], []] as LedgerWeek : call<LedgerWeek>("ledger_month_review", { from: r.from }).catch((): LedgerWeek => [[], []]),
    ]);
    await fileReview("month", r, monthBody(doneLog(closed.filter((i) => i.keyword && kw().done.includes(i.keyword))), hours, goals, ledger));
  }

  /** This year's review (#1221): the month's parts over the year, busiest/quietest week, notes edited, habit streaks, the ledger against last year. */
  async function yearlyReview() {
    const t = new Date(), y = t.getFullYear(), r = reviewRange("year", t), days = Math.round((+new Date(y, t.getMonth(), t.getDate()) - +new Date(y, 0, 1)) / 864e5) + 1;
    const ly = (year: number) => (cfg.config.hidden_areas ?? []).includes("ledger") ? [] : call<[string | null, LedgerYear[]]>("ledger_year", { year: String(year) }).then((x) => x[1], (): LedgerYear[] => []);
    const [closed, hours, goals, secs, counts, habits, ledger, last] = await Promise.all([
      call<AgendaItem[]>("search_todos", { query: `closed:>=${r.from} closed:<=${r.to}` }), call<ProjectHours>("tc_project_hours", { from: r.from, to: r.to }), call<Goal[]>("org_goals"),
      call<Record<string, number>>("tc_activity", { year: y }), call<{ notes: Record<string, number> }>("activity_counts", { year: y }), call<HabitRow[]>("habit_overview", { days }), ly(y), ly(y - 1),
    ]);
    const done = doneLog(closed.filter((i) => i.keyword && kw().done.includes(i.keyword)));
    await fileReview("year", r, yearBody(done, hours, goals, weekExtremes(secs, y, cfg?.config.week_start, t), yearCount(counts.notes, y), habits, yearLedgerLines(ledger, last)));
  }

  /** BODY into the period's journal entry that already holds a KIND block (#697), else into today's under a new heading. */
  async function fileReview(kind: ReviewKind, r: { from: string; to: string; label: string }, body: string) {
    let path = await findReviewFile(weekJournals(await call<string[]>("list_files"), cfg.config.daily_dir, r.from, r.to), textOf, body, kind);
    if (!path) path = await call("capture_path", { file: journalFile(), journal: true });
    await recorded(() => toFile(path, async (text) => putReview(text, body, kind) ?? call("capture_insert", { text, heading: null, entry: reviewEntry(r.label, body, kind) })));
    await journal();
    flash(`${reviewName[kind]} review written to ${base(path)}; a re-run replaces the marked block (Space n u to undo).`);
  }

  async function review() {
    const kind = await pick({ prompt: "Review", items: [{ label: "Week", detail: "this week's review", value: "week" as ReviewKind }, { label: "Month", detail: "this month's review", value: "month" as ReviewKind }, { label: "Year", detail: "this year's review", value: "year" as ReviewKind }] });
    if (kind) await { week: weeklyReview, month: monthlyReview, year: yearlyReview }[kind as ReviewKind]();
  }

  /** One day's sessions, tasks closed and notes edited in time order (#694); Enter opens one, the first row copies Markdown. */
  async function dayTimeline(date?: string) {
    const input = date ?? await pastDatePick("Timeline for");
    if (input == null) return;
    const d = date ?? await call<string>("read_past_date", { input });
    const [ss, st, closed, notes] = await Promise.all([
      call<Session[]>("tc_sessions_on", { dateInput: d }), call<any>("tc_status"),
      call<AgendaItem[]>("search_todos", { query: `closed:>=${d} closed:<=${d}` }), call<[string, string, number][]>("notes_recent", { limit: 100000 }),
    ]);
    const tl = buildTimeline(d, ss, st, doneLog(closed.filter((i) => i.keyword && kw().done.includes(i.keyword))), notes);
    const r = await pick({
      prompt: `Timeline for ${d}`,
      items: [{ label: "Copy as Markdown", detail: `${tl.length} entr${tl.length === 1 ? "y" : "ies"}`, value: "copy" as unknown },
        ...tl.map((e) => ({ label: e.text, detail: e.kind === "session" ? (e.session ? "edit session" : "") : rel(e.path), dim: e.kind === "session" && !e.session, value: e as unknown }))],
    });
    if (r === "copy") return navigator.clipboard.writeText(timelineMarkdown(d, tl)).then(() => flash(`Copied the ${d} timeline`), () => flash("Couldn't copy to the clipboard."));
    const e = r as TimelineEntry | null;
    if (!e) return;
    if (e.kind !== "session") await openFile(e.path, e.kind === "done" ? e.line : undefined);
    else if (e.session) await editSession(e.session as Session);
  }

  /** DONE tasks closed in the last DAYS days (today included). */
  async function doneSince(days: number) {
    const t = new Date(), from = new Date(t.getFullYear(), t.getMonth(), t.getDate() - days + 1);
    const closed = await call<AgendaItem[]>("search_todos", { query: `closed:>=${from.getFullYear()}-${pad(from.getMonth() + 1)}-${pad(from.getDate())}` });
    return closed.filter((i) => i.keyword && kw().done.includes(i.keyword));
  }

  /** Estimates vs actuals (#719): done tasks of the last 7/30/90 days with an :EFFORT:, per project and in total,
   *  and the 5 largest overruns (Enter opens one); the prompt gives the planning factor (clocked / estimated). */
  async function estimateReport() {
    const days = await pick({ prompt: "Estimates vs actuals over", items: [7, 30, 90].map((n) => ({ label: `Last ${n} days`, value: n as unknown })) });
    if (days == null) return;
    const r = estimates(await doneSince(days as number));
    if (!r.total.n) return flash(`No done task of the last ${days} days has both an estimate and clocked time${r.unclocked ? ` (${r.unclocked} estimated without clocked time)` : ""}.`);
    const row = (s: { n: number; est: number; spent: number }) => `${s.n} task${s.n === 1 ? "" : "s"} · est ${fmtEffort(s.est)} · clocked ${fmtEffort(s.spent)} · ${pct(s)}`;
    const it = await pick({
      prompt: `Estimates vs actuals, last ${days} days: planning factor ×${(r.total.spent / r.total.est).toFixed(2)}${r.unclocked ? ` (${r.unclocked} estimated task${r.unclocked === 1 ? "" : "s"} without clocked time left out)` : ""}`,
      items: [{ label: "All projects", detail: row(r.total), value: null as unknown }, ...r.projects.map((p) => ({ label: p.project || "(no project)", detail: row(p), value: null as unknown })),
        ...r.worst.map((w) => ({ label: `+${fmtEffort(w.spent! - w.effort!)} ${w.title}`, detail: `${fmtEffort(w.spent!)} / ${fmtEffort(w.effort!)} · ${rel(w.path)}`, value: w as unknown }))],
    });
    if (it) await openFile((it as AgendaItem).path, (it as AgendaItem).line);
  }

  /** Regenerate every `#+BEGIN: clocktable` (#693), `#+BEGIN: tasks` (#756) and `#+BEGIN: columnview` (#809) block of the open note in one edit
   *  (one undo step, saved like typing); a block with options Margin doesn't know is left alone and named in the message. */
  async function updateClockTables() {
    if (!inFile()) return flash("Open a note first.");
    const v = view, doc = v.state.doc.toString(), blocks = clockBlocks(doc), path = tab.path!;
    if (!blocks.length) return flash("No #+BEGIN: clocktable, tasks or columnview … #+END: block in this note.");
    const res = await Promise.allSettled(blocks.map((b) => b.name === "clocktable" ? call<string>("tc_clocktable", { args: b.args }) : call<string>(`${b.name}_block`, { path, args: b.args })));
    if (v.state.doc.toString() !== doc) return flash("⚠ The note changed meanwhile; run it again.");
    const changes = blocks.flatMap((b, i) => { const r = res[i]; return r.status === "fulfilled" && doc.slice(b.from, b.to) !== r.value ? [{ from: b.from, to: b.to, insert: r.value }] : []; });
    if (changes.length) v.dispatch({ changes });
    const bad = res.flatMap((r) => (r.status === "rejected" ? [String(r.reason)] : []));
    flash(bad.length ? `⚠ ${bad.join("; ")}` : `Updated ${blocks.length} block${blocks.length === 1 ? "" : "s"}.`);
  }

  /** Show PROMPT exactly; on YES, the local model's draft for it (null on NO or an error, which flashes). */
  async function aiDraft(prompt: string, yes: string, no: string, oneLine: boolean): Promise<string | null> {
    const model = cfg.config.ai_model;
    const go = await pick({ prompt: `${yes} with ${model}? It gets exactly this, on this machine:`, body: prompt, items: [{ label: yes, value: true }, { label: no, value: false }] });
    if (!go) return null;
    flash(`Drafting with ${model}…`);
    drafting++;
    try {
      const d = await call<string>("ai_draft", { prompt, oneLine });
      message = "";
      return d;
    } catch (e) {
      flash(`⚠ ${e}`);
      return null;
    } finally {
      drafting--;
    }
  }

  /** The part of the open note the chat sends (#211): selection, enclosing section or the note. */
  function chatPart() {
    const { from, to, head } = view.state.selection.main;
    return chatContext(view.state.doc.toString(), from, to, head, tab!.title);
  }

  const chatNote = () => { const c = chatPart(); return [c.label === tab!.title ? c.label : `${tab!.title}, ${c.label}`, c.text]; };

  /** The chat panel's answer to MESSAGES, about the open note's chatPart when WITH_NOTE (unsaved edits included) and the notes matching the question when USE_NOTES (#304); ON_TOOL gets the model's tool calls (`ai_tools`, #963). */
  async function chatAsk(messages: ChatMsg[], withNote: boolean, useNotes: boolean, onPiece: (piece: string) => void, onTool: (e: ToolEvent) => void) {
    const ch = new Channel<string>(onPiece);
    let found: Source[] = [];
    const tools = new Channel<ToolEvent>((e) => {
      if ("sources" in e && e.sources) found = mergeSources(found, e.sources as Source[]);
      onTool(e);
    });
    drafting++;
    chatting = true;
    try {
      const open = tab?.kind === "file" ? tab.path : null;
      const sources = useNotes ? await call<Source[]>("ai_retrieve", { question: messages[messages.length - 1].content, open }) : undefined;
      const answer = await call<string>("ai_chat", { messages, note: withNote && tab?.kind === "file" ? chatNote() : null, open, sources: sources ?? null, onPiece: ch, onTool: tools });
      return { answer, sources: useNotes ? mergeSources(sources, found) : undefined };
    } finally {
      drafting--;
      chatting = false;
    }
  }

  /** Whether ai_exclude keeps the open note from the chat; rechecked when the tab or config changes. */
  let chatExcluded = $state(false);
  $effect(() => {
    const path = cfg && tab?.kind === "file" ? tab.path : null;
    if (path) call<boolean>("ai_excluded", { path }).then((v) => (chatExcluded = v), () => (chatExcluded = false));
    else chatExcluded = false;
  });

  /** Put a chat answer at the cursor (replacing the selection) in the open note. */
  function insertAtCursor(text: string) {
    view.dispatch(view.state.replaceSelection(text), { scrollIntoView: true });
    view.focus();
  }

  async function toggleChat() {
    showChat = !showChat;
    if (showChat) { await tick(); chat?.focus(); }
  }

  /** Drafts and chat answers in progress, for the status line's Cancel button (built-in models only; #149). */
  let drafting = $state(0);
  /** A chat answer is streaming in: cancellable over Ollama too (#210). */
  let chatting = $state(false);

  /** The model download in progress, for the status-line bar. */
  let download = $state<{ id: string; have: number; size: number } | null>(null);

  /** Settings for AI drafts: off, a model in Ollama, or one Margin downloads and runs (#132). */
  async function aiChoose() {
    const c = cfg.config;
    type Model = { id: string; name: string; size: number; ram_gb: number; licence: string; path: string; have: number; ready: boolean; runs: boolean };
    const models = await call<Model[]>("ai_models");
    const gb = (n: number) => `${(n / 1e9).toFixed(1)} GB`;
    const pct = (have: number, size: number) => `${Math.floor((have / size) * 100)}%`;
    const on = (b: string, m = "") => c.ai_model && c.ai_backend === b && (!m || c.ai_model === m) ? "✓ " : "";
    /** Save the choice, then flash MSG (plus the reload's warning, if any). */
    const set = async (backend: string, model: string, msg: string) => {
      const warn: string = await ownCfg(() => call("ai_set", { backend, model }));
      cfg = await loadCfg();
      flash(warn ? `⚠ ${msg} ${warn}` : msg);
    };
    const ollama = async () => {
      const model = (await ask("Ollama model", c.ai_backend === "ollama" && c.ai_model ? c.ai_model : "llama3.2:3b", "as in `ollama pull <model>`"))?.trim();
      if (!model) return;
      await set("ollama", model, `Drafts come from ${model} in Ollama.`);
    };
    const later = (m: Model) => m.runs ? `Drafts come from ${m.name}.` : "This build of Margin can't run it itself; use Ollama.";
    const embedded = async (m: Model) => {
      if (m.ready) return set("embedded", m.id, later(m));
      if (download) return flash(download.id === m.id ? `${m.name} is downloading.` : "Another model is downloading; cancel it first (AI drafts: choose model…).");
      const go = await pick({
        prompt: `Download ${m.name}?`,
        body: `${gb(m.size - m.have)} to download${m.have ? ` (${pct(m.have, m.size)} is already here)` : ""}, saved in\n${m.path}\n\nIt needs ~${m.ram_gb} GB of free RAM to run.\nLicence: ${m.licence}.`,
        items: [{ label: "Download", value: true }, { label: "Not now", value: false }],
      });
      if (!go) return;
      download = { id: m.id, have: m.have, size: m.size };
      const un = await listen<{ id: string; have: number; size: number }>("ai-download", (e) => (download = e.payload));
      try {
        await call("ai_download", { id: m.id });
        await set("embedded", m.id, `${m.name} is downloaded. ${later(m)}`);
      } finally {
        un();
        download = null;
      }
    };
    const run = await pick({
      prompt: "AI drafts",
      items: [
        { label: `${c.ai_model ? "" : "✓ "}Off`, value: () => set(c.ai_backend, "", "AI drafts are off.") },
        { label: `${on("ollama")}Ollama`, detail: c.ai_backend === "ollama" && c.ai_model ? c.ai_model : "a model you run in ollama.com", value: ollama },
        ...models.map((m) => ({
          label: `${on("embedded", m.id)}${m.name}`,
          detail: `${m.ready ? "downloaded" : download?.id === m.id ? `downloading, ${pct(download.have, m.size)}` : m.have ? `${pct(m.have, m.size)} downloaded` : `${gb(m.size)} download`} · needs ~${m.ram_gb} GB RAM · ${m.licence}`,
          value: () => embedded(m),
        })),
        ...(download ? [{ label: "Cancel download", detail: "what's here is kept, so it resumes next time", value: () => call("ai_download_cancel") }] : []),
        ...models.filter((m) => m.have && download?.id !== m.id).map((m) => ({
          label: `Delete ${m.name}`,
          detail: `frees ${gb(m.have)}`,
          value: () => call("ai_model_delete", { id: m.id }).then(() => flash(`Deleted ${m.name}.`)),
        })),
      ],
    });
    await run?.();
  }

  async function draftSummary() {
    if (!cfg.config.ai_model) return flash("Pick a model with AI drafts: choose model… (Space f a) to draft with a local model.");
    const draft = await aiDraft(await call("ai_day_prompt", { dateInput: "today" }), "Send", "Cancel", false);
    if (!draft) return draft === "" && flash("The model sent an empty draft.");
    const path: string = await call("capture_path", { file: journalFile(), journal: true });
    await recorded(() => toFile(path, (text) => call("capture_insert", { text, heading: null, entry: `* Summary\n${draft}` })));
    await journal();
    flash("Draft added under “Summary”: edit it, or Space n u to undo.");
  }

  async function openInbox() {
    await openFile(await call("capture_path", { file: cfg.config.inbox }));
  }

  // ---------------------------------------------------------------- time tracking

  let inboxCount = $state(0);
  // Every save, capture and sync bumps `reload`; recount then (no timer).
  $effect(() => {
    reload;
    call<number>("inbox_count").then((n) => (inboxCount = n), () => {});
  });

  /** Clocks Space t ! interrupted, innermost last (in memory only: dropped on restart, #1293). */
  const interrupted: Clock[] = [];

  async function refreshTc() {
    const next = await call<any>("tc_status");
    const c = resumeOffer(interrupted, tc, next); // compared after the await, so concurrent refreshes don't both pop
    tc = next;
    if (c) act(() => offerResume(c));
  }

  /** Space t !: stack the running clock (or the break's project) and clock in on an interruption; stopping it offers the stacked one back. */
  async function interrupt() {
    await refreshTc();
    const cur = tc.project != null ? { project: tc.project, task: tc.task ?? "" } : tc.on_break != null ? { project: tc.on_break, task: "" } : null;
    const p = await pickProject(cur ? `Interrupt “${cur.project || "Other"}” for` : "Track the interruption on", "Interruption");
    if (!p) return;
    await tcDo("tc_in", { project: p.project || "Interruption", task: "", exportCode: p.code }); // its auto clock-out closes the running session
    if (cur) interrupted.push(cur);
  }

  async function offerResume(c: Clock) {
    const what = (c.project || "Other") + (c.task ? ` / ${c.task}` : "");
    const yes = await pick({ prompt: "Interruption over", items: [{ label: `Resume ${what}`, value: true }, { label: "Not now", value: false }] });
    if (!yes) return;
    await refreshTc();
    if (tc.project != null) return flash(`Already tracking “${tc.project || "Other"}”; ${what} not resumed.`);
    await tcDo("tc_in", { project: c.project, task: c.task, exportCode: null });
  }

  async function tcDo(cmd: string, args?: Record<string, unknown>) {
    flash(await call(cmd, args));
    await refreshTc();
    reload++;
  }

  /** Project picker; new projects also get an export code. Returns null on cancel. */
  async function pickProject(prompt: string, suggested?: string): Promise<{ project: string; code: string | null } | null> {
    const projects: Record<string, { export_code: string; active: boolean }> = await call("tc_projects");
    const names = Object.keys(projects).filter((p) => projects[p].active);
    const rest = names.filter((n) => n !== suggested);
    const items = !suggested ? names : names.includes(suggested) ? [suggested, ...rest] : [{ label: suggested, detail: "new project", value: suggested }, ...rest];
    const project = await pick({ prompt, items, allowCustom: true, hint: "type a name + Ctrl+↵ for a new project" });
    if (project == null) return null;
    let code: string | null = null;
    if (project && !projects[project]) {
      code = await ask(`Export code for the new project “${project}”`, "", "leave empty to use the name");
      if (code == null) return null;
    }
    return { project, code };
  }

  /** Clock in, suggesting project SUGGESTED and, from a task, its heading TITLE first (so its clocked time adds up on it). */
  async function clockIn(suggested?: string, title?: string) {
    if (suggested == null && tab?.kind === "file") {
      const c = await call<{ category: string; title: string }>("org_context", { path: tab.path, text: view.state.doc.toString(), line: curLine0() });
      suggested = c.category;
      // above the first heading org_context returns the note's #+TITLE, which isn't a task
      if (!title && /^\*+ /m.test(view.state.doc.sliceString(0, view.state.doc.lineAt(view.state.selection.main.head).to))) title = c.title;
    }
    const p = await pickProject("Track time on project", suggested);
    if (!p) return;
    const sugg: string[] = await call("tc_suggestions", { project: p.project });
    const items = title?.trim() ? [{ label: title, detail: "this task", value: title }, ...sugg.filter((s) => s !== title)] : sugg;
    const task = (await pick({ prompt: `What are you working on? (optional)`, items, allowCustom: true, hint: "Esc to skip" })) ?? "";
    await tcDo("tc_in", { project: p.project, task, exportCode: p.code });
  }

  async function clockOut() {
    await refreshTc();
    if (tc.project == null) return flash("You're not tracking anything.");
    const note = await ask("What did you do?", tc.task ?? "", "goes into the work diary");
    if (note != null) await tcDo("tc_out", { note });
  }

  async function changeProject() {
    await refreshTc();
    if (tc.project == null) return clockIn();
    const note = await ask(`What did you do on “${tc.project}”?`, tc.task ?? "");
    if (note == null) return;
    const p = await pickProject("Switch to project");
    if (!p) return;
    await call("tc_out", { note });
    await tcDo("tc_in", { project: p.project, task: "", exportCode: p.code });
  }

  /** Back from SINCE–BACK away with a timer running: keep, discard, or discard and stop. */
  async function idleReturn({ since, back }: { since: string; back: string }) {
    await refreshTc();
    if (tc.project == null) return;
    const hm = (t: string) => t.slice(11, 16);
    const mins = Math.round((Date.parse(back) - Date.parse(since)) / 60000);
    const c = await pick({
      prompt: `You were away ${hm(since)}–${hm(back)} (${mins} min) while tracking “${tc.project || "Other"}”`,
      items: [
        { label: "Keep the time", value: "keep" },
        { label: "Discard idle time", detail: `clock back in from ${hm(back)}`, value: "discard" },
        { label: "Discard and stop", detail: `clock out at ${hm(since)}`, value: "stop" },
      ],
    });
    if (c == null || c === "keep") return;
    const note = c === "stop" ? await ask("What did you do?", tc.task ?? "", "goes into the work diary") : "";
    if (note != null) await tcDo("tc_idle", { since, back: c === "stop" ? null : back, note });
  }

  /** Ask WHAT happened (minutes ago, or a time of day) for the running clock; null if none or invalid. */
  async function askWhen(what: string) {
    await refreshTc();
    if (tc.project == null) return void flash("You're not tracking anything.");
    const m = await ask(`When did you actually ${what}?`, "", "minutes ago (25) or a time (14:05)");
    if (!m) return;
    const when = parseWhen(m, new Date());
    if (!when) flash("Enter minutes ago (25) or a time of day (14:05) that is not in the future.");
    return when;
  }

  async function adjustStart() {
    const when = await askWhen("start");
    if (when) await tcDo("tc_adjust", { minutes: Math.round((Date.parse(tc.since) - when.getTime()) / 60000) });
  }

  /** Forgot to stop: clock out at an earlier time. */
  async function stopEarlier() {
    const when = await askWhen("stop");
    if (!when) return;
    const note = await ask("What did you do?", tc.task ?? "", "goes into the work diary");
    if (note != null) await tcDo("tc_out_at", { at: naive(when), note });
  }

  /** Flip the hours-per-tag table on the active weekly/monthly report tab (#1353); the refresh loop keeps the choice. */
  async function toggleReportByTag() {
    const r = tab?.kind === "report" ? tab.report : undefined;
    if (!r || (r.kind !== "weekly" && r.kind !== "monthly")) return flash("Open a weekly or monthly report first.");
    r.byTag = !r.byTag;
    replaceText(tab, await call("tc_report", r));
  }

  async function report(kind: string, title: string, dateInput?: string | null) {
    await openReport(`report:${kind}`, title, await call("tc_report", { kind, dateInput }), { kind, dateInput });
  }

  async function dailyReport() {
    const d = await datePick("Day report for");
    if (d != null && d !== "rm") await report("daily", "Day report", d);
  }

  /** Week report for the Mon-Sun week containing the picked date. */
  async function weeklyReport() {
    const d = await datePick("Week report for", false, undefined, false);
    if (d != null) await report("weekly", "Week report", d);
  }

  /** Month report for the calendar month containing the picked date (empty = this month). */
  async function monthlyReport() {
    const d = await datePick("Month report for", false, undefined, false);
    if (d != null) await report("monthly", "Month report", d);
  }

  /** An invoice note for a project with a rate and a month (#832); a re-run replaces only its `#+NAME: invoice` table. */
  async function invoice() {
    const projects = await call<Record<string, { rate?: number | null }>>("tc_projects");
    const items = Object.keys(projects).filter((p) => (projects[p].rate ?? 0) > 0);
    if (!items.length) return flash("⚠ No project has an hourly rate: set one in Time: project settings (Space t P)");
    const project = await pick({ prompt: "Invoice for project", items });
    if (project == null) return;
    const d = await datePick("Invoice for the month containing", false, undefined, false);
    if (d == null) return;
    await openFile(await call<string>("tc_invoice", { project, dateInput: d }));
    flash("Invoice written; a re-run replaces only its #+NAME: invoice table");
  }

  async function exportCsv() {
    const start = await datePick("Export from");
    if (start == null) return;
    const end = await datePick("Export to");
    if (end == null) return;
    const path = await ask("Save CSV as", join(cfg.export, `time_${tc.profile.toLowerCase()}.csv`));
    if (path) await tcDo("tc_csv", { start, end, path });
  }

  // ---------------------------------------------------------------- export

  /** Export the open note to the export folder; PDF opens the HTML in the browser to print from. */
  async function exportNote(format: "html" | "md" | "pdf") {
    if (!inFile()) return flash("Open a note first.");
    const text = view.state.doc.toString(), diagrams = format === "md" ? null : await svgs(text);
    const path = await exportTo("export_note", { path: tab.path, text, format, diagrams });
    if (path) await exported(path, format === "pdf");
  }

  /** Copy the selection (else the whole note) to the clipboard as Markdown. */
  async function copyMarkdown() {
    if (!inFile()) return flash("Open a note first.");
    const r = view.state.selection.main, text = r.empty ? view.state.doc.toString() : view.state.sliceDoc(r.from, r.to);
    if (!text.trim()) return flash("Nothing to copy.");
    try {
      await navigator.clipboard.writeText(await invoke<string>("export_markdown", { path: tab.path, text }));
      flash("Copied as Markdown");
    } catch { flash("Couldn't copy to the clipboard."); }
  }

  /** Copy the selection (else the whole note) as rich text (HTML + Markdown flavours) to paste into mail or docs. */
  async function copyRichText() {
    if (!inFile()) return flash("Open a note first.");
    const r = view.state.selection.main, text = r.empty ? view.state.doc.toString() : view.state.sliceDoc(r.from, r.to);
    if (!text.trim()) return flash("Nothing to copy.");
    try {
      const [html, md] = await Promise.all([invoke<string>("export_html_fragment", { path: tab.path, text, diagrams: await svgs(text) }), invoke<string>("export_markdown", { path: tab.path, text })]);
      try {
        await navigator.clipboard.write([new ClipboardItem({ "text/html": new Blob([html], { type: "text/html" }), "text/plain": new Blob([md], { type: "text/plain" }) })]);
      } catch {
        // No ClipboardItem support: select a rendered copy and use the legacy copy command.
        const el = document.createElement("div");
        el.contentEditable = "true"; el.innerHTML = html; el.style.cssText = "position:fixed;left:-9999px;top:0";
        document.body.appendChild(el);
        const sel = getSelection()!; sel.removeAllRanges();
        const range = document.createRange(); range.selectNodeContents(el); sel.addRange(range);
        const ok = document.execCommand("copy");
        sel.removeAllRanges(); el.remove(); view.focus();
        if (!ok) throw new Error("copy");
      }
      flash("Copied as rich text");
    } catch { flash("Couldn't copy to the clipboard."); }
  }

  /** The open note plus the notes it links to by id:, as HTML/Markdown pages in a folder that link to each other, or one PDF. */
  async function exportLinked() {
    if (!inFile()) return flash("Open a note first.");
    const depth = await pick({ prompt: "Include notes", items: [{ label: "Linked from this note", value: 1 }, { label: "…and the notes they link to", value: 2 }] });
    if (depth == null) return;
    const format = await pick({
      prompt: "Export as",
      items: [{ label: "HTML", detail: "a page per note", value: "html" }, { label: "Markdown", detail: "a page per note", value: "md" }, { label: "PDF", detail: "one document, print from the browser", value: "pdf" }],
    });
    if (!format) return;
    const text = view.state.doc.toString(), diagrams = format === "md" ? null : await svgs(text);
    const path = await exportTo("export_linked", { path: tab.path, text, depth, format, diagrams });
    if (path) await exported(path, format === "pdf");
  }

  /** Publish the notes tagged `publish_tag` as a static site in `publish_dir`, asked for (and saved) the first time (#1037). */
  async function publishSite() {
    if (!cfg.config.publish_dir) {
      const dir = (await ask("Publish the site to folder", join(cfg.export, "site"), "asked once; change it in Settings → Folders"))?.trim();
      if (!dir) return;
      await ownCfg(() => call("save_config", { values: { publish_dir: dir }, reset: [] }));
      cfg = await loadCfg();
    }
    const [path, n] = await call<[string, number]>("publish_site");
    flash(`✓ Published ${n} note${n === 1 ? "" : "s"}`);
    const open = await pick({ prompt: `Published ${n} note${n === 1 ? "" : "s"} to ${path}`, items: [{ label: "Open it", value: true }, { label: "Done", value: false }] });
    if (open) await call("export_open", { path });
  }

  /** Run export command CMD; if its target exists, ask to overwrite or keep both. Null on cancel. */
  async function exportTo(cmd: string, args: Record<string, unknown>): Promise<string | null> {
    try {
      return await call<string>(cmd, args);
    } catch (e) {
      const m = String(e).match(/^exists:(.*)$/s);
      if (!m) throw e;
      const overwrite = await pick({
        prompt: `${base(m[1])} already exists`,
        items: [{ label: "Overwrite", value: "y" }, { label: "Keep both", detail: "adds (2), (3)… to the name", value: "n" }, { label: "Cancel", value: "" }],
      });
      return overwrite ? call<string>(cmd, { ...args, overwrite: overwrite === "y" }) : null;
    }
  }

  async function exportReport() {
    const t = new Date();
    const day = (m: number, d: number) => new Date(t.getFullYear(), t.getMonth() + m, d).toLocaleDateString("sv-SE");
    let range: string[] | "custom" | null = await pick({
      prompt: "Time report for",
      items: [
        { label: "Last 7 days", value: [day(0, t.getDate() - 7), day(0, t.getDate())] },
        { label: "This month", value: [day(0, 1), day(0, t.getDate())] },
        { label: "Last month", value: [day(-1, 1), day(0, 0)] },
        { label: "Custom range…", value: "custom" },
      ],
    });
    if (range === "custom") {
      const start = await datePick("Report from");
      const end = start && (await datePick("Report to"));
      range = end ? [start, end] : null;
    }
    if (!range) return;
    const fmt = await pick({ prompt: "Export as", items: [{ label: "PDF (print from the browser)", value: "pdf" }, { label: "HTML", value: "html" }] });
    const path = fmt && (await exportTo("export_report", { start: range[0], end: range[1], print: fmt === "pdf" }));
    if (path) await exported(path, fmt === "pdf");
  }

  /** Flash where an export went; PRINT opens it right away, otherwise offer to. */
  async function exported(path: string, print: boolean) {
    if (print) {
      await call("export_open", { path });
      return flash(`Opened ${path} — print it to PDF from the browser`);
    }
    flash(`✓ Exported to ${path}`);
    const open = await pick({ prompt: `Exported to ${path}`, items: [{ label: "Open it", value: true }, { label: "Done", value: false }] });
    if (open) await call("export_open", { path });
  }

  async function switchProfile(name?: string) {
    name ??= await pick({ prompt: `Switch profile (now: ${tc.profile})`, items: cfg.config.profiles });
    if (!name) return;
    await tcDo("tc_switch_profile", { name });
    cfg = await loadCfg();
  }

  async function editSession(s?: Session) {
    if (!s) {
      const d = await datePick("Edit a session on");
      if (d == null) return;
      const ss: Session[] = await call("tc_sessions_on", { dateInput: d });
      if (!ss.length) return flash("No finished sessions that day.");
      s = await pick({
        prompt: "Which session?",
        items: ss.map((s) => ({ label: `${s.start.slice(0, 5)}–${s.end.slice(0, 5)}  ${s.project || "Other"}: ${s.desc || "(no description)"}`, detail: hm(s.hours), value: s })),
      });
      if (!s) return;
    }
    const note = await ask("Description", s.desc);
    if (note == null) return;
    const h = await ask(`Duration in hours (now ${s.hours.toFixed(2)})`, s.hours.toFixed(2));
    if (h == null || h.trim() === "" || isNaN(+h)) return;
    await tcDo("tc_edit_session", { line: s.line, note, oldHours: s.hours, newHours: +h });
  }

  /** Log an ActivityWatch suggestion: confirm the project, add an optional note. */
  async function acceptSuggestion(s: Suggestion) {
    const p = await pickProject(`Log ${s.start.slice(11, 16)}–${s.end.slice(11, 16)} to project`, s.project ?? undefined);
    if (!p) return;
    // A meeting's window titles say little more than its name: no draft.
    const prompt = cfg.config.ai_model && !s.meeting && (await call<string>("ai_note_prompt", { project: p.project || null, task: s.task, apps: s.apps, titles: s.titles }));
    const draft = prompt ? await aiDraft(prompt, "Draft the note", "Write it myself", true) : null;
    const note = await ask("What did you do? (optional)", draft ?? (s.meeting ? `Meeting: ${s.meeting}` : s.task) ?? "", "goes into the work diary");
    if (note == null) return;
    await tcDo("tc_add_session", { start: s.start, end: s.end, project: p.project, exportCode: p.code, note });
    // Another project than guessed: remember it for blocks with this title. The session is logged either way.
    if (p.project && p.project !== s.project && s.titles[0])
      await call("activity_learn", { title: s.titles[0], project: p.project, editor: s.editor }).catch((e) => flash(`Logged, but couldn't remember the project: ${e}`));
  }

  /** Log a finished session on a past day: day, start, end, project, note (the backend refuses overlaps, the future and midnight crossings). */
  async function logSession() {
    const d = await pastDatePick("Log a session on");
    if (d == null) return;
    const day = await call<string>("read_past_date", { input: d }).catch((e) => { flash(String(e)); return null; });
    if (!day) return;
    const time = async (what: string) => {
      const v = await ask(`${what} (HH:MM)`);
      if (v == null) return null;
      const t = dayTime(day, v);
      if (!t) throw new Error(`“${v}” isn't a time like 09:30`);
      return t;
    };
    const start = await time("Start");
    const end = start && (await time("End"));
    if (!end) return;
    const p = await pickProject(`Log ${start.slice(11, 16)}–${end.slice(11, 16)} to project`);
    if (!p) return;
    const note = await ask("What did you do? (optional)", "", "goes into the work diary");
    if (note != null) await tcDo("tc_add_session", { start, end, project: p.project, exportCode: p.code, note });
  }

  /** Accept S after changing its start and end (HH:MM on its day). */
  async function editSuggestion(s: Suggestion) {
    const time = async (what: string, iso: string) => {
      const v = await ask(`${what} (HH:MM)`, iso.slice(11, 16));
      if (v == null) return null;
      const t = dayTime(s.start.slice(0, 10), v);
      if (!t) throw new Error(`“${v}” isn't a time like 09:30`);
      return t;
    };
    const start = await time("Start", s.start);
    const end = start && (await time("End", s.end));
    if (end) await acceptSuggestion({ ...s, start, end });
  }

  /** Log time off like a project switch: kind, first and last day, full day / hours / rest of the day, note. */
  async function timeOff() {
    const codes: Record<string, { export_code: string }> = await call("tc_leave_codes");
    const items = Object.entries(codes).map(([k, c]) => ({ label: k, detail: c.export_code || "no export code", value: k }));
    const kind = ((await pick({ prompt: "Kind of time off", items, allowCustom: true, hint: "type a kind + Ctrl+↵ for a new one" })) as string | null)?.trim().toLowerCase();
    if (!kind) return;
    const first = await datePick("First day off");
    if (first == null) return;
    if (first === "rm") return flash("Choose the first day off.");
    const last = await datePick("Last day off (No date or Esc: just that day)");
    const from = await call<string>("read_date", { input: first });
    const to = last == null || last === "rm" ? from : await call<string>("read_date", { input: last });
    const modes = [{ label: "Full day", value: "full" }, { label: "Hours a day", value: "hours" }, { label: "Rest of the day", detail: "after what you worked", value: "rest" }];
    const mode = await pick({ prompt: "Hours off per day", items: kind === "sick" ? modes : modes.slice(0, 2) });
    if (mode == null) return;
    let hours: number | null = null; // null is a full day, so an empty or 0 answer must refuse (#228)
    if (mode === "hours") {
      const h = await ask("Hours off a day", "4");
      if (h == null) return;
      if (!((hours = +h.replace(",", ".")) > 0)) return flash("Enter the hours off per day.");
    }
    const note = (await ask("Note (optional)", "", "Esc to skip")) ?? "";
    await call("tc_leave_add", { leave: { kind, from, to, hours, rest: mode === "rest", note } });
    flash(`Time off logged: ${kind} ${from}${to !== from ? ` – ${to}` : ""}`);
    await refreshTc();
    reload++;
  }

  async function importEmacs() {
    const dir = await ask(`Import Emacs timeclock files into “${tc.profile}” from`, "~/timeclock");
    if (dir) await tcDo("tc_import", { dir });
  }

  // ---------------------------------------------------------------- updates

  /** Look for a newer release. QUIET (at startup) only mentions it; otherwise offer to install and restart. */
  let version = $state("");

  /** Show release notes in a modal and keep them for "Show what's new". */
  async function showNotes(n: Notes) {
    store("last-notes", JSON.stringify(n));
    await whatsNewDlg!.open(notesTitle(n), notesBody(n));
  }
  async function whatsNew() {
    const n = notesToShow(stored("last-notes", "null"), version);
    if (n) await showNotes(n); else flash("No release notes yet — they are kept after an update.");
  }

  async function checkUpdate(quiet = false) {
    const meta = await call<(ConstructorParameters<typeof Update>[0] & { pacman?: boolean }) | null>("update_check"); // stable or nightly, per config.toml
    const u = meta && new Update(meta);
    if (!u) return quiet || flash("Margin is up to date.");
    if (meta.pacman) return flash(`Margin ${u.version} is available — install its Arch package (margin-bin) from the Releases page.`);
    if (quiet) return flash(`Margin ${u.version} is available — Space f u to install.`);
    const yes = await pick({ prompt: `Install Margin ${u.version}${version ? ` (you have ${version})` : ""} and restart?`, items: [{ label: "Install and restart", value: true }, { label: "Not now", value: false }] });
    if (!yes) return;
    if (!(await readyToLeave("Update: "))) return;
    flash(`Downloading Margin ${u.version}…`);
    if (meta.body) store("pending-notes", JSON.stringify({ from: version, to: u.version, body: meta.body })); // shown after the restart
    await u.download();
    await saveAll(); // the Windows installer closes the app as soon as it starts
    saveSession();
    await u.install();
    await relaunch();
  }

  const timeActions: Record<string, (arg?: any) => unknown> = {
    start: (p?: string) => clockIn(p), stop: clockOut, pause: () => tcDo("tc_break"), resume: () => tcDo("tc_resume"), last: () => tcDo("tc_in_last"), interrupt,
    switch: changeProject, adjust: adjustStart, stopEarlier, editSession: (s) => editSession(s), export: exportCsv, exportReport, projects: () => openView("projects"),
    profile: (n) => switchProfile(n), holidays: () => report("holidays", "Holidays"), daily: dailyReport,
    weekly: weeklyReport, monthly: monthlyReport, doctor: () => report("doctor", "Log check"), backup: () => tcDo("backup_now"),
    backupLog: () => report("backup", "Backup log"), rawLog: () => openFile(cfg.log_path), open: (loc) => openFile(loc.path, loc.line), import: importEmacs, acceptSuggestion, editSuggestion,
    flex: async () => flash(await call("tc_report", { kind: "flex" })), carry: async () => flash(await call("tc_report", { kind: "carry" })), leave: async () => flash(await call("tc_leave_time")), diary: () => openFile(cfg.diary_path),
    timeOff, logSession, estimates: () => estimateReport(),
    rhythm: async () => rhythm!.open((range, project) => call("tc_rhythm", { range, project }), Object.keys(await call<Record<string, unknown>>("tc_projects"))),
    activity: () => {
      const counts = new Map<number, Promise<Record<string, Record<string, number>>>>(); // one activity_counts call per year while open
      const of = (year: number) => counts.get(year) ?? counts.set(year, call("activity_counts", { year })).get(year)!;
      return activity!.open((year, m) => (m === "hours" ? call("tc_activity", { year }) : of(year).then((c) => c[m])), (d) => act(() => dayTimeline(d)), new Date().toLocaleDateString("sv-SE"), cfg?.config.week_start);
    },
  };
  const timeApi: TimeApi = { act, run: async (name, arg) => { await timeActions[name](arg); } };
  const agendaApi: AgendaApi = {
    // A birthday (#1183) is read-only: Agenda only lets "open" through, which shows the person.
    run: (op, it, arg) => { const who = birthdayPerson(it); return who != null ? personView(who) : recorded(async () => { await taskOps[op]({ path: it.path, line: it.line }, it, arg); }); },
    runMany,
    newTask: (s) => act(() => newTask(s ?? "")),
    undo,
    redo,
    act,
    moveOverdue,
    planGap,
    meetingNote: (ev, day) => openMeeting(ev.summary, ev, day, day === new Date().toLocaleDateString("sv-SE")),
    flash,
    confirm: async (msg) => (await pick({ prompt: msg, items: [{ label: "Mark done anyway", value: "yes" }, { label: "Cancel", value: "no" }] })) === "yes",
    pickDate: async () => {
      const input = await datePick("Go to date");
      if (input == null || input === "rm") return null;
      try { return await call<string>("read_date", { input }); } catch { return null; }
    },
  };

  // ---------------------------------------------------------------- commands

  const t = (key: string) => () => timeActions[key]();
  const cmds: Cmd[] = [
    { label: "Command palette", keys: ["Ctrl+K"], leader: "SPC", run: () => palette() },
    { label: "Open note…", keys: ["Ctrl+P"], leader: ".", run: quickOpen },
    { label: "Search in this note (occur)…", leader: "s o", run: occur },
    { label: "Count lines, words and characters (selection or note)", leader: "s c", run: () => {
      const t = tabs[cur];
      if (!isText(t)) return flash("Open a note first.");
      const s = view.state;
      flash(formatCountSummary(countSummary(s, !t?.path || /\.org(_archive)?$/.test(t.path), ed.narrowedRange(s))));
    } },
    { label: "Related notes (by meaning)…", leader: "s r", run: () => act(relatedNotes) },
    { label: "Search in all notes", keys: ["Ctrl+Shift+F"], leader: "/", run: search },
    { label: "New task", keys: ["Ctrl+N"], leader: "a", run: () => newTask() },
    { label: "Capture with template…", leader: "c", run: captureTemplate },
    { label: "Fetch feeds (RSS/Atom → reading list)", run: () => act(() => fetchFeeds()) },
    { label: "New note", keys: ["Ctrl+Shift+N"], leader: "n n", run: newNote },
    { label: "Rename note…", leader: "n r", run: renameNote },
    { label: "Note: duplicate…", leader: "n c", run: () => act(duplicateNote) },
    { label: "Move note to folder…", leader: "n m", run: moveNote },
    { label: "Meeting note from calendar event…", leader: "n N", run: () => act(meetingNote) },
    { label: "Notes: merge into another note…", leader: "n v", run: mergeNote },
    { label: "Delete note… (move to .trash)", leader: "n D", run: trashNote },
    { label: "Restore note from .trash…", leader: "n R", run: restoreNote },
    { label: "Note: show in file manager", leader: "n f", run: () => act(() => (inFile() ? revealItemInDir(tab.path!) : flash("Open a note first."))) },
    { label: "Note: copy file path", leader: "n y", run: () => act(async () => { if (!inFile()) return flash("Open a note first."); await navigator.clipboard.writeText(tab.path!); flash(`Copied ${tab.path}`); }) },
    { label: "Note: copy link to heading at cursor", leader: "n w", run: () => act(async () => {
      if (!inFile()) return flash("Open a note first.");
      await copyHeadingLink({ path: tab.path!, line: curLine0() });
    }) },
    { label: "Note: copy margin:// link to heading at cursor (for other apps)", run: () => act(async () => {
      if (!inFile()) return flash("Open a note first.");
      await copyHeadingLink({ path: tab.path!, line: curLine0() }, true);
    }) },
    { label: "Today's journal", keys: ["Ctrl+J"], leader: "j", run: () => journal() },
    { label: "Note: extract heading at cursor into a new note, leaving a link", leader: "n x", run: () => act(extractNote) },
    { label: "Note: lock (encrypt) the heading at cursor with a passphrase", leader: "n q", run: () => act(cryptLock) },
    { label: "Note: change the passphrase of the locked heading", leader: "n K", run: () => act(cryptRekey) },
    { label: "Note: remove the encryption from the locked heading", run: () => act(cryptRemove) },
    { label: "Note: read or edit a locked heading (decrypted; :w locks it again)", leader: "n Q", run: () => act(cryptView) },
    { label: "Journal for another day…", leader: "n J", run: journalPick },
    { label: "Journal: on this day…", leader: "n t", run: journalOnThisDay },
    { label: "Journal: previous entry", leader: "n [", run: () => journalStep(-1) },
    { label: "Journal: next entry", leader: "n ]", run: () => journalStep(1) },
    { label: "Journal: carry over open items from the previous entry", leader: "n k", run: () => act(journalCarryOver) },
    { label: "Add a line to today's journal", leader: "n e", run: journalEntry },
    { label: "Log a daily metric (mood, energy, sleep)", leader: "n j", run: journalMetric },
    { label: "Journal: metrics trend (sparklines, hours clocked)", leader: "n M", run: metricTrend },
    { label: "Journal: draft summary of today (local model)", leader: "n s", run: draftSummary },
    { label: "Insert link to a note…", keys: ["Ctrl+L"], leader: "n i", ctx: "editor", run: insertLink },
    { label: "Show notes linking here", leader: "n b", run: () => { showBacklinks = !showBacklinks; return refreshBacklinks(); } },
    { label: "Jump to a note linking here…", leader: "n l", run: pickBacklink },
    { label: "Notes: find notes with no links…", leader: "n O", run: findOrphans },
    { label: "Notes: find broken links…", leader: "n L", run: findBrokenLinks },
    { label: "Notes: check web links (dead or moved)…", leader: "n W", run: checkWebLinks },
    { label: "Notes: find :crypt: headings that aren't locked…", run: findUnlockedCrypt },
    { label: "Notes: recently changed…", leader: "n C", run: recentlyChanged },
    { label: "Notes: open a random note, older ones likelier", leader: "n *", run: () => staleNotes(true) },
    { label: "Notes: stale notes (untouched for a year)…", leader: "n Z", run: () => staleNotes(false) },
    { label: "Note: history (git commits; diff, restore, copy)…", leader: "n V", run: () => act(noteHistory) },
    { label: "Notes: browse by tag…", leader: "n T", run: browseTags },
    { label: "Notes: rename or merge a tag (notes and saved views)…", run: () => renameTag() },
    { label: "Notes: replace text in all notes (preview first)…", leader: "n S", run: replaceInNotes },
    { label: "Notes: import a Markdown/Obsidian folder (preview first)…", run: mdImport },
    { label: "Notes: import Kindle / Readwise highlights (one note per book, preview first)…", leader: "n I", run: highlightsImport },
    { label: "Tasks: import from todo.txt / Todoist CSV / Taskwarrior JSON (preview first)…", run: taskImport },
    { label: "Tags: undo a rename or text replace (notes put back)…", run: undoTagRename },
    { label: "People: a person's open tasks and mentions (@name)…", leader: "n @", run: () => personView() },
    { label: "Flashcards: review a deck (due :drill: headings)…", leader: "n d", run: reviewDrill },
    { label: "Note: pin / unpin (pinned notes come first in Ctrl+P)", leader: "n p", run: pinNote },
    { label: "Notes: open a pinned note…", leader: "n P", run: pinnedNotes },
    { label: "Bookmark: add at cursor…", leader: "m m", run: addBookmarkHere },
    { label: "Bookmark: delete…", leader: "m d", run: deleteBookmark },
    { label: "Bookmark: jump to…", leader: "'", run: jumpBookmark },
    { label: "Links: peek at the link at cursor (Enter opens, Esc closes)", keys: ["Shift+Enter"], ctx: "normal", leader: "l p", run: () => { const c = inFile() && ed.citeAtCursor(view); return c ? (peekCite(c), true) : ed.linkAtCursor(view) ? (act(() => peekLink()), true) : (flash("No link here."), false); } },
    { label: "Show note graph", leader: "n g", run: () => { showGraph = !showGraph; return refreshBacklinks(); } },
    { label: "AI chat (local model)", leader: "n a", run: toggleChat },
    { label: "Undo last edit made from a task view or the links panel", leader: "n u", run: () => undo().then(refreshBacklinks) },
    { label: "Redo what Undo last edit took back", leader: "n U", run: () => redo().then(refreshBacklinks) },
    { label: "Follow link or footnote at cursor (also gf, Ctrl+click)", keys: ["Enter"], ctx: "normal", leader: "n o", run: () => (ed.linkAtCursor(view) ? (act(() => followLink()), true) : followFootnote()) },

    { label: "Go to Today", keys: ["Ctrl+1"], leader: "v t", run: () => openView("agenda") },
    { label: "Go to All tasks", keys: ["Ctrl+2"], leader: "v a", run: () => openView("todo") },
    { label: "Go to Inbox", keys: ["Ctrl+3"], leader: "v i", run: openInbox },
    { label: "Inbox: process (walk the entries: schedule, refile, tag, park, drop…)", leader: "v p", run: () => act(processInbox) },
    { label: "Go to Time tracking", keys: ["Ctrl+4"], leader: "v c", run: () => openView("time") },
    { label: "Search tasks…", leader: "v f", run: searchTasks },
    { label: "Today: move overdue scheduled tasks to…", run: () => act(moveOverdue) },
    { label: "Save this search as a view…", leader: "v v", run: saveView },
    { label: "Toggle top bar", keys: ["Ctrl+\\"], leader: "v s", run: () => { topbar = !topbar; store("sidebar", topbar ? "1" : "0"); } },
    { label: "Settings", keys: ["Ctrl+,"], leader: "f c", run: () => openView("settings") },
    { label: "Settings: edit config.toml", leader: "f C", run: editConfig },
    { label: "Write init script types", run: async () => flash((await call<boolean>("write_init_types", { text: marginTypes })) ? "Wrote init/margin.d.ts" : "init/margin.d.ts already exists (left as is)") },
    { label: "Reload init scripts", run: () => { flash("Init scripts reloaded"); return loadInit(); } }, // a script's error replaces the flash
    { label: "AI drafts: choose model…", leader: "f a", run: aiChoose },
    { label: "Ledger: add an entry…", leader: "f l", run: ledgerAdd },
    { label: "Go to Ledger (month totals)", leader: "v l", run: openLedger },
    { label: "Go to Month calendar (planned tasks per day)", leader: "v k", run: () => openView("calendar") },
    { label: "Ledger: export entries as CSV…", leader: "e l", run: ledgerExport },
    { label: "Ledger: import a bank CSV into the inbox for review…", run: ledgerImport },
    { label: "Ledger: accept import entry at cursor", run: ledgerAccept },
    { label: "Ledger: accept all import entries in the inbox", run: ledgerAcceptAll },
    { label: "Save", keys: ["Ctrl+S"], leader: "f s", run: () => saveTab(tab, true) },
    { label: "Reload from disk (discard unsaved changes)", leader: "f r", run: reloadFromDisk },
    { label: "Save all", leader: "f S", run: saveAll },
    { label: "About Margin", run: async () => { await openView("settings"); await tick(); const go = () => document.querySelector(".settings .about")?.scrollIntoView({ block: "nearest" }); go(); setTimeout(go, 300); /* again once async Settings fields (MCP line) have shifted the layout */ } },
    { label: "Check for updates", leader: "f u", run: () => checkUpdate() },
    { label: "Show what's new (notes of the last update)", run: whatsNew },
    { label: "Report a bug (opens a prefilled GitHub issue)", run: () => openUrl(bugReportUrl({ version, os: osName(navigator.userAgent), nightly: !!cfg?.config?.nightly_updates, error: lastError })) },
    { label: "Run setup again…", run: setup },
    { label: "Help: tutorial", leader: "?", run: openTutorial },
    { label: "Switch tab…", leader: "b b", run: switchTab },
    { label: "Alternate tab", run: alternateTab },
    { label: "Next tab (also gt)", keys: ["Ctrl+Tab"], leader: "b n", run: () => cycleTab(1) },
    { label: "Previous tab (also gT)", keys: ["Ctrl+Shift+Tab"], leader: "b p", run: () => cycleTab(-1) },
    { label: "Move tab left", leader: "b <", run: () => moveTab(cur, cur - 1) },
    { label: "Move tab right", leader: "b >", run: () => moveTab(cur, cur + 1) },
    { label: "Close tab (also :q)", leader: "b d", run: () => closeTab() },
    { label: "Split view: open a note on the right…", leader: "w v", run: openSplit },
    { label: "Split view: focus the other pane", leader: "w w", run: swapPane },
    { label: "Split view: close the split", leader: "w c", run: closeSplitSaved },
    { label: "Close other tabs", leader: "b o", run: () => closeOthers() },
    { label: "Close all tabs", leader: "b D", run: () => closeOthers(true) },
    { label: "Workspace: switch (save these tabs, open a saved set)…", leader: "w W", run: () => act(switchWorkspace) },
    { label: "Workspace: save open tabs and split as…", run: () => act(saveWorkspaceAs) },
    { label: "Workspace: delete…", run: () => act(deleteWorkspace) },
    { label: "Navigate: back (to where the last jump left from)", leader: "b h", run: () => navStep("back") },
    { label: "Navigate: forward", leader: "b l", run: () => navStep("forward") },
    { label: "Reopen closed tab", keys: ["Ctrl+Shift+T"], leader: "b u", run: reopenTab },

    { label: "Task: mark done / reopen", leader: "x x", run: () => atCursor("done") },
    { label: "Task: set status…", leader: "x t", run: () => atCursor("state") },
    { label: "Task: next status / later date", keys: ["Shift+ArrowRight"], ctx: "normal", run: () => ed.shiftTimestamp(view, 1, false) || (ed.onHeading(view) && (act(() => atCursor("cycle", 1)), true)) },
    { label: "Task: previous status / earlier date", keys: ["Shift+ArrowLeft"], ctx: "normal", run: () => ed.shiftTimestamp(view, -1, false) || (ed.onHeading(view) && (act(() => atCursor("cycle", -1)), true)) },
    { label: "Task: raise priority / bump date part", keys: ["Shift+ArrowUp"], ctx: "normal", run: () => ed.shiftTimestamp(view, 1) || (ed.onHeading(view) && (act(() => atCursor("priority-up")), true)) },
    { label: "Task: lower priority / bump date part", keys: ["Shift+ArrowDown"], ctx: "normal", run: () => ed.shiftTimestamp(view, -1) || (ed.onHeading(view) && (act(() => atCursor("priority-down")), true)) },
    { label: "Task: set priority…", leader: "x p", run: () => atCursor("priority") },
    { label: "Task: schedule…", leader: "x s", run: () => atCursor("schedule") },
    { label: "Task: due date…", leader: "x d", run: () => atCursor("deadline") },
    { label: "Task: rename…", leader: "x e", run: () => atCursor("title") },
    { label: "Task: tags…", leader: "x g", run: () => atCursor("tags") },
    { label: "Task: park as someday/maybe / activate again", run: () => atCursor("someday") },
    { label: "Someday/maybe review (parked tasks: s schedules, # removes someday to activate, A archives)", run: () => act(() => openSearch("Someday/maybe", "tag:someday")) },
    { label: "Task: set effort…", leader: "x E", run: () => atCursor("effort") },
    { label: "Task: add a note…", leader: "x z", run: () => atCursor("note") },
    { label: "Task: move to…", leader: "x m", run: () => atCursor("move") },
    { label: "Task: copy to…", leader: "x M", run: () => atCursor("copy") },
    { label: "Task: clone with date shift…", leader: "x C", run: () => atCursor("clone") },
    { label: "Task: archive", leader: "x A", run: () => atCursor("archive") },
    { label: "Task: blocked by… (:BLOCKER:)", leader: "x B", run: () => act(addBlocker) },
    { label: "Task: remove blocker…", leader: "x b", run: () => act(removeBlocker) },
    { label: "Task: toggle :ORDERED: (children in order)", leader: "x O", run: () => { const loc = editorLoc(); if (!loc) return flash("Open a note and put the cursor on a heading first."); if (!ed.headings(view.state).some((h) => h.line <= loc.line)) return flash(noHeading); act(() => recorded(() => edit(loc, "ordered"))); } },
    { label: "Note: archive all done tasks", leader: "x a", run: () => act(archiveDone) },
    { label: "Tasks: stuck projects (open subtasks, no next action)…", leader: "x S", run: () => act(stuckProjects) },
    { label: "Tasks: goals (:GOAL: headings, progress, days left)…", leader: "x G", run: () => act(goalsView) },
    { label: "Task: waiting on someone… (WAIT, who, follow-up)", leader: "x W", run: () => atCursor("waiting") },
    { label: "Tasks: waiting for (by person, how long)…", leader: "x w", run: () => act(waitingView) },
    { label: "Habits: overview (streaks, completion rate)", leader: "x H", run: () => act(() => openView("habits")) },
    { label: "Task: track time on it", leader: "x i", run: () => atCursor("clockIn") },
    { label: "New heading / list item / table row below", keys: ["Alt+Enter"], ctx: "editor", leader: "x h", run: tableOr("rowBelow", () => ed.newItem(view)) },
    { label: "New task heading below", keys: ["Alt+Shift+Enter"], ctx: "editor", leader: "x n", run: () => ed.newHeading(view, kw().todo[0]) },
    { label: "Turn line into heading / back", leader: "x *", run: () => inFile() && ed.toggleHeading(view) },
    { label: "Toggle checkbox (or click it)", leader: "x c", run: () => inFile() && ed.toggleCheckbox(view) },
    { label: "Task headings -> checklist (selection or siblings at cursor)", leader: "x K", run: () => { if (!inFile()) return; const n = ed.tasksToChecklistAt(view, kw().todo, kw().done); flash(n < 0 ? "Can't convert: child headings, drawers or other metadata would be lost" : n ? `${n} item${n > 1 ? "s" : ""} made (SCHEDULED/DEADLINE dropped)` : "No task headings here"); } },
    { label: "Checklist -> task headings (selection or list at cursor)", leader: "x k", run: () => { if (!inFile()) return; const n = ed.checklistToTasksAt(view, kw().todo[0], kw().done[0]); flash(n ? `${n} task${n > 1 ? "s" : ""} made` : "No checklist here"); } },
    { label: "Update progress cookies [2/5]", leader: "x u", run: () => inFile() && ed.updateCookies(view) },
    { label: "Sort headings under the cursor…", leader: "x o", run: () => act(sortHeadings) },
    { label: "List: renumber ordered list", leader: "x r", run: () => inFile() && ed.renumberList(view) },
    { label: "Go to heading…", keys: ["Ctrl+Shift+O"], leader: "n h", run: goToHeading },
    { label: "Go to heading in any note…", leader: "n H", run: goToHeadingAnywhere },
    { label: "Promote heading / move table column left", keys: ["Alt+H"], ctx: "editor", run: tableOr("colLeft", () => ed.shiftHeading(view, -1)) },
    { label: "Demote heading / move table column right", keys: ["Alt+L"], ctx: "editor", run: tableOr("colRightMove", () => ed.shiftHeading(view, 1)) },
    { label: "Promote heading with children / delete table column", keys: ["Alt+Shift+H"], ctx: "editor", run: tableOr("delCol", () => ed.shiftHeading(view, -1, true)) },
    { label: "Demote heading with children / insert table column", keys: ["Alt+Shift+L"], ctx: "editor", run: tableOr("colRight", () => ed.shiftHeading(view, 1, true)) },
    { label: "Move heading / list item / table row up", keys: ["Alt+K"], ctx: "editor", run: tableOr("rowUp", () => ed.moveItem(view, -1) || ed.moveSubtree(view, -1)) },
    { label: "Move heading / list item / table row down", keys: ["Alt+J"], ctx: "editor", run: tableOr("rowDown", () => ed.moveItem(view, 1) || ed.moveSubtree(view, 1)) },
    { label: "Table: delete row", keys: ["Alt+Shift+K"], ctx: "editor", leader: "T d", run: tableCmd("delRow") },
    { label: "Table: insert row below", keys: ["Alt+Shift+J"], ctx: "editor", leader: "T j", run: tableCmd("rowBelow") },
    { label: "Table: insert row above", leader: "T k", run: tableCmd("rowAbove") },
    { label: "Table: insert column right", leader: "T l", run: tableCmd("colRight") },
    { label: "Table: insert column left", leader: "T H", run: tableCmd("colBefore") },
    { label: "Table: delete column", leader: "T h", run: tableCmd("delCol") },
    { label: "Table: add separator line below", leader: "T -", run: tableCmd("sep") },
    { label: "Table: align", leader: "T a", run: tableCmd("align") },
    { label: "Table: recalculate formulas (#+TBLFM)", leader: "T r", run: tableCmd("recalc") },
    { label: "Table: edit formulas…", leader: "T f", run: tableFormulas },
    { label: "Table: sort by this column", leader: "T s", run: tableCmd("sort") },
    { label: "Table: sort by this column, descending", leader: "T S", run: tableCmd("sortDesc") },
    { label: "Table: convert selection (CSV/TSV) to table", leader: "T c", run: () => (inFile() && ed.convertToTable(view)) || flash("Select lines of comma-, tab- or semicolon-separated values first.") },
    { label: "Table: copy table as CSV", leader: "T y", run: () => act(async () => {
      const csv = inFile() && ed.tableCsv(view);
      if (!csv) return flash("Put the cursor in a table first.");
      await navigator.clipboard.writeText(csv).then(() => flash("Copied the table as CSV"), () => flash("Couldn't copy to the clipboard."));
    }) },
    { label: "Insert table…", leader: "i t", run: insertTable },
    { label: "Insert code block…", leader: "i c", run: insertCodeBlock },
    { label: "Insert quote block", leader: "i q", run: () => inFile() && ed.insertBlock(view, "quote") },
    { label: "Insert snippet… (or type <key, then Tab)", run: () => act(async () => {
      if (!inFile()) return flash("Open a note first.");
      if (!cfg?.snippets?.length) return flash("No snippets yet: add them in Settings → Snippets.");
      const s = await pick({ prompt: "Insert snippet", items: cfg.snippets.map((s: ed.Snippet) => ({ label: `<${s.key}`, detail: s.text.split("\n")[0], value: s })) });
      if (s) await ed.insertSnippet(view, s);
      view.focus();
    }) },
    { label: "Insert web link…", leader: "i w", run: insertWebLink },
    { label: "Insert link to a note…", leader: "i l", run: insertLink },
    { label: "Insert transclusion (show a heading from another note here)…", leader: "i T", run: insertTransclusion },
    { label: "Insert link to the clipboard URL with its page title", leader: "i U", run: insertTitledLink },
    { label: "Run the code block or #+CALL: line at the cursor into #+RESULTS: (opt-in: Run code blocks setting)", keys: ["Ctrl+Enter"], leader: "i r", ctx: "editor", run: runBlock },
    { label: "Notes: run all code blocks in the note, in order (org-babel-execute-buffer)", run: () => act(() => runAll(false)) },
    { label: "Notes: run the code blocks in this subtree, in order (org-babel-execute-subtree)", run: () => act(() => runAll(true)) },
    { label: "Notes: tangle code blocks to files (#+begin_src … :tangle path)", run: () => act(tangleNote) },
    { label: "Insert date…", leader: "i d", run: insertDate },
    { label: "Insert footnote (Enter on [fn:N] jumps there and back)", leader: "i f", run: () => inFile() && ed.insertFootnote(view) },
    { label: "Clean up unused attachments…", run: cleanAttachments },
    { label: "Bold the selection / word (Ctrl+B in insert mode)", leader: "i b", run: () => inFile() && ed.emphasis(view, "*") },
    { label: "Italic the selection / word (Ctrl+I in insert mode)", leader: "i i", run: () => inFile() && ed.emphasis(view, "/") },
    { label: "Code the selection / word", leader: "i ~", run: () => inFile() && ed.emphasis(view, "~") },
    { label: "Strike through the selection / word", leader: "i +", run: () => inFile() && ed.emphasis(view, "+") },
    { label: "Insert horizontal rule", leader: "i -", run: () => inFile() && ed.insertText(view, "\n-----\n") },
    { label: "View: narrow to heading at cursor / widen", leader: "v n", run: () => {
      if (!inFile()) return flash("Open a note first.");
      if (!ed.narrowToggle(view)) return flash("Put the cursor under a heading of an org note first.");
      countWords(view.state, false);
    } },
    { label: "View: toggle outline (headings of this note)", leader: "v o", run: toggleOutline },
    { label: "View: zen mode (hide top bar and status bar)", leader: "v z", run: () => { zen = !zen; if (zen) closeDrawer(); } },
    { label: "Toggle monospace font for notes", leader: "v m", run: () => { monoFont = !monoFont; store("mono-font", monoFont ? "1" : "0"); } },
    { label: "View: cycle theme (system / light / dark)", leader: "v d", run: async () => {
      const next = nextTheme(cfg?.config.theme);
      await ownCfg(() => call("save_config", { values: { theme: next }, reset: [] }));
      cfg = await loadCfg();
      flash(`Theme: ${next || "system"}`);
    } },
    { label: "View: pick a theme (look and its layout)", run: async () => {
      const names = ["classic", "retro", "emacs", ...(await call<string[]>("list_looks"))];
      const cur = cfg?.config.look || "classic";
      const name = (await pick({ prompt: "Theme", items: names.map((n) => ({ label: n, detail: n === cur ? "current" : undefined, value: n as unknown })) })) as string | null;
      if (name == null) return;
      // A user look's `/* layout: NAME */` header sets the layout too; built-ins and header-less files leave it alone, except that leaving the emacs layout resets it.
      const layout = await layoutForLook(name, (name) => call<string | null>("read_look", { name }), cfg?.config.layout);
      await ownCfg(() => call("save_config", { values: { look: name === "classic" ? "" : name, ...(layout != null && { layout }) }, reset: [] }));
      cfg = await loadCfg();
      flash(`Theme: ${name}${layout ? ` · layout ${layout}` : ""}`);
    } },
    { label: "View: reset zoom (Ctrl/Cmd+= / - / 0 zoom in / out / reset)", leader: "v 0", run: resetZoom },
    { label: "Fold / unfold all headings (Tab folds one)", keys: ["Shift+Tab"], ctx: "normal", run: () => ed.orgShiftTab(view) },

    { label: "Time: start tracking", leader: "t i", run: t("start") },
    { label: "Time: stop", leader: "t o", run: t("stop") },
    { label: "Time: take a break", leader: "t b", run: t("pause") },
    { label: "Time: resume after break", leader: "t r", run: t("resume") },
    { label: "Time: clock in last session (its project and task again)", leader: "t j", run: t("last") },
    { label: "Time: switch project", leader: "t c", run: t("switch") },
    { label: "Time: interrupt (clock in on an interruption; stopping it offers the previous clock back)", leader: "t !", run: t("interrupt") },
    { label: "Time: I started earlier…", leader: "t a", run: t("adjust") },
    { label: "Time: I stopped earlier…", leader: "t O", run: t("stopEarlier") },
    { label: "Time: day report", leader: "t t", run: t("daily") },
    { label: "Time: week report", leader: "t s", run: t("weekly") },
    { label: "Time: month report", leader: "t m", run: t("monthly") },
    { label: "Time: show flex balance", leader: "t f", run: t("flex") },
    { label: "Time: show rounding carry-over", run: t("carry") },
    { label: "Time: when to leave today", leader: "t w", run: t("leave") },
    { label: "Time: public holidays", leader: "t h", run: t("holidays") },
    { label: "Time: export CSV…", leader: "t e", run: t("export") },
    { label: "Time: invoice for project… (billable hours × rate into invoices/<project>-<month>.org)", leader: "t I", run: () => act(invoice) },
    { label: "Time: switch profile…", leader: "t p", run: () => switchProfile() },
    { label: "Time: project settings", leader: "t P", run: t("projects") },
    { label: "Time: open work diary", leader: "t d", run: t("diary") },
    { label: "Time: edit raw log", leader: "t E", run: t("rawLog") },
    { label: "Time: edit a session…", leader: "t S", run: () => editSession() },
    { label: "Time: back up now", leader: "t B", run: t("backup") },
    { label: "Time: check log for problems", leader: "t D", run: t("doctor") },
    { label: "Time: backup log", leader: "t L", run: t("backupLog") },
    { label: "Time: log time off…", leader: "t l", run: t("timeOff") },
    { label: "Time: log a past session…", leader: "t n", run: t("logSession") },
    { label: "Time: update dynamic blocks (#+BEGIN: clocktable / tasks) in this note", leader: "t u", run: () => act(updateClockTables) },
    { label: "Weekly, monthly or yearly review into today's journal (re-run replaces the marked block)", leader: "t R", run: () => act(review) },
    { label: "Today: evening shutdown (walk today's open tasks: done, tomorrow, next week…)", leader: "t q", run: () => act(shutdown) },
    ...([["for 10 min", 10], ["for 1 h", 60], ["until tomorrow 9:00", null]] as const).map(([when, minutes]) => ({ label: `Reminders: snooze the last one ${when}`, run: () => act(async () => flash((await call<string | null>("remind_snooze", { minutes })) ?? "No reminder to snooze.")) })),
    { label: "Today: plan the day (walk overdue, due-soon and undated A/B tasks: today, tomorrow, a date…)", leader: "t g", run: () => act(planDay) },
    { label: "Time: weekly/monthly report by tag (toggle the hours-per-tag table)", leader: "t G", run: () => act(toggleReportByTag) },
    { label: "Time: estimates vs actuals (how far off are my :EFFORT: guesses?)…", leader: "t A", run: () => act(estimateReport) },
    { label: "Time: day timeline (sessions, tasks closed, notes edited)…", leader: "t T", run: () => act(dayTimeline) },
    { label: "Time: when do I work? (weekday x hour heatmap)", leader: "t H", run: t("rhythm") },
    { label: "Time: activity calendar (clocked hours per day over a year)", leader: "t Y", run: t("activity") },
    { label: "Time: import from Emacs…", leader: "t M", run: t("import") },

    { label: "Export: note as HTML", leader: "e h", run: () => exportNote("html") },
    { label: "Export: note as Markdown", leader: "e m", run: () => exportNote("md") },
    { label: "Export: copy note as Markdown", leader: "e c", run: copyMarkdown },
    { label: "Export: copy note as rich text", leader: "e C", run: copyRichText },
    { label: "Export: note as PDF", leader: "e p", run: () => exportNote("pdf") },
    { label: "Export: note and linked notes…", leader: "e a", run: exportLinked },
    { label: "Export: publish notes tagged :publish: as a static site", leader: "n E", run: publishSite },
    { label: "Export: time report (HTML/PDF)…", leader: "e t", run: exportReport },
  ];
  /** `cmds` without the areas hidden in Settings (`hidden_areas`): palette, keys and Space menu all use this. */
  /** The focused pane's editor, for `margin.buffer`. */
  const scriptView = () => { if (!isText(tab)) throw new Error("no text buffer is focused"); return view; };
  const initHost: Host = {
    config: () => cfg.config,
    setConfig: (k, v) => (cfg.config[k] = v),
    buffer: {
      get path() { return tab?.kind === "file" ? tab.path : undefined; },
      text: () => scriptView().state.doc.toString(),
      selection: () => { const s = scriptView().state, r = s.selection.main; return { from: r.from, to: r.to, text: s.sliceDoc(r.from, r.to) }; },
      insert: (text: string) => { const v = scriptView(); v.dispatch(v.state.replaceSelection(text)); },
      replace: (from: number, to: number, text: string) => scriptView().dispatch({ changes: { from, to, insert: text } }),
    },
    reload: () => loadInit(),
  };
  /** The current run of the init scripts (config dir `init/*.ts`, `*.js`): its commands, key bindings, hooks and config overrides. */
  let init = session(initHost, flash);
  let userCmds = $state<Cmd[]>([]), userBinds = $state.raw(new Map<string, string[]>());
  /** config with this session's `margin.config.set` overrides on top (never written to config.toml). */
  async function loadCfg() {
    const c = await call<any>("config");
    Object.assign(c.config, init.over);
    return c;
  }
  /** Load the bundled packages (`src/lib/packages/`, minus `disabled_packages`), then run the init scripts, dropping all the
   *  previous run added: at startup and from "Reload init scripts" / `margin.reload()`. */
  async function loadInit() {
    const scripts = await toJs(await call<{ name: string; text: string }[]>("list_init_scripts"), flash);
    const had = Object.keys(init.over).length;
    init = session(initHost, flash);
    if (had) cfg = await loadCfg();
    loadPackages(init.api, cfg.config.disabled_packages ?? [], flash);
    init.run(scripts, cmds.map((c) => c.label));
    userCmds = [...init.cmds];
    userBinds = new Map(init.binds);
    init.emit("startup");
  }
  const shownCmds = $derived(visibleCmds(applyBinds(mergeCmds(cmds, userCmds), userBinds), cfg?.config.hidden_areas ?? []));

  const GROUPS: Record<string, string> = { f: "Files & settings", n: "Notes & journal", x: "Task at cursor", i: "Insert", T: "Table", m: "Bookmarks", s: "Search", t: "Time tracking", e: "Export", v: "Go to & view", b: "Tabs", w: "Split view", l: "Links" };
  const leader: MenuNode[] = $derived.by(() => {
    const root: MenuNode[] = Object.entries(GROUPS).map(([key, label]) => ({ key, label, children: [] }));
    for (const c of shownCmds) {
      if (!c.leader) continue;
      const [a, b] = c.leader.split(" ");
      const node = { key: b ?? a, label: c.label.replace(/^(Task|Time|Export|Bookmark): /, ""), run: () => act(c.run) };
      if (b) root.find((g) => g.key === a)!.children!.push(node);
      else root.unshift(node);
    }
    return root.filter((g) => !g.children || g.children.length); // e.g. Split view while it's off
  });

  const pretty = (k: string) =>
    k.replace("ArrowRight", "→").replace("ArrowLeft", "←").replace("ArrowUp", "↑").replace("ArrowDown", "↓").replace("Ctrl", isMac ? "⌘" : "Ctrl");

  async function palette() {
    const recents = parseRecents(stored("palette-recent", "[]"));
    const c: Cmd | null = await pick({
      prompt: "Run a command",
      items: sortByRecent(shownCmds, recents).map((c) => ({ label: c.label, detail: [recents.includes(c.label) && "recent", c.keys?.map(pretty).join(" / "), c.leader && `Space ${c.leader}`].filter(Boolean).join(" · "), value: c })),
    });
    if (c) { store("palette-recent", JSON.stringify(pushRecent(recents, c.label))); act(c.run); }
  }

  /** Emacs menu bar (#1448): menu NAME's palette commands in the picker (hidden ones left out); no NAME (F10) picks a menu first. */
  async function menuBar(name?: string) {
    name ??= ((await pick({ prompt: "Menu bar", items: MENUS.map(([n]) => n), keys: Object.fromEntries(MENUS.map(([n]) => [n[0].toLowerCase(), n])) })) as string | null) ?? undefined;
    const labels = MENUS.find(([n]) => n === name)?.[1];
    if (!labels) return;
    const items = labels.flatMap((l) => shownCmds.filter((c) => c.label === l)).map((c) => ({ label: c.label, detail: [c.keys?.map(pretty).join(" / "), c.leader && `Space ${c.leader}`].filter(Boolean).join(" · "), value: c }));
    const c = (await pick({ prompt: name!, items })) as Cmd | null;
    if (c) act(c.run);
  }

  // ---------------------------------------------------------------- keys

  /** "ctrl+shift+f" style name for a key event (letters by physical key, so Alt works on macOS). */
  function combo(e: KeyboardEvent) {
    const k = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5) : e.key;
    return `${e.ctrlKey || e.metaKey ? "ctrl+" : ""}${e.altKey ? "alt+" : ""}${e.shiftKey ? "shift+" : ""}${k}`.toLowerCase();
  }

  /** Under 1000 px the graph / links panels are drawers over the pane (see the CSS); Esc outside the editor or a click on the pane closes them. */
  const drawerOpen = () => (showGraph || showBacklinks || showChat || showOutline || !!peek) && matchMedia("(max-width: 999px)").matches;
  const closeDrawer = () => { showGraph = showBacklinks = showChat = showOutline = false; peek = null; };

  function onKey(e: KeyboardEvent) {
    if (picker?.isOpen() || menu?.isOpen() || taskDialog?.isOpen() || tableDialog?.isOpen() || formulaDialog?.isOpen() || drill?.isOpen() || metrics?.isOpen() || whatsNewDlg?.isOpen() || rhythm?.isOpen() || activity?.isOpen()) return;
    const inEditor = isText(tab) && view.contentDOM.contains(e.target as Node);
    if (peek && (e.key === "Escape" || e.key === "Enter") && (e.target as Element).closest?.(".peek")) { e.preventDefault(); e.stopPropagation(); closePeek(e.key === "Enter"); return; }
    if (e.key === "Escape" && !inEditor && drawerOpen()) { closeDrawer(); e.preventDefault(); return; }
    if (e.key === "Escape" && !inEditor && zen) { zen = false; e.preventDefault(); return; } // in the editor Esc is Vim's
    const idle = inEditor && ed.vimIdle(view);
    // F10 opens the emacs layout's menu bar (#1448), not while typing in Vim insert mode
    if (e.key === "F10" && !e.ctrlKey && !e.altKey && !e.metaKey && document.documentElement.dataset.layout === "emacs" && (!inEditor || idle)) { e.preventDefault(); e.stopPropagation(); act(() => menuBar()); return; }
    const c = combo(e);
    for (const cmd of shownCmds) {
      if (!cmd.keys?.some((k) => k.toLowerCase() === c)) continue;
      if (cmd.ctx && !(inEditor && tab.kind === "file" && (cmd.ctx === "editor" || idle))) continue;
      const r = cmd.run();
      if (r === false) return;
      e.preventDefault();
      e.stopPropagation();
      if (r instanceof Promise) r.catch((err) => flash(`⚠ ${err}`));
      return;
    }
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement;
    if (e.key === " " && !e.ctrlKey && !e.altKey && !e.metaKey && (inEditor ? idle : !typing)) {
      e.preventDefault();
      e.stopPropagation();
      menu!.show();
    }
  }

  // ---------------------------------------------------------------- lifecycle

  // ---------------------------------------------------------------- live sync

  let syncing = false;
  const saveTimers = new Map<string, ReturnType<typeof setTimeout>>();

  /** Replace a tab's text with TEXT without marking it edited. */
  function replaceText(t: Tab, text: string) {
    const st = stateOf(t);
    const old = st.doc.toString();
    if (old === text) return;
    syncing = true;
    try {
      const v = viewOf(t);
      if (v) ed.applyText(v, text);
      else t.state = updateOff(t, ed.diffChange(old, text));
    } finally {
      syncing = false;
    }
  }

  /** Bring open tabs, views, backlink lists and the timer up to date with the disk; PATHS (the watcher's changed paths) limits the re-reads; REFRESH (the watcher's subset that can alter notes, agenda or timer) lets attachments skip the rest.
   *  If every changed path is an open tab holding what it last saved (our own save coming back), skip the views, timer and backlinks: writeTab refreshed them. */
  async function doSync(paths?: string[], refresh?: string[]) {
    const echo = new Set<string>();
    for (const t of tabs) {
      if (t.kind !== "file" || !changed(t.path!, paths)) continue;
      const disk = ((await call("read_file", { path: t.path })) as string).replace(/\r\n?/g, "\n");
      // Deleted or moved away (reads as ""): keep the text and `saved`, flag it, don't autosave it back.
      t.missing = disk === "" && !!t.saved && !(await call<boolean>("file_exists", { path: t.path }));
      if (!t.missing && disk === t.saved) echo.add(t.path!);
      if (t.missing || disk === t.saved || disk === stateOf(t).doc.toString()) continue;
      if (t.dirty) mergeFromDisk(t, disk);
      else replaceText(t, disk);
      t.saved = disk;
    }
    // Reports even then: writeTab doesn't regenerate them after a save of the time log or the diary.
    for (const t of tabs) if (t.kind === "report" && t.report) replaceText(t, await call("tc_report", t.report));
    if (paths && refresh && onlyEchoes(paths, refresh, echo)) return; // our own save, or an attachment (pasted image)
    await pruneMissing(paths);
    reload++;
    await refreshTc();
    await refreshBacklinks();
  }

  /** Drop notes that no longer exist from the recent and pinned lists and the closed tabs (other files are kept); with PATHS, only checks those. */
  async function pruneMissing(paths?: string[]) {
    const ps = [...new Set([...recent, ...pinned, ...closed.flatMap((c) => ("path" in c ? [c.path] : [])), ...navHist.back.map((h) => h.path), ...navHist.fwd.map((h) => h.path)])].filter((p) => p.startsWith(cfg.notes) && p.endsWith(".org") && p !== renaming && changed(p, paths));
    const have = await Promise.all(ps.map((p) => call<boolean>("file_exists", { path: p })));
    const gone = new Set(ps.filter((_, i) => !have[i]));
    if (gone.size) pruneRecent((p) => !gone.has(p));
  }

  /** The file changed on disk while T has unsaved edits: apply the disk change too if the two
   *  edits don't overlap (e.g. a diary line appended while you edit above it); otherwise flag it. */
  function mergeFromDisk(t: Tab, disk: string) {
    const st = stateOf(t);
    const change = ed.mergeEdits(t.saved!, st.doc.toString(), disk);
    if (!change) {
      t.conflict = true;
      flash(`⚠ “${t.title}” was changed elsewhere while you edited it. :w keeps yours, Space f r loads theirs.`);
      return;
    }
    syncing = true;
    try {
      const v = viewOf(t);
      if (v) v.dispatch({ changes: change });
      else t.state = updateOff(t, change);
    } finally {
      syncing = false;
    }
    // Your edits were undone back to the saved text: the tab now matches the disk.
    if (stateOf(t).doc.toString() === disk) Object.assign(t, { dirty: false, conflict: false });
  }

  async function reloadFromDisk() {
    if (!inFile()) return;
    if (tab.missing) return flash(`“${tab.title}” is gone from disk; :w recreates it.`);
    const disk = ((await call("read_file", { path: tab.path })) as string).replace(/\r\n?/g, "\n");
    replaceText(tab, disk);
    Object.assign(tab, { saved: disk, dirty: false, conflict: false });
    flash("Reloaded from disk.");
  }

  /** `:q!` / `:bd!`: forget T's unsaved edits so closing it doesn't write them. */
  function discardEdits(t?: Tab) {
    if (t?.crypt) t.dirty = false; // :q! closes a decrypted tab without asking
    if (t?.kind !== "file") return;
    clearTimeout(saveTimers.get(t.key));
    t.dirty = false;
  }

  /** `:e NAME` opens the note NAME matches (path, file name or title), creating it when none does; `:e` / `:e!` reload this one from disk. */
  async function editNote(name: string, force: boolean) {
    if (name === "#") return alternateTab();
    if (!name) return tab?.dirty && !force ? flash("Unsaved edits — :e! discards them and reloads from disk.") : reloadFromDisk();
    const [files, titles] = await Promise.all([call<string[]>("list_files"), call<Record<string, string>>("note_titles")]);
    const f = findNote(name, files, new Map(Object.entries(titles)), cfg.notes);
    await (f ? openFile(f) : createNote(name));
  }

  // Coalesce bursts of change events into one sync at a time.
  let syncChain = Promise.resolve();
  let syncQueued = false;
  let syncPaths: string[] | undefined;
  let syncRefresh: string[] | undefined;
  /** Sync with the disk; PATHS (the watcher's changed paths) narrows it, none checks everything. */
  function syncFromDisk(paths?: string[], refresh?: string[]) {
    if (!cfg) return; // still starting up (focus/fs event before config loads); startup prunes anyway
    completionData = null;
    if (syncQueued) return void ((syncPaths = mergeChanged(syncPaths, paths)), (syncRefresh = mergeChanged(syncRefresh, refresh)));
    syncQueued = true;
    syncPaths = paths;
    syncRefresh = refresh;
    syncChain = syncChain.then(async () => {
      syncQueued = false;
      await doSync(syncPaths, syncRefresh).catch((e) => flash(`⚠ ${e}`));
    });
  }

  /** Store attachments for the open note (ADD returns each link target) and link them at POS. */
  async function attach(add: (note: string) => Promise<string>[], pos?: number) {
    if (!inFile()) return flash("Open a note first.");
    const links = await Promise.all(add(tab.path!));
    ed.insertText(view, links.map((l) => `[[file:${l}]]`).join("\n"), pos);
    flash(`📎 Attached ${links.length} file${links.length > 1 ? "s" : ""}`);
  }

  /** Pasted spreadsheet cells become a table; pasted images are saved as pasted-YYYYMMDD-HHMMSS.png in the note folder's images folder. */
  function onPaste(e: ClipboardEvent) {
    const file = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
    // Spreadsheet cells (TSV) become an org table, even when the clipboard also holds an image of them.
    if (inFile() && ed.pasteTable(view, e.clipboardData?.getData("text/plain") ?? "")) {
      e.preventDefault();
      e.stopPropagation();
      return flash("Pasted as a table — u to undo");
    }
    if (!file && inFile()) {
      // A URL pasted over a one-line selection links the selection (Ctrl/Cmd+V only; vim's p fires no paste event).
      const url = asUrl(e.clipboardData?.getData("text/plain") ?? ""), sel = ed.lineSelection(view);
      if (url && sel) {
        e.preventDefault();
        e.stopPropagation();
        ed.replaceRange(view, sel.from, sel.to, linkFor(url, sel.text));
      }
      return;
    }
    if (!file || !inFile()) return;
    e.preventDefault();
    e.stopPropagation();
    const d = new Date();
    const ext = file.type.slice(6).replace("jpeg", "jpg").replace(/\+.*/, "");
    const name = `pasted-${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}.${ext}`;
    act(async () => {
      const bytes = new Uint8Array(await file.arrayBuffer());
      await attach((note) => [invoke<string>("attach_bytes", bytes, { headers: { note: encodeURIComponent(note), name: encodeURIComponent(name) } })]);
    });
  }

  /** Lists attachments and images no note links to; the picked ones (or all) move to their folder's .trash/. */
  async function cleanAttachments() {
    const files = await call<string[]>("unused_attachments");
    if (!files.length) return flash("Every attachment is linked from a note.");
    const all = `Move all ${files.length} to .trash`;
    const v = await pick({ prompt: "Unused attachments — pick one to move to .trash, or all", items: [{ label: all, value: files }, ...files.map((f) => ({ label: rel(f), value: [f] }))] });
    if (!v) return;
    await call("trash_attachments", { files: v });
    flash(`🗑 Moved ${v.length} file${v.length > 1 ? "s" : ""} to .trash`);
  }

  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) {
      message = "This page only works inside the app window — run `npm run tauri dev` instead of opening it in a browser.";
      return;
    }
    const gotVersion = getVersion().then((v) => (version = v), () => ""); // show nothing if it fails
    act(async () => {
      cfg = await loadCfg();
      loadInit().catch((e) => flash(`⚠ init scripts: ${e}`));
      view = new EditorView({ parent: editorEl! });
      ed.hooks.save = () => act(() => saveTab(tab, true));
      ed.hooks.saveAll = () => act(saveAll);
      ed.hooks.close = (force) => act(() => { if (force) discardEdits(tab); return closeTab(); });
      ed.hooks.edit = (name, force) => act(() => editNote(name, force));
      ed.hooks.closeAll = (force) => act(() => { if (force) tabs.forEach(discardEdits); return closeOthers(true); });
      ed.hooks.alternate = alternateTab;
      ed.hooks.listTabs = () => act(switchTab);
      ed.hooks.closeTab = (name, force) => {
        const n = name.trim(), q = n.toLowerCase();
        const i = n === "#" ? altTab(prevKey, tabs, cur) : findTab(n, tabs, cfg.notes, true); // exact only: closing is destructive
        if (i < 0) {
          const near = n === "#" ? [] : tabs.filter((t) => t.title.toLowerCase().includes(q)).slice(0, 3).map((t) => t.title);
          return flash(n === "#" ? "No alternate tab" : near.length ? `No exact match; did you mean: ${near.join(", ")}?` : `No open tab matches “${n}”`);
        }
        act(() => { if (force) discardEdits(tabs[i]); return closeTab(i); });
      };
      ed.hooks.buffer = (name) => {
        if (name.trim() === "#") return alternateTab();
        const i = findTab(name, tabs, cfg.notes);
        i < 0 ? flash(name.trim() ? `No open tab matches “${name.trim()}”` : "Argument required") : act(() => show(i));
      };
      ed.hooks.follow = (target) => act(() => followLink(target ?? ed.linkAtCursor(view)));
      ed.hooks.tab = (d) => act(() => cycleTab(d));
      ed.hooks.snippets = () => cfg?.snippets ?? [];
      ed.hooks.ask = (name) => ask(name);
      ed.hooks.completions = completions;
      ed.hooks.readNote = readNote;
      ed.hooks.split = (name) => exAct(() => splitNote(name));
      ed.hooks.newSplit = (title) => exAct(() => newSplit(title));
      ed.hooks.only = () => (key2 == null ? flash("Already only one window") : exAct(closeSplitSaved));
      ed.hooks.closePane = () => exAct(closePane);
      ed.hooks.saveAs = (name) => (name ? act(() => renameNote(name)) : flash("Argument required")); // renaming saves first
      ed.hooks.help = () => act(openTutorial);
      await openView("agenda");
      requestAnimationFrame(() => (motion = true)); // nothing animates on first load
      await restoreSession();
      await pruneMissing();
      const n = notesToShow(stored("pending-notes", "null"), await gotVersion); // after an update (#513); kept if the version is unknown
      if (n) await showNotes(n);
      if (n || (await gotVersion)) store("pending-notes", "");
      const [tut, first] = await call<[string, boolean]>("tutorial");
      if (first) {
        await setup().catch((e) => flash(`⚠ ${e}`));
        await openFile(tut);
      }
      await refreshTc();
      act(autoRecurring);
      act(async () => openPaths(await call("take_open_paths")));
      if (cfg.config_error) flash(`⚠ config.toml couldn't be loaded (${cfg.config_error}); Margin keeps running on the last good settings (defaults if it never loaded). The file is untouched.`);
      if (!import.meta.env.DEV) checkUpdate(true).catch(() => {}); // offline or no release yet: stay quiet
      await unlisten.catch(() => {}); // an external write before the listener and config were ready fired no usable event: catch up once (#1556)
      syncFromDisk();
    });
    const timer = setInterval(() => (act(refreshTc), act(autoFeeds), act(autoRecurring)), 60_000);
    const blur = () => (saveSession(), act(saveAll));
    const focus = () => syncFromDisk();
    const unlisten = listen<{ paths: string[]; refresh: string[] }>("fs-changed", (e) => syncFromDisk(e.payload.paths, e.payload.refresh));
    // config.toml edited outside the app: apply it (a broken file keeps the current settings).
    const unlistenCfg = listen("config-changed", () => act(async () => {
      const own = Date.now() < ownCfgUntil; // judged on arrival: the awaits below can outlast the window
      let warn = "";
      const err = await call<string>("reload_config").then((w) => ((warn = w), ""), String);
      cfg = await loadCfg();
      reload++;
      syncFromDisk();
      await refreshTc();
      if (!err && own) return; // our own write: "recreated" stays
      flash(err ? `⚠ config.toml changed on disk: ${err}` : `config.toml changed on disk — settings reloaded.${warn ? ` ⚠ ${warn}` : ""}`);
    }));
    // A real quit (tray Quit, closing the window when it doesn't hide to the tray): save, ask about clashing edits, then answer (quit.rs).
    let quitting = false;
    const unlistenLooks = listen("looks-changed", () => looksRev++);
    const unlistenQuit = listen("quit-requested", () => act(async () => {
      if (quitting) return;
      quitting = true;
      let ok = false;
      try {
        await call("quit_reply", { answer: "wait" });
        ok = await readyToLeave("Quit: ", () => call("quit_reply", { answer: "show" }));
      } finally {
        quitting = false;
        await call("quit_reply", { answer: ok ? "go" : "cancel" });
      }
    }));
    const unlistenTray = listen<string>("tray", (e) => act(() => (e.payload === "today" ? journal() : timeActions[e.payload]?.())));
    const unlistenOpen = listen<{ path: string; line: number }>("open-entry", (e) => act(() => openFile(e.payload.path, e.payload.line)));
    const unlistenForget = listen("crypt-forget", () => act(cryptForget));
    // Without an idle source in the backend, forget after idle_threshold_minutes without input here instead.
    let forgetTimer: ReturnType<typeof setTimeout> | undefined, noIdleSource = false;
    const armForget = () => {
      clearTimeout(forgetTimer);
      const m = cfg?.config.idle_threshold_minutes ?? 0;
      if (noIdleSource && m > 0) forgetTimer = setTimeout(() => act(async () => (await call("crypt_forget"), cryptForget())), m * 60_000);
    };
    call<boolean>("idle_has_source").then((has) => ((noIdleSource = !has), armForget()), () => {});
    for (const ev of ["keydown", "pointerdown"]) window.addEventListener(ev, armForget, true);
    const unlistenIdle = listen<{ since: string; back: string }>("idle", (e) => act(() => idleReturn(e.payload)));
    // Quick capture (global shortcut or `margin --capture`): a task, or a template if there are any.
    // The payload says the window was hidden before, so hide it again.
    const unlistenCapture = listen<{ hidden: boolean }>("capture", (e) => act(() => capture(e.payload.hidden)));
    const unlistenOpenPath = listen<Parameters<typeof openPaths>[0]>("open-path", (e) => act(() => openPaths(e.payload)));
    // Dropped files (real paths from Tauri) are copied next to the note and linked where they land.
    const unlistenDrop = getCurrentWebview().onDragDropEvent((e) => {
      const pl = e.payload, over = pl.type !== "leave";
      const at = pl.type !== "leave" ? { x: pl.position.x / devicePixelRatio, y: pl.position.y / devicePixelRatio } : null;
      const p = at ? dropPane(at) : 0; // the pane under the pointer, not the focused one (#882)
      const t = p === side ? tab : tabs.find((x) => x.key === key2);
      if (pl.type !== "drop") {
        const r = (p ? splitEl! : editorEl!.parentElement!).getBoundingClientRect();
        dropCue = over && t?.kind === "file" ? { title: t.title, style: `left:${r.left + 6}px;top:${r.top + 6}px;width:${r.width - 12}px;height:${r.height - 12}px` } : null;
        return;
      }
      dropCue = null;
      if (pl.type !== "drop" || !pl.paths.length || !at) return;
      const paths = pl.paths;
      act(async () => {
        await focusPane(p, false);
        await attach((note) => paths.map((src) => call<string>("attach_file", { note, src })), view.posAtCoords(at) ?? undefined);
      });
    });
    for (const el of [editorEl!, splitEl!]) el.addEventListener("paste", onPaste, true);
    if (zoom !== 1) getCurrentWebview().setZoom(zoom).catch(() => {});
    window.addEventListener("keydown", onZoomKey, true);
    window.addEventListener("wheel", onZoomWheel, { passive: false });
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", blur);
    window.addEventListener("beforeunload", saveSession);
    window.addEventListener("focus", focus);
    return () => {
      clearInterval(timer);
      unlisten.then((f) => f());
      unlistenCfg.then((f) => f());
      unlistenTray.then((f) => f());
      unlistenQuit.then((f) => f());
      unlistenLooks.then((f) => f());
      unlistenOpen.then((f) => f());
      unlistenIdle.then((f) => f());
      unlistenForget.then((f) => f());
      clearTimeout(forgetTimer);
      for (const ev of ["keydown", "pointerdown"]) window.removeEventListener(ev, armForget, true);
      unlistenCapture.then((f) => f());
      unlistenOpenPath.then((f) => f());
      unlistenDrop.then((f) => f());
      window.removeEventListener("keydown", onZoomKey, true);
      window.removeEventListener("wheel", onZoomWheel);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", blur);
      window.removeEventListener("beforeunload", saveSession);
      window.removeEventListener("focus", focus);
    };
  });

  const NAV: { label: string; icon: string; keys: string; on: (t?: Tab) => boolean; run: () => unknown }[] = [
    { label: "Today", icon: "◎", keys: "1", on: (t) => t?.kind === "agenda", run: () => openView("agenda") },
    { label: "Tasks", icon: "☑", keys: "2", on: (t) => t?.key === "todo", run: () => openView("todo") },
    { label: "Inbox", icon: "⇣", keys: "3", on: (t) => !!t?.path && cfg && base(t.path) === base(cfg.config.inbox), run: openInbox },
    { label: "Journal", icon: "✎", keys: "J", on: (t) => !!t?.path && cfg && t.path.includes(sep() + cfg.config.daily_dir + sep()), run: () => journal() },
    { label: "Time", icon: "◷", keys: "4", on: (t) => t?.kind === "time", run: () => openView("time") },
  ];
</script>

<div class="app" class:mono={monoFont} class:zen>
  {#if topbar && !zen && cfg}
    <header class="topnav" data-region="nav">
      <span class="logo" aria-hidden="true">m</span>
      <span class="menus">{#each MENUS as [name]}<button title="{name} menu (F10)" onclick={() => act(() => menuBar(name))}>{name}</button>{/each}</span>
      <nav class="views" class:has-ind={ind.on} bind:this={viewsEl}>
        <span class="ind" class:slide={motion} class:on={ind.on} style:transform="translate({ind.x}px, {ind.y}px)" style:width="{ind.w}px" style:height="{ind.h}px" aria-hidden="true"></span>
        {#each NAV as n}
          <button class:on={n.on(tab)} title="{n.label}{n.label === 'Inbox' && inboxCount > 0 ? ` — ${inboxCount} item${inboxCount > 1 ? 's' : ''}` : ''} ({pretty('Ctrl')}+{n.keys})" onclick={() => act(n.run)}><span class="ico">{n.icon}</span><span class="lbl">{n.label}</span>{#if n.label === "Inbox" && inboxCount > 0}<span class="badge">{inboxCount}</span>{/if}<kbd>{n.keys}</kbd></button>
        {/each}
        <button class:on={tab?.kind === "file" && !NAV.some((n) => n.on(tab))} title="Open a note ({pretty('Ctrl')}+P)" onclick={() => act(quickOpen)}><span class="ico">▤</span><span class="lbl">Notes</span><kbd>P</kbd></button>
        {#each cfg.config.views ?? [] as v, i}
          <button class="saved" class:fold={i >= fit} class:on={tab?.key === `search:${v.query}`} onclick={() => act(() => openSearch(v.name, v.query))} title={v.query}><span class="ico">⌕</span><span class="lbl">{v.name}</span></button>
        {/each}
        <!-- always rendered, so fitViews can measure it -->
        <button class="more" class:fold={!folded.length} class:on={folded.some((v) => tab?.key === `search:${v.query}`)} title="More saved views" onclick={() => act(moreViews)}><span class="ico">⋯</span><span class="lbl">More</span></button>
      </nav>
      <span class="grow"></span>
      <button class="cmdk" title="Search or run a command ({pretty('Ctrl')}+K)" onclick={() => act(palette)}><span class="ico">⌕</span><span class="lbl">Search or run a command…</span><kbd>{pretty("Ctrl")} K</kbd></button>
      <button class="set" class:on={tab?.kind === "settings"} title="Settings ({pretty('Ctrl')}+,)" onclick={() => act(() => openView("settings"))}><span class="ico">⚙</span></button>
      <div class="clockchip" class:on={tc.project != null} class:long={tc.project != null && overLong(tc.since, cfg.config.max_session_hours, new Date())}>
        <button class="what" title="Time tracking ({pretty('Ctrl')}+4)" onclick={() => act(() => openView("time"))}>
          <span class="dot"></span>
          <b>{tc.project != null ? tc.project || "No project" : tc.on_break != null ? `Break · ${tc.on_break}` : "Not tracking"}</b>
          <span class="today">{tc.today}</span>
          <!-- tc is refetched every minute, which re-runs this -->
          {#if tc.project != null}{@const f = focusLeft(tc.since, cfg.config.focus_minutes, new Date())}{#if f}<span class="focus" class:due={f === "break due"}>· {f}</span>{/if}{/if}
        </button>
        {#if tc.project != null}
          <button onclick={() => act(t("pause"))} title="Take a break">Pause</button>
          <button onclick={() => act(t("stop"))} title="Stop tracking">Stop</button>
        {:else if tc.on_break != null}
          <button onclick={() => act(t("resume"))}>Resume</button>
        {:else}
          <button onclick={() => act(t("start"))}>Start</button>
        {/if}
        {#if tc.backup_error}<span class="warn" title={tc.backup_error}>⚠ <span>Backup failed</span></span>{/if}
      </div>
    </header>
  {/if}

  <div class="maincol" data-region="body">
    <nav class="tabs" data-region="tabs">
      {#each tabs as t, i (t.key)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="tab" class:cur={i === cur} class:cur2={t.key === key2} class:dragging={dragTab?.from === i} class:dropat={dragTab && dragTab.over === i && dragTab.from !== i} onpointerdown={(e) => tabPointerDown(e, i)} onmousedown={(e) => e.button === 1 && e.preventDefault()} onauxclick={(e) => e.button === 1 && act(() => closeTab(i))}>
          <button title={t.path ? rel(t.path) : t.title} onclick={() => act(() => show(i))}>{t.title}{t.dirty ? " •" : ""}</button>
          <button class="x" title="Close" onclick={() => act(() => closeTab(i))}>×</button>
        </div>
      {/each}
    </nav>

    <main data-region="main" class:drawer-left={drawerLeft} bind:this={mainEl}>
      {#if dropCue}<div class="drop-cue" style={dropCue.style}>Drop to attach to {dropCue.title}</div>{/if}
      <div class="pane" onpointerdowncapture={() => { if (drawerOpen()) closeDrawer(); act(() => focusPane(0, false)); }} onfocusin={() => focusIn(0)}>
        <div class="editor" bind:this={editorEl} style:display={isText(leftTab) ? "block" : "none"}></div>
        {#if cfg}
          {#each tabs.filter((t) => t.kind === "agenda" || t.kind === "todo" || t.kind === "time" || t.kind === "projects" || t.kind === "ledger" || t.kind === "habits" || t.kind === "calendar" || t.kind === "settings") as v (v.key)}
            <div class="view" data-key={v.key} style:display={v === leftTab ? "block" : "none"}>
              {#if v.kind === "time"}
                <Time api={timeApi} active={v === leftTab} {reload} />
              {:else if v.kind === "projects"}
                <Projects api={timeApi} active={v === leftTab} {reload} />
              {:else if v.kind === "ledger"}
                <Ledger api={timeApi} active={v === leftTab} {reload} />
              {:else if v.kind === "habits"}
                <Habits api={timeApi} active={v === leftTab} {reload} />
              {:else if v.kind === "calendar"}
                <MonthCalendar api={timeApi} active={v === leftTab} {reload} done={kw().done ?? []} weekStart={cfg.config.week_start} open={(day) => { agendaGoto = { day }; act(async () => { await openView("agenda"); await tick(); agendaGoto = null; }); }} />
              {:else if v.kind === "settings"}
                <Settings {version} active={v === leftTab} {reload} config={cfg.config} defaults={cfg.defaults} error={cfg.config_error} missing={cfg.config_missing} save={saveSettings} recreate={recreateConfig} edit={() => act(editConfig)} />
              {:else}
                <Agenda mode={v.kind as "agenda" | "todo"} goto={v.kind === "agenda" ? agendaGoto : null} api={agendaApi} active={v === leftTab} {reload} {...kw()} query={v.query} title={v.query != null ? v.title : undefined} time={timeApi} logDone={!!cfg.config.log_done} weekStart={cfg.config.week_start} tagColors={cfg.config.tag_colors} dayStart={cfg.config.day_plan_start} dayEnd={cfg.config.day_plan_end} />
              {/if}
            </div>
          {/each}
        {/if}
      </div>
      <!-- split view (#874): the right pane's editor; hidden, not removed, so its view survives closing the split -->
      <div class="editor split" bind:this={splitEl} style:display={key2 != null ? "block" : "none"} onpointerdowncapture={() => act(() => focusPane(1, false))} onfocusin={() => focusIn(1)}></div>
      {#if showOutline}
        <aside class="links outline" data-region="side">
          <h3>Outline <small>{tab?.kind === "file" ? outline.length : 0}</small></h3>
          {#if tab?.kind === "file"}<Outline tagColors={cfg?.config.tag_colors} items={outline} active={outlineActive} jump={(l) => act(() => openFile(tab.path!, l))} />{:else}<p>Open a note to see its outline.</p>{/if}
        </aside>
      {/if}
      {#if showGraph}
        <aside class="links" data-region="side">
          <h3>Graph <small>{graph?.nodes.length ?? 0}</small></h3>
          {#if graph?.nodes.length}<Graph {graph} open={(p) => act(() => openFile(p))} />{:else}<p>Open a note to see its links.</p>{/if}
        </aside>
      {/if}
      <!-- hidden, not removed, so the chat survives closing the panel -->
      <aside class="links chat" data-region="side" style:display={showChat ? null : "none"}><Chat bind:this={chat} ask={chatAsk} open={(p, l) => openFile(p, l)} note={tab?.kind === "file" ? tab.title : null} noteLabel={() => chatPart().label} insert={tab?.kind === "file" ? insertAtCursor : undefined} excluded={chatExcluded} /></aside>
      {#if peek}
        {#key peek}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <aside class="links peek" data-region="side" tabindex="0" use:peekView={peek}>
            <h3 title={peek.path}>Peek · {niceName(peek.path)}{peek.line ? `:${peek.line + 1}` : ""}</h3>
            <p>{peek.path.startsWith("@") ? "Esc closes" : "Enter opens · Esc closes"}</p>
          </aside>
        {/key}
      {/if}
      {#if showBacklinks}
        <aside class="links" data-region="side">
          <h3>Linked from <small>{backlinks.length}</small></h3>
          {#each backlinks as b}
            <button onclick={() => act(() => openFile(b.path, b.line))}><strong>{b.title}</strong><span>{b.text}</span></button>
          {:else}
            <p>No notes link here yet. Use {pretty("Ctrl")}+L in another note to add one.</p>
          {/each}
          {#if mentions.length}
            <h3>Unlinked mentions <small>{mentions.length}</small></h3>
            {#each mentions as m}
              <div class="mention">
                <button onclick={() => act(() => openFile(m.path, m.line))}><strong>{m.title}</strong><span>{m.text}</span></button>
                <button class="link-it" title="Turn into a link" onclick={() => act(() => linkMention(m))}>Link</button>
              </div>
            {/each}
          {/if}
        </aside>
      {/if}
    </main>

    <footer class="status" data-region="status">
      {#if isText(tab)}<span class="mode">{mode.toUpperCase()}</span>{/if}
      <span class="file">{tab?.path ? rel(tab.path) : ""}{tab?.missing ? " • deleted on disk (:w recreates it)" : tab?.conflict ? " • changed on disk (:w keeps yours, Space f r reloads)" : tab?.dirty ? " • unsaved" : ""}</span>
      {#if isText(tab)}<span class="pos">{pos} {scrollPos}</span><span class="words" class:done={wordsDone}>{words}</span>{/if}
      {#if isText(tab) && narrowed}<span class="narrowed" title="Only this heading is shown; saving keeps the whole note">Narrowed to {narrowed} · Space v n widens</span>{/if}
      <span class="msg" role="status" aria-live="polite">{message}</span>
      {#if download}<progress class="dl" max={download.size} value={download.have} title="Downloading the AI model ({Math.floor((download.have / download.size) * 100)}%); cancel it in AI drafts: choose model…"></progress>{/if}
      {#if drafting && (cfg.config.ai_backend === "embedded" || chatting)}<button class="hint cancel" onclick={() => act(() => call("ai_draft_cancel"))}>Drafting… cancel</button>{/if}
      <button class="hint" onclick={() => act(palette)}>Space menu · {pretty("Ctrl")}+K commands</button>
    </footer>
  </div>
</div>

<Picker bind:this={picker} />
<Menu bind:this={menu} root={leader} />
<TaskDialog bind:this={taskDialog} />
<TableDialog bind:this={tableDialog} />
<FormulaDialog bind:this={formulaDialog} />
<Drill bind:this={drill} />
<Metrics bind:this={metrics} />
<WhatsNew bind:this={whatsNewDlg} />
<Rhythm bind:this={rhythm} />
<Activity bind:this={activity} />

<style>
  :global(html, body) { margin: 0; height: 100%; background: var(--bg); color: var(--fg); font: var(--fs-base) var(--sans); overflow: hidden; }
  :global(button) { font-family: inherit; }
  .app { display: flex; flex-direction: var(--layout-shell); height: 100vh; }
  .app.mono { --editor-font: var(--mono); }
  :global(.cm-plain) { font-family: var(--mono); }
  .maincol { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--canvas); }

  /* top bar (round-5 mockups, #251): logo, views (the open one a raised card), search, settings, clock chip */
  .topnav { display: flex; align-items: center; gap: var(--s2); padding: var(--s2) var(--s4); background: var(--canvas); flex: none; min-width: 0; order: var(--layout-nav-order); }
  .topnav button { background: none; border: 0; color: var(--dim); cursor: pointer; font-size: var(--fs-md); display: flex; align-items: center; gap: 7px; padding: 6px 10px; border-radius: 10px; white-space: nowrap; transition: background-color 120ms var(--ease), color 120ms var(--ease), box-shadow 120ms var(--ease); }
  .topnav button:hover { color: var(--fg); }
  .topnav button:focus-visible { outline: none; box-shadow: var(--ring); }
  .logo { width: 28px; height: 28px; border-radius: 9px; background: var(--accent); color: var(--bg); font: 700 15px/28px var(--sans); text-align: center; margin-right: var(--s2); flex: none; }
  .views { display: flex; gap: 2px; min-width: 0; overflow-x: auto; scrollbar-width: none; position: relative; }
  .views button { position: relative; } /* above the indicator */
  .views .fold { position: absolute; left: 0; top: 0; visibility: hidden; pointer-events: none; }
  .ind { position: absolute; left: 0; top: 0; border-radius: 10px; background: var(--card); box-shadow: var(--soft); opacity: 0; pointer-events: none; }
  .ind.on { opacity: 1; }
  .ind.slide { transition: transform 180ms var(--ease), width 180ms var(--ease), opacity 120ms var(--ease); }
  .views.has-ind button.on { background: none; box-shadow: none; }
  @media (prefers-reduced-motion: reduce) { .ind.slide { transition: none; } }
  .views button.on, .set.on { background: var(--card); color: var(--fg); box-shadow: var(--soft); font-weight: 500; }
  .views button.on .ico, .set.on .ico { color: var(--link); }
  .views button.on kbd { display: none; }
  .grow { flex: 1; }
  .badge { background: var(--link); color: var(--bg); font-size: var(--fs-sm); font-weight: 600; line-height: 1; padding: 2px 6px; border-radius: 10px; font-variant-numeric: tabular-nums; }
  .ico { width: 16px; text-align: center; line-height: 1; font-size: var(--fs-lg); }
  .topnav .cmdk { width: 250px; flex: 0 1000 250px; min-width: 100px; background: var(--card); box-shadow: var(--soft); padding: 6px var(--s3); }
  .cmdk .lbl { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; }
  kbd { font: 10px var(--mono); color: var(--dim); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 0 var(--s1); background: var(--bg); }
  .clockchip { display: flex; align-items: center; gap: 2px; background: var(--card); box-shadow: var(--soft); border-radius: 20px; padding: 2px var(--s1); flex: none; }
  .clockchip button { padding: 3px var(--s2); border-radius: 16px; font-size: var(--fs-sm); }
  .clockchip button:not(.what):hover { background: var(--active); }
  .clockchip .what b { color: var(--fg); font-weight: 600; max-width: 160px; overflow: hidden; text-overflow: ellipsis; }
  .clockchip .today { font-family: var(--mono); }
  .clockchip.on .today { color: var(--done); }
  .clockchip .focus { color: var(--dim); white-space: nowrap; }
  .clockchip .focus.due { color: var(--todo); }
  .clockchip.long .today { color: var(--todo); }
  .clockchip.long .dot { background: var(--todo); }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--dim); flex: none; }
  .clockchip.on .dot { background: var(--done); }
  .warn { color: var(--todo); font-size: var(--fs-xs); padding-right: var(--s2); white-space: nowrap; }

  /* open tabs as pills on the canvas, the current one a raised card (round-5 mockups, #251) */
  .tabs { display: flex; gap: var(--s1); padding: var(--s1) var(--s4) var(--s2); overflow-x: auto; scrollbar-width: none; flex: none; min-height: 26px; order: var(--layout-tabs-order); }
  .tab { display: flex; align-items: center; border-radius: 20px; flex: none; transition: background-color 120ms var(--ease), box-shadow 120ms var(--ease); }
  .tab:hover { background: var(--active); }
  .tab button { background: none; border: 0; color: var(--dim); padding: var(--s1) 2px var(--s1) var(--s3); font-size: var(--fs-sm); cursor: pointer; white-space: nowrap; display: flex; align-items: center; width: 100%; border-radius: 20px; }
  .tab button:focus-visible { outline: none; box-shadow: var(--ring); }
  .tab .x { padding: 2px var(--s2) 2px var(--s1); opacity: 0; font-size: var(--fs-base); }
  .tab:hover .x, .tab.cur .x { opacity: 0.7; }
  .tab.dragging { opacity: 0.6; }
  .tab.dropat { box-shadow: var(--ring); }
  .tab.cur { background: var(--card); box-shadow: var(--soft); }
  .tab.cur button { color: var(--fg); font-weight: 500; }
  .tab.cur2 { background: color-mix(in srgb, var(--card) 50%, transparent); } /* the other pane's note (#874) */
  main { flex: 1; display: flex; flex-direction: var(--layout-main); min-height: 0; }
  .pane { flex: 1; min-width: 0; position: relative; }
  .drop-cue { position: fixed; z-index: 5; border: 2px dashed var(--accent); border-radius: 8px; pointer-events: none; display: flex; align-items: flex-end; justify-content: center; padding-bottom: var(--s5); color: var(--accent); font-weight: 600; background: color-mix(in srgb, var(--accent) 6%, transparent); }
  .editor, .view { height: 100%; }
  /* the editor as a card on the canvas: border-box keeps CodeMirror (own scroller, Vim ex-line) inside the padding */
  .editor { box-sizing: border-box; padding: 0 var(--s4) var(--s3); }
  .editor.split { flex: 1; min-width: 0; padding-left: 0; }
  .editor :global(.cm-editor) { background: var(--card); border-radius: var(--r); box-shadow: var(--soft); overflow: hidden; }
  /* Graph, Chat and Linked from: each panel its own card */
  .links { width: min(280px, 35vw); background: var(--card); border-radius: var(--r); box-shadow: var(--soft); margin: 0 var(--s4) var(--s3) 0; overflow-y: auto; padding: 10px var(--s2); flex: none; }
  .links h3 { margin: var(--s1) 6px var(--s2); font-size: var(--fs-sm); color: var(--dim); text-transform: uppercase; letter-spacing: 0.05em; }
  .links button { display: block; width: 100%; text-align: left; background: none; border: 0; color: var(--fg); padding: 6px; border-radius: var(--radius); cursor: pointer; }
  .links button:hover { background: var(--active); }
  .links button span { display: block; color: var(--dim); font-size: var(--fs-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .links p { color: var(--dim); margin: 6px; font-size: var(--fs-sm); }
  .links.chat { width: min(360px, 40vw); overflow: hidden; }
  .links.peek { width: min(420px, 40vw); outline: none; }
  .links.peek:focus-visible { box-shadow: var(--soft), var(--ring); }
  .mention { display: flex; align-items: center; }
  .mention button:first-child { min-width: 0; }
  .links .link-it { width: auto; flex: none; color: var(--link); font-size: var(--fs-sm); }
  .zen .status { display: none; }
  .status { display: flex; gap: var(--s3); align-items: center; padding: 0 var(--s4) var(--s2); color: var(--dim); font: var(--fs-xs) var(--mono); flex: none; min-height: 20px; order: var(--layout-status-order); }
  .mode { color: var(--bg); background: var(--accent); padding: 0 6px; border-radius: var(--radius-sm); font-weight: 700; }
  .file, .words { color: var(--dim); }
  .pos, .menus { display: none; } /* the emacs layout shows them (theme.css) */
  .words.done { color: var(--accent, var(--dim)); }
  .narrowed { color: var(--accent); }
  .msg { color: var(--fg); flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dl { width: 120px; height: 8px; accent-color: var(--accent); }
  .hint { background: none; border: 0; color: var(--dim); font: var(--fs-xs) var(--sans); cursor: pointer; }
  /* narrow windows: compact top bar < 1200, links drawer < 1000, icon-only top bar < 760, short status bar < 560 */
  @media (max-width: 999px) {
    main { position: relative; }
    .editor.split { display: none !important; }
    .links { position: absolute; right: 0; top: 0; bottom: 0; width: min(320px, 85vw); z-index: 10; box-shadow: var(--shadow); box-sizing: border-box; margin: 0; border-radius: var(--r) 0 0 var(--r); }
    main.drawer-left .links { left: 0; right: auto; border-radius: 0 var(--r) var(--r) 0; }
  }
  @media (max-width: 1199px) {
    .views kbd, .cmdk .lbl, .clockchip .warn span { display: none; }
    .topnav .cmdk { width: auto; flex: none; min-width: 0; }
  }
  @media (max-width: 759px) {
    .topnav { gap: 2px; padding: var(--s1) var(--s2); }
    .logo { margin-right: var(--s1); }
    .views button, .topnav .cmdk { padding: 6px 8px; }
    .topnav .lbl, .topnav kbd, .clockchip b, .clockchip .warn, .clockchip .focus:not(.due), .clockchip button:not(.what) { display: none; }
  }
  @media (max-width: 559px) {
    .status .file, .status .words, .hint:not(.cancel) { display: none; }
  }
</style>
