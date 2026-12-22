import { AREAS } from "./areas.ts";
import { PACKAGES } from "./packages/index.ts";

/** A config.toml setting on the settings page. KIND defaults to text; lists are edited one item per line,
 *  numbers (a list of them) on one line. SUGGEST: picks offered for a text field, which stays free.
 *  WHEN: shown only while it holds for the saved config. */
export type Field = { key: string; label: string; kind?: "text" | "number" | "numbers" | "bool" | "list" | "multiline" | "choice"; hint?: string; step?: number | "any"; options?: string[]; choices?: string[]; suggest?: [value: string, label: string][]; when?: (config: Record<string, unknown>) => boolean };
export type Form = Record<string, string | boolean>;

const rel = "relative to the notes folder";
/** The built-in embedding model's id (ai::EMBED_MODELS). */
export const BUILTIN_EMBED = "multilingual-e5-small-q8";
/** Whether config C's semantic index uses the built-in embedder, as lib.rs embed_backend: always
 *  with the built-in drafts backend, else when the embedding model is its id (#1148). */
export const builtinEmbedder = (c: Record<string, unknown>) => c.ai_backend === "embedded" || String(c.ai_embed_model ?? "").trim() === BUILTIN_EMBED;
export const GROUPS: { name: string; fields: Field[] }[] = [
  { name: "Folders", fields: [
    { key: "notes_dir", label: "Notes folder" },
    { key: "data_dir", label: "Time-tracking folder" },
    { key: "export_dir", label: "Export folder" },
    { key: "publish_dir", label: "Publish folder", hint: "Space n E writes the notes tagged below here as a static site; empty = asked the first time; must be outside the notes folder" },
    { key: "publish_tag", label: "Publish tag", hint: "notes with this file tag (#+filetags) are published" },
    { key: "daily_dir", label: "Journal folder", hint: rel },
    { key: "journal_template", label: "Journal template", kind: "multiline", hint: "org text added to each new journal entry, e.g. * Plan; %t and %u expand to that day's date, prompts and %? don't; empty = nothing; a non-empty <templates_dir>/journal/mon.org … sun.org overrides it for that weekday" },
    { key: "journal_word_goal", label: "Journal word goal", kind: "number", step: 50, hint: "words per journal day shown in the status bar as 812 / 1500; a #+WORDGOAL: N line in any org note sets its own; 0 = none" },
    { key: "metrics", label: "Daily metrics", kind: "list", hint: "one per line; offered by Space n j, which logs mood, energy, sleep… into the journal day's property drawer" },
    { key: "inbox", label: "Inbox file", hint: `new tasks go here, ${rel}` },
    { key: "attachments_dir", label: "Attachments folder", hint: rel },
    { key: "images_dir", label: "Images folder", hint: "pasted and dropped images go here, in the note's own folder and shared by its notes; empty = the attachments folder" },
    { key: "templates_dir", label: "Templates folder", hint: `one capture template per .org file, ${rel}; empty = off` },
  ] },
  { name: "Time", fields: [
    { key: "expected_daily_hours", label: "Expected hours per day", kind: "number", step: "any" },
    { key: "weekday_hours", label: "Expected hours per weekday", kind: "numbers", hint: "7 numbers, Monday to Sunday, e.g. 8 8 8 8 6 0 0 for a short Friday; empty = the hours per day Monday to Friday" },
    { key: "public_holidays", label: "Public holidays", hint: "se = Swedish red days count as 0 expected hours; none = no holidays" },
    { key: "week_start", label: "First day of the week", kind: "choice", choices: ["monday", "sunday", "saturday"], hint: "where the week report, the dashboard week and clocktable :block thisweek start; expected hours per weekday stay Monday to Sunday" },
    { key: "extra_days_off", label: "Extra days off", kind: "list", hint: "one date per line, e.g. 2026-12-24; 0 expected hours like a holiday" },
    { key: "day_plan_start", label: "Day plan: working day starts", hint: "HH:MM, e.g. 07:00; the day plan (w in Today) offers free time from here; a day with 0 expected hours offers none" },
    { key: "day_plan_end", label: "Day plan: working day ends", hint: "HH:MM, after the start, e.g. 15:30" },
    { key: "idle_threshold_minutes", label: "Ask about idle time after (minutes)", kind: "number", step: 1, hint: "0 = never" },
    { key: "focus_minutes", label: "Nudge a break after (minutes)", kind: "number", step: 1, hint: "of one running session, since clocking in or resuming; the top-bar clock counts down; 0 = off" },
    { key: "focus_break_minutes", label: "Suggested break (minutes)", kind: "number", step: 1 },
    { key: "max_session_hours", label: "Ask if still working after (hours)", kind: "number", step: "any", hint: "of one running session, since clocking in or resuming; notifies once and tints the top-bar clock; 0 = off" },
    { key: "effort_nudge", label: "Notify when a task passes its estimate", kind: "bool", hint: "once, when the time clocked on the running clock's task (all sessions) reaches its :EFFORT:; again if the estimate changes" },
    { key: "profiles", label: "Profiles", kind: "list", hint: "one per line; each has its own time log" },
  ] },
  { name: "Reminders & desktop", fields: [
    { key: "reminders", label: "Desktop reminders", kind: "bool" },
    { key: "remind_before_minutes", label: "Remind before timed entries (minutes)", kind: "number", step: 1 },
    { key: "deadline_warning_days", label: "Warn about deadlines (days ahead)", kind: "number", step: 1, hint: "0 = on the day" },
    { key: "birthday_lead_days", label: "Show birthdays (days ahead)", kind: "number", step: 1, hint: "a :BIRTHDAY: (or :ANNIVERSARY:) on a person's @name heading shows in Today and reminds this many days early; 0 = on the day" },
    { key: "capture_shortcut", label: "Quick-capture shortcut", hint: "system-wide, e.g. Super+Shift+N; empty = off; if it doesn't fire (common on Wayland), bind `margin --capture` to a desktop shortcut" },
    { key: "close_to_tray", label: "Closing the window while tracking hides it to the tray", kind: "bool" },
    { key: "restore_tabs", label: "Reopen the last session's tabs on startup", kind: "bool" },
    { key: "zen_fullscreen", label: "Zen mode goes fullscreen", kind: "bool", hint: "Space v z also makes the window fullscreen; leaving zen (Space v z or Esc) leaves it" },
    { key: "nightly_updates", label: "Nightly updates", kind: "bool", hint: "update to daily, untested builds of the latest code; switching back waits for the next stable release" },
  ] },
  { name: "Editor", fields: [
    { key: "theme", label: "Theme", kind: "choice", choices: ["", "light", "dark"], hint: "system follows the OS light/dark setting; the window frame follows it too" },
    { key: "look", label: "Look", kind: "choice", choices: ["", "retro", "emacs"], hint: "visual style layered on the theme; classic is the default; emacs also sets the emacs layout; drop a <name>.css in the looks folder beside config.toml to add your own (built-in names win)" },
    { key: "layout", label: "Layout", kind: "choice", choices: ["", "compact", "rail", "emacs"], hint: "compact tightens the spacing, rail moves the top bar to a column on the left, emacs turns the top bar into a plain menu line, the tabs into a buffer line and the status bar into a mode-line; a look can set it too (/* layout: rail */ on its first line, applied when the look is picked here or with View: pick a theme)" },
    { key: "spellcheck", label: "Spell check org notes", kind: "bool", hint: "underlines misspelled words with the system spell checker; on Linux the webview needs a system checker (hunspell/enchant) installed" },
    { key: "spellcheck_languages", label: "Spell check languages", kind: "list", hint: "Linux only; one per line, e.g. sv_SE or en_US; needs that hunspell dictionary installed; empty = system locale" },
    { key: "vim_init", label: "Vim init commands", kind: "multiline", hint: "ex commands run like a vimrc when the first editor opens and when this changes, one per line, e.g. inoremap jk <Esc> or set relativenumber; lines starting with \" are comments; a <Space> mapping in normal mode is skipped (it is the leader key)" },
    { key: "babel_languages", label: "Run code blocks", kind: "list", hint: "languages Ctrl+Enter / Space i r may run from a #+begin_src block, one per line: sh or shell (run sh), bash, zsh, python (python3), node (js, javascript), ruby, perl (each needs that interpreter on PATH; :var values are injected as string variables; run in the notes folder, 10 s limit); it asks first whenever the code is new or changed; empty = nothing runs (Windows: not available)" },
  ] },
  { name: "Tasks", fields: [
    { key: "todo_keywords", label: "Open keywords", kind: "list", hint: "one per line" },
    { key: "done_keywords", label: "Done keywords", kind: "list", hint: "one per line" },
    { key: "stuck_next_keywords", label: "Next-action keywords", kind: "list", hint: "one per line; a project (open task with open subtasks) with none of these below it, nothing scheduled and no deadline is stuck (Space x S)" },
    { key: "log_done", label: "Record when tasks are done", kind: "bool", hint: "adds CLOSED: [date time] below the heading, as org-log-done does; the board's Done column shows this week's" },
    { key: "log_reschedule", label: "Record reschedules", kind: "bool", hint: "adds - Rescheduled from \"[old date]\" on [now] to the task's LOGBOOK when you move its scheduled day, as org-log-reschedule does" },
    { key: "calendar_file", label: "Calendar feed (.ics)", hint: "kept up to date with scheduled tasks and deadlines; empty = off" },
    { key: "bibliography_file", label: "Bibliography (.bib, .json)", hint: "a BibTeX file or CSL-JSON export (.json, e.g. from Zotero) whose entries citation pickers read; empty = off" },
  ] },
  { name: "Ledger", fields: [
    { key: "ledger_file", label: "Ledger file", hint: `Space f l adds entries here, ${rel}` },
    { key: "ledger_currency", label: "Default currency", hint: "3-letter code for entries that don't name one, e.g. EUR or SEK" },
    { key: "ledger_budgets", label: "Monthly budgets", kind: "list", hint: "one per line, category=amount in the default currency, e.g. food=400; the Ledger view shows used / budget per category" },
    { key: "ledger_recurring", label: "Recurring entries", kind: "list", hint: "one per line: start date, how often (+1m, +2w, +1y, +7d), then the entry as you'd quick-add it, e.g. 2026-11-01 +1m 1200 rent @landlord #housing; due ones are added on start and each day; a new or edited rule fills in this month only, and an added entry you delete isn't added again" },
    { key: "ledger_review_recurring", label: "Review recurring entries first", kind: "bool", hint: "due recurring entries go to the inbox as Review ledger import entries you accept, like a bank import; off = straight into the ledger" },
  ] },
  { name: "Flashcards", fields: [
    { key: "drill_new_per_day", label: "New cards per day", kind: "number", step: 1, hint: "how many never-reviewed :drill: cards Space n d brings in per day, the rest wait for the next day; counted on this machine only, not synced; 0 = no limit" },
  ] },
  { name: "Areas", fields: [
    { key: "hidden_areas", label: "Show these areas", kind: "list", options: Object.keys(AREAS), hint: "an unticked area's commands leave the command palette and the Space menu; its files and data stay as they are" },
    { key: "disabled_packages", label: "Bundled packages", kind: "list", options: PACKAGES.map((p) => p.id), hint: "built-in features loaded like an init script (insert-timestamp: Space i D); an unticked one isn't loaded, so an init script can replace it; applied on restart or Reload init scripts" },
  ] },
  { name: "Integrations", fields: [
    { key: "activity_watcher", label: "Built-in activity watcher", kind: "bool", hint: "records the active app and window title every 5 s into the time-tracking folder's activity/ for suggestions in the Time view; stays on this computer, never uploaded. Used when ActivityWatch is off or not running. Wayland: KDE, Hyprland, Sway and other wlroots compositors, and GNOME with a small Shell extension (installed from here)" },
    { key: "activity_media_signal", label: "Mark calls from mic and camera use", kind: "bool", hint: "notes only whether a microphone or camera is in use (never audio, video or which app) in activity/media/, so a block spent mostly on a call becomes a meeting suggestion; works with ActivityWatch or the built-in watcher. macOS (the mic needs macOS 14+), Linux and Windows" },
    { key: "activity_retention_days", label: "Keep the activity log (days)", kind: "number", step: 1, hint: "older days are deleted; 0 = keep all" },
    { key: "activitywatch_url", label: "ActivityWatch server", hint: "e.g. http://localhost:5600; empty = off" },
    { key: "activity_exclude", label: "Activity to ignore", kind: "list", hint: "regexes over app names and window titles, one per line" },
    { key: "activity_meetings", label: "Meetings", kind: "list", hint: "regexes over app names, window titles and URLs, one per line" },
    { key: "activity_calendar", label: "Meeting calendars (.ics)", kind: "multiline", hint: "one file or https:// URL per line (work, personal, …), merged; lines starting with # are skipped; feeds the day plan, meeting notes and meeting suggestions; URLs are fetched at once (an unreachable one takes up to 10 s);empty = off" },
    { key: "feeds_auto_hours", label: "Fetch feeds every (hours)", kind: "number", step: "any", hint: "RSS/Atom feeds are fetched in the background while Margin runs, and only new items are filed; 0 = off (only Ctrl+K → Fetch feeds)" },
    { key: "ai_url", label: "Ollama server", hint: "local addresses only; pick the model with Space f a" },
  ] },
  { name: "AI chat", fields: [
    { key: "ai_source_notes", label: "Send matching notes", kind: "bool", hint: "these switches apply while “Use my notes” is ticked in the chat; excerpts of the notes that match the question and of the notes linked to them" },
    { key: "ai_source_tasks", label: "Send open tasks and the agenda", kind: "bool", hint: "when the question asks about tasks, today, the week, deadlines or meetings" },
    { key: "ai_source_time", label: "Send the time log", kind: "bool", hint: "the last 7 days, when the question asks about hours, time or projects" },
    { key: "ai_tools", label: "Let the model look things up itself", kind: "bool", when: (c) => c.ai_backend === "ollama", hint: "Ollama only, while “Use my notes” is on: the model may search notes, open one by title and look up its links (with Send matching notes), list tasks and read the agenda (with Send open tasks) and read the time log (with Send the time log), all read-only, before it answers; needs a model that can use tools, e.g. llama3.2 or qwen3, and the chat says when it can't" },
    { key: "ai_semantic", label: "Semantic index of my notes", kind: "bool", hint: "keeps vectors of every note section up to date in the background, stored in Margin's local data folder, not in the notes, so the chat and search can find notes by meaning; from the embedding model below, or with a built-in drafts model always from the small multilingual one Margin downloads (below); keyword matching is used while the index is missing or the model is unavailable" },
    { key: "ai_embed_model", label: "Embedding model", when: (c) => !!c.ai_semantic && c.ai_backend !== "embedded", suggest: [[BUILTIN_EMBED, "Built-in: Multilingual E5 Small"], ["nomic-embed-text", "Ollama: nomic-embed-text"]], hint: "the built-in one (no Ollama model to pull; Margin downloads it, below) or an Ollama embedding model, e.g. nomic-embed-text (ollama pull nomic-embed-text); changing it rebuilds the index" },
    { key: "ai_exclude", label: "Notes the AI never sees", kind: "list", hint: "one per line; a note whose path in the notes folder contains one (any case, e.g. private/ or diary) is never sent: not as a match, a linked note, the open note or for tasks" },
    { key: "mcp_write", label: "Let Claude (MCP) edit notes", kind: "bool", hint: "margin --mcp may then create notes, append to them, add to-dos and change their state, through the same checks as the editor; excluded notes stay untouched. Off: read-only" },
    { key: "cli_write", label: "Let the command line write", kind: "bool", hint: "margin --add, --journal, --clock and --clock-out may add to the inbox and journal and clock in and out. Off: only margin --status works" },
    { key: "deep_link_silent", label: "File margin://capture links without asking", kind: "bool", hint: "a link that names a template and fills all its prompts (url + title, only text prompts) is filed straight away instead of showing the prompts; any web page can then add to your notes. Off: you confirm each capture" },
  ] },
];

/** The settings page's category chips: all, each field group, then the list cards. */
export const CATEGORIES = ["All", ...GROUPS.map((g) => g.name), "Saved views", "Capture templates", "Snippets", "Feeds"];
/** Whether a card or field of group NAME shows under category CAT and filter Q: Q (any case) is
 *  in the group name or one of TEXT (a field's label, hint and key). */
export function shows(cat: string, q: string, name: string, ...text: (string | undefined)[]) {
  const s = q.trim().toLowerCase();
  return (cat === "All" || cat === name) && (!s || [name, ...text].some((t) => t?.toLowerCase().includes(s)));
}

/** Whether ticking the activity watcher (BEFORE saved, AFTER ticked) first needs the macOS dialog:
 *  GRANTED is the Screen Recording permission (null off macOS), OK an earlier confirmation. */
export const needsMacPrompt = (granted: boolean | null, before: boolean, after: boolean, ok: boolean) =>
  granted === false && !before && after && !ok;

/** A list field's form value V (one item per line) with item O hidden (listed) or shown (left out). */
export const hide = (v: string, o: string, hidden: boolean) =>
  [...v.split("\n").filter((x) => x && x !== o), ...(hidden ? [o] : [])].join("\n");

/** VALUE (from the config) as the form edits it. */
export const toForm = (f: Field, v: unknown): string | boolean =>
  f.kind === "bool" ? !!v : f.kind === "list" ? ((v ?? []) as string[]).join("\n") : f.kind === "numbers" ? ((v ?? []) as number[]).join(" ") : String(v ?? "");

/** The form's value V as config.toml stores it; throws on a bad number. */
export function fromForm(f: Field, v: string | boolean): unknown {
  if (f.kind === "bool") return v;
  const s = String(v);
  if (f.kind === "list") return s.split("\n").map((l) => l.trim()).filter(Boolean);
  if (f.kind === "numbers") return s.split(/[\s,;]+/).filter(Boolean).map((x) => {
    const n = Number(x);
    if (!Number.isFinite(n)) throw new Error(`${f.label}: ${x} is not a number`);
    return n;
  });
  if (f.kind !== "number") return s.trim();
  const n = s.trim() === "" ? NaN : Number(s);
  if (!Number.isFinite(n)) throw new Error(`${f.label}: not a number`);
  return n;
}

/** FIELDS whose FORM value differs from CONFIG, ready for save_config. */
export function changes(fields: Field[], form: Form, config: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const f of fields) if (form[f.key] !== toForm(f, config[f.key])) out[f.key] = fromForm(f, form[f.key]);
  return out;
}

/** FORM refreshed from CONFIG, keeping fields edited since BASE (what the form last loaded);
 *  returns [form, base, keys of kept edits whose saved value changed meanwhile]. */
export function refresh(form: Form, base: Form, config: Record<string, unknown>): [Form, Form, string[]] {
  const next: Form = {}, kept: Form = {}, clash: string[] = [];
  for (const f of GROUPS.flatMap((g) => g.fields)) {
    next[f.key] = toForm(f, config[f.key]);
    const edited = f.key in form && form[f.key] !== base[f.key];
    kept[f.key] = edited ? form[f.key] : next[f.key];
    if (edited && next[f.key] !== base[f.key]) clash.push(f.key);
  }
  return [kept, next, clash];
}

/** A `[[views]]`/`[[templates]]`/`[[snippets]]`/`[[feeds]]` entry on the settings page. */
export type Row = Record<string, string>;
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** ROWS (edited since BASE) refreshed from the config's LIST (nulls as ""); returns [rows, base, whether a kept edit clashes]. */
export function refreshRows(rows: Row[], base: Row[], list: unknown): [Row[], Row[], boolean] {
  const next = ((list ?? []) as Record<string, string | null>[]).map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, v ?? ""])));
  const edited = !same(rows, base);
  return [edited ? rows : next.map((r) => ({ ...r })), next, edited && !same(next, base)];
}

/** VIEWS trimmed for save_config; throws when one lacks a name or query. */
export function checkViews(views: Row[]): Row[] {
  const out = views.map((v) => ({ name: (v.name ?? "").trim(), query: (v.query ?? "").trim() }));
  const bad = out.findIndex((v) => !v.name || !v.query);
  if (bad >= 0) throw new Error(`View ${bad + 1} needs a name and a query`);
  return out;
}

/** TEMPLATES trimmed for save_config (empty file and heading left out, `datetree = true` only when set:
 *  the row holds it as any truthy value); throws unless each has a one-character key of its own and a name. */
export function checkTemplates(tpls: Row[]): Record<string, string | boolean>[] {
  return tpls.map((t, i) => {
    const r: Row = { key: (t.key ?? "").trim(), name: (t.name ?? "").trim(), body: t.body ?? "" };
    for (const k of ["file", "heading"]) if ((t[k] ?? "").trim()) r[k] = t[k].trim();
    const other = tpls.findIndex((u) => (u.key ?? "").trim() === r.key);
    if ([...r.key].length !== 1) throw new Error(`Template ${i + 1} needs a one-character key`);
    if (other < i) throw new Error(`Templates ${other + 1} and ${i + 1} have the same key`);
    if (!r.name) throw new Error(`Template ${i + 1} needs a name`);
    return t.datetree ? { ...r, datetree: true } : r;
  });
}

/** SNIPPETS trimmed for save_config (a leading `<` dropped, text kept as typed); throws unless each
 *  has a key of its own that `<key` can type (letters, digits, `_`, `-`). */
export function checkSnippets(snips: Row[]): Row[] {
  const key = (s: Row) => (s.key ?? "").trim().replace(/^</, "");
  return snips.map((s, i) => {
    const r: Row = { key: key(s), text: s.text ?? "" };
    if (!/^[\w-]+$/.test(r.key)) throw new Error(`Snippet ${i + 1} needs a key of letters, digits, _ or -`);
    const other = snips.findIndex((u) => key(u) === r.key);
    if (other < i) throw new Error(`Snippets ${other + 1} and ${i + 1} have the same key`);
    return r;
  });
}

/** FEEDS trimmed for save_config (empty file and heading left out: the inbox, under Reading); throws unless
 *  each has an http(s) URL of its own. */
export function checkFeeds(feeds: Row[]): Row[] {
  const url = (f: Row) => (f.url ?? "").trim();
  return feeds.map((f, i) => {
    const r: Row = { name: (f.name ?? "").trim(), url: url(f) };
    for (const k of ["file", "heading"]) if ((f[k] ?? "").trim()) r[k] = f[k].trim();
    if (!/^https?:\/\/\S+$/i.test(r.url)) throw new Error(`Feed ${i + 1} needs an http(s) URL`);
    const other = feeds.findIndex((g) => url(g) === r.url);
    if (other < i) throw new Error(`Feeds ${other + 1} and ${i + 1} have the same URL`);
    return r;
  });
}
