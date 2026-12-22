// MCP server over stdio (`margin --mcp`, #929): Claude Desktop / Claude Code start it and ask it to
// search and read notes, tasks and time, and with `mcp_write` on to create and edit notes and tasks
// (#930). JSON-RPC 2.0, one message per line; stdout carries only responses, anything else goes to stderr.

use crate::config::Config;
use crate::{ai, capture_file, check_in, embed, embed_backend, files_of, journal_file, journal_template_for, kw_of, ledger, ledger_path, new_day_file, notes, org, org_edit_op, range_report, read_or_empty, retrieve, saved_profile, semantic_model, tc_of, timeclock, week_range, write_checked};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Longest note text read_note returns, in bytes.
const MAX_NOTE: usize = 100_000;

pub struct Ctx {
    pub cfg_path: PathBuf,
    /// The app's local data dir (Tauri's `app_local_data_dir`), where the semantic index lives.
    pub local_dir: PathBuf,
    cache: org::Cache,
}

impl Ctx {
    pub fn new(cfg_path: PathBuf, local_dir: PathBuf) -> Self {
        Ctx { cfg_path, local_dir, cache: Default::default() }
    }
}

/// The tools that change notes or the time log; only listed and run with `mcp_write` on.
const WRITE_TOOLS: [&str; 11] = ["create_note", "append_to_note", "add_task", "set_task_state", "set_task_properties", "append_to_journal", "clock_in", "clock_out", "take_break", "resume", "add_ledger_entry"];

/// Ready-made prompts (name, description, text) that clients offer as slash commands. The texts
/// name tools that may be missing (older server, editing off), so each says what to do then.
const PROMPTS: [(&str, &str, &str); 3] = [
    ("daily_plan", "Plan today from the Margin agenda, the running clock and yesterday's journal",
     "Help me plan my day in Margin.\n\n1. Call `agenda` for today (fall back to `list_tasks` if there is no agenda tool) to see overdue tasks, today's scheduled and deadline tasks and events.\n2. Call `clock_status` to see whether I'm clocked in and how many hours I've logged today.\n3. Call `read_journal` with date -1 for yesterday's entry: what I did and anything I left open.\n\nThen propose a realistic plan for today: the few tasks that matter most first, with times where the agenda has them, what to reschedule, and anything blocked. Keep it short. Don't change anything unless I ask; if I do and the write tools (`set_task_properties`, `set_task_state`, `append_to_journal`) aren't available, tell me editing is off in Margin's settings."),
    ("weekly_review", "Review the week: time spent, tasks done, tasks stuck, and a journal summary",
     "Run a weekly review of my Margin notes.\n\n1. Call `time_report` (default: this week) for the hours per day and project.\n2. Call `list_tasks` with state DONE for what got done, and `list_tasks` without a state for what is still open.\n3. From the open tasks, point out the ones that look stuck: old, with no date, or parents whose subtasks have no next step.\n4. Call `agenda` for the next 7 days (if the tool exists) to see what's coming.\n\nSummarise the week in a few bullets (time, done, stuck, next week). Then offer to append the summary to today's journal with `append_to_journal` under a heading \"Weekly review\"; if that tool isn't available, editing is off in Margin's settings, so give me the text to paste instead."),
    ("inbox_triage", "Triage open tasks: suggest states, dates, priorities and tags",
     "Help me triage my Margin tasks.\n\n1. Call `list_tasks` for the open tasks (its `project` argument narrows to a category or tag, e.g. inbox, if I named one).\n2. For each task without a date, priority or tags, suggest what to do with it: a state (e.g. NEXT, WAITING, or DONE/CANCELLED if it's obsolete), a scheduled date or deadline, a priority, tags and an effort.\n\nShow the suggestions as a short list and ask before changing anything. When I agree, apply them with `set_task_state` and `set_task_properties` (by path and line, as `list_tasks` gives them); if those tools aren't available, editing is off in Margin's settings, so list the changes for me to make by hand."),
];

/// config.toml, or the defaults when it doesn't load.
fn load(ctx: &Ctx) -> Config {
    Config::load(&ctx.cfg_path).unwrap_or_else(|e| {
        eprintln!("margin --mcp: {e}; using defaults");
        Config::default()
    })
}

/// The OS config dir Tauri's `app_config_dir` uses, plus the app identifier (no Tauri app here).
pub fn config_path() -> Option<PathBuf> {
    let env = |k| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(target_os = "macos") {
        std::env::home_dir()?.join("Library/Application Support")
    } else if cfg!(windows) {
        env("APPDATA")?
    } else {
        env("XDG_CONFIG_HOME").or_else(|| std::env::home_dir().map(|h| h.join(".config")))?
    };
    Some(base.join("dev.albin.margin").join("config.toml"))
}

/// The OS local data dir Tauri's `app_local_data_dir` uses, plus the app identifier.
pub fn local_data_dir() -> Option<PathBuf> {
    let env = |k| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(target_os = "macos") {
        std::env::home_dir()?.join("Library/Application Support")
    } else if cfg!(windows) {
        env("LOCALAPPDATA")?
    } else {
        env("XDG_DATA_HOME").or_else(|| std::env::home_dir().map(|h| h.join(".local/share")))?
    };
    Some(base.join("dev.albin.margin"))
}

/// Serve CTX on stdin/stdout until stdin closes.
pub fn serve(ctx: &Ctx) {
    let (stdin, mut out) = (std::io::stdin(), std::io::stdout());
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if let Some(resp) = handle(ctx, &line) {
            if writeln!(out, "{resp}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

/// The response to one JSON-RPC LINE; None for notifications and blank lines.
pub fn handle(ctx: &Ctx, line: &str) -> Option<String> {
    if line.trim().is_empty() {
        return None;
    }
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    let id = msg.get("id").cloned()?; // notifications (no id) get no answer
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let result = match msg["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {}, "prompts": {} },
            "serverInfo": { "name": "margin", "version": env!("CARGO_PKG_VERSION") },
            "instructions": if load(ctx).mcp_write {
                "Access to the user's Margin notes (org files), tasks and time log: read them, create notes, append to notes, add tasks, change task states, schedule tasks and set their deadline, priority, tags and effort, add to the journal, add ledger entries, clock in and out and take or end a break."
            } else {
                "Read-only access to the user's Margin notes (org files), tasks and time log."
            },
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools(&load(ctx)) }),
        "prompts/list" => json!({ "prompts": PROMPTS.iter().map(|(name, desc, _)| json!({ "name": name, "description": desc })).collect::<Vec<_>>() }),
        "prompts/get" => {
            let name = params["name"].as_str().unwrap_or("");
            let Some((_, desc, text)) = PROMPTS.iter().find(|p| p.0 == name) else { return Some(error(id, -32602, &format!("unknown prompt: {name}"))) };
            json!({ "description": desc, "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] })
        }
        "tools/call" => {
            let (text, err) = match call(ctx, params["name"].as_str().unwrap_or(""), &params["arguments"]) {
                Ok(t) => (t, false),
                Err(e) => (e, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": err })
        }
        m => return Some(error(id, -32601, &format!("method not found: {m}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}

fn error(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// The tool list for C: `ai_semantic` adds related_notes (and search_by_meaning when Ollama embeds
/// the index, as it embeds the query; the built-in embedder isn't loaded here), `mcp_write` WRITE_TOOLS.
fn tools(c: &Config) -> Value {
    let obj = |props: Value, req: &[&str]| json!({ "type": "object", "properties": props, "required": req });
    let s = |d: &str| json!({ "type": "string", "description": d });
    let note = obj(json!({ "path": s("Path relative to the notes folder, as listed by the other tools"), "title": s("Note title (when no path is given)") }), &[]);
    let day = s("The day: YYYY-MM-DD, or relative like -1 for yesterday (default today)");
    // A write tool's arguments: the target note, EXPECT, and PROPS.
    let target = |props: Value, req: &[&str]| {
        let mut p = json!({ "path": s("Path relative to the notes folder"), "title": s("Note title (when no path is given)"),
            "expect": s("The note's text as you last read it (without read_note's title line): the edit is refused if the file changed since. Default: the text read just before the edit") });
        p.as_object_mut().unwrap().extend(props.as_object().unwrap().clone());
        obj(p, req)
    };
    let mut v = json!([
        { "name": "search_notes", "description": "Lines of the notes containing every word of QUERY (any case; \"a phrase\", -word excludes, in:folder narrows, re:regex or re:\"regex with spaces\" must match, case:match makes it case-sensitive; a bad regex is an error).",
          "inputSchema": obj(json!({ "query": s("Search words"), "limit": { "type": "integer", "description": "Max hits (default 20, max 200)" } }), &["query"]) },
        { "name": "read_note", "description": "Full text of one note (org format), by path or title. Long notes are cut at 100 KB.", "inputSchema": note },
        { "name": "list_notes", "description": "Every note: path, title and tags.", "inputSchema": obj(json!({}), &[]) },
        { "name": "list_tasks", "description": "Open tasks (with STATE: tasks in that state, done ones too), most urgent first.",
          "inputSchema": obj(json!({ "state": s("Task keyword, e.g. TODO, NEXT, DONE"), "project": s("Category, file tag or tag the task must have") }), &[]) },
        { "name": "time_report", "description": "Clocked time per day and project over FROM..TO (default this week), as an org report.",
          "inputSchema": obj(json!({ "from": s("Start date, YYYY-MM-DD"), "to": s("End date, YYYY-MM-DD (default FROM's week end)") }), &[]) },
        { "name": "list_projects", "description": "Time-tracking projects and their settings (active, budget).", "inputSchema": obj(json!({}), &[]) },
        { "name": "clock_status", "description": "The running clock: whether you're clocked in, since when, on which project and task, any break, and today's hours.", "inputSchema": obj(json!({}), &[]) },
        { "name": "neighbors", "description": "Notes linked to or from one note, and the lines that link to it.", "inputSchema": note },
        { "name": "read_journal", "description": "One day's journal entry (the daily folder's day file), by default today's.", "inputSchema": obj(json!({ "date": day.clone() }), &[]) },
        { "name": "agenda", "description": "What's on the agenda over FROM..TO (default today and the next 7 days, at most 62): overdue tasks first (when today is in the window), then per day the SCHEDULED and DEADLINE tasks, timestamped events and habits, with time, state, priority, effort, project, a blocked flag and path:line. Done tasks are left out.",
          "inputSchema": obj(json!({ "from": s("Start day: YYYY-MM-DD, or relative like -1 or +3 (default today)"), "to": s("End day, same forms (default FROM + 7 days)") }), &[]) },
    ]);
    if ledger_file(c).is_ok_and(|p| p.is_file()) {
        v.as_array_mut().unwrap().push(json!({ "name": "ledger_summary", "description": "A month of the Ledger: income, expenses and net per currency, totals per #category and @payee, the category budgets and what was used of them, and the entries (amounts negative for expenses). Entries count in the month of their own date.",
            "inputSchema": obj(json!({ "month": s("YYYY-MM (default this month)"), "filter": s("Only entries with this #category or @payee (their first one, any case)") }), &[]) }));
    }
    if c.ai_semantic {
        let k = json!({ "type": "integer", "description": "Max hits (default 10, max 50)" });
        let mut p = note["properties"].clone();
        p["k"] = k.clone();
        v.as_array_mut().unwrap().push(json!({ "name": "related_notes", "description": "The notes closest in meaning to one note, from Margin's semantic index: path, title, heading, line and first text of each one's best section, and its similarity (0..1), best first.",
            "inputSchema": obj(p, &[]) }));
        if embed_backend(c) == ai::Backend::Ollama {
            v.as_array_mut().unwrap().push(json!({ "name": "search_by_meaning", "description": "The note sections closest in meaning to QUERY (not just its words), from Margin's semantic index: path, title, heading, line, first text and similarity (0..1), best first.",
                "inputSchema": obj(json!({ "query": s("What to look for, in any words"), "k": k }), &["query"]) }));
        }
    }
    if c.mcp_write {
        let w = v.as_array_mut().unwrap();
        w.push(json!({ "name": "create_note", "description": "Create a new note (an org-roam file with an ID) titled TITLE holding BODY (org text).",
            "inputSchema": obj(json!({ "title": s("Note title"), "body": s("Org text below the title"), "folder": s("Subfolder of the notes folder (default: the notes folder)") }), &["title"]) }));
        w.push(json!({ "name": "append_to_note", "description": "Append TEXT (org) to a note: at its end, or as the last child of the first heading titled HEADING (created if missing).",
            "inputSchema": target(json!({ "text": s("Org text to append"), "heading": s("Heading title to append under") }), &["text"]) }));
        w.push(json!({ "name": "add_task", "description": "Add a task heading to a note: at its end, or under the first heading titled HEADING (created if missing).",
            "inputSchema": target(json!({ "task": s("The task's title"), "state": s("Task keyword (default the first, e.g. TODO)"), "heading": s("Heading title to add it under") }), &["task"]) }));
        w.push(json!({ "name": "set_task_state", "description": "Change one heading's task keyword, e.g. to DONE, by its title or its line (as list_tasks gives it); stamps CLOSED like the app.",
            "inputSchema": target(json!({ "state": s("New task keyword, e.g. DONE"), "heading": s("The heading's title (must match exactly one, any case)"), "line": { "type": "integer", "description": "1-based line of the heading (instead of heading)" } }), &["state"]) }));
        let date = |kind: &str| s(&format!("{kind} date as the app's date prompt reads it: YYYY-MM-DD, today, tomorrow, +3d, fri, optionally with HH:MM, a repeater (+1w) or warning (-3d); \"\" removes it"));
        w.push(json!({ "name": "set_task_properties", "description": "Schedule a heading or set its deadline, priority, tags or effort, by its title or its line (as list_tasks gives it). Only the fields given change; \"\" clears one. An existing repeater and warning cookie are kept.",
            "inputSchema": target(json!({ "heading": s("The heading's title (must match exactly one, any case)"), "line": { "type": "integer", "description": "1-based line of the heading (instead of heading)" },
                "scheduled": date("SCHEDULED"), "deadline": date("DEADLINE"), "priority": s("A, B or C (\"\" removes it)"),
                "tags": s("Tags replacing the current ones, separated by spaces or colons (\"\" removes all)"), "add_tags": s("Tags to add to the current ones"),
                "effort": s("Estimated effort: 0:30, 2h, 45min (\"\" removes it)") }), &[]) }));
        w.push(json!({ "name": "append_to_journal", "description": "Append TEXT (org) to a day's journal entry (created with the journal template if missing): at its end, or under the first heading titled HEADING (created if missing).",
            "inputSchema": obj(json!({ "text": s("Org text to append"), "date": day, "heading": s("Heading title to append under") }), &["text"]) }));
        w.push(json!({ "name": "clock_in", "description": "Clock in on PROJECT (clocking out of a running clock first), in the active profile's time log.",
            "inputSchema": obj(json!({ "project": s("Project name (new ones are added)"), "task": s("What you're working on") }), &["project"]) }));
        w.push(json!({ "name": "clock_out", "description": "Clock out of the running clock, with an optional NOTE on what was done.",
            "inputSchema": obj(json!({ "note": s("What was done") }), &[]) }));
        w.push(json!({ "name": "take_break", "description": "Pause the running clock (a break); resume picks the same project and task up again.", "inputSchema": obj(json!({}), &[]) }));
        w.push(json!({ "name": "resume", "description": "End the break: clock in again on the project and task the break paused.", "inputSchema": obj(json!({}), &[]) }));
        w.push(json!({ "name": "add_ledger_entry", "description": "Add an entry to the Ledger from a quick-add LINE, filed under its month (the ledger file is created if missing). Unsigned amounts are expenses, +amounts income; an entry without a #category gets the one of the last entry with the same @payee or text.",
            "inputSchema": obj(json!({ "line": s("[YYYY-MM-DD] [+]AMOUNT [CUR] text, e.g. 12.50 lunch @anna #food or +1200 SEK salary") }), &["line"]) }));
    }
    v
}

/// Run tool NAME with ARGS; the text result or the error message.
fn call(ctx: &Ctx, name: &str, args: &Value) -> Result<String, String> {
    let c = load(ctx);
    let write = WRITE_TOOLS.contains(&name);
    if write && !c.mcp_write {
        return Err("editing is off: turn on “Let Claude (MCP) edit notes” in Margin's settings (mcp_write = true)".into());
    }
    let arg = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let tc = || tc_of(&c, &saved_profile(&c));
    match name {
        "clock_in" => return clock_in(&c, arg("project").ok_or("project is required")?, arg("task").unwrap_or("")),
        "clock_out" => return clock_out(&c, arg("note").unwrap_or("")),
        "take_break" => return take_break(&c),
        "resume" => return resume(&c),
        _ => {}
    }
    let root = c.notes();
    let rel = |p: &Path| p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let notes_tool = write || matches!(name, "search_notes" | "read_note" | "list_notes" | "list_tasks" | "neighbors" | "read_journal" | "agenda" | "related_notes" | "search_by_meaning" | "ledger_summary");
    if notes_tool && !root.is_dir() {
        return Err(format!("the notes folder {} doesn't exist", root.display()));
    }
    // The ledger tools read one file: no scan.
    match name {
        "ledger_summary" => return ledger_summary(&c, &root, arg("month"), arg("filter")),
        "add_ledger_entry" => return add_ledger_entry(&c, &root, arg("line").ok_or("line is required")?),
        _ => {}
    }
    // The journal tools and create_note work on a path, not the scan: skip parsing the tree for them.
    let scan = notes_tool && !matches!(name, "read_journal" | "append_to_journal" | "create_note");
    let all = if scan { files_of(&c, &ctx.cache) } else { vec![] };
    if write {
        return edit(&c, &root, &all, name, args).map_err(|e| if e == "changed-on-disk" { "the note changed since it was read: read it again and retry".into() } else { e });
    }
    let excluded = |p: &Path| retrieve::excluded(p, &root, &c.ai_exclude);
    let files: Vec<Arc<org::OrgFile>> = all.iter().filter(|f| !excluded(&f.path)).cloned().collect();
    let out = match name {
        "search_notes" => {
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 200) as usize;
            let hits = notes::search(&files, &root, arg("query").ok_or("query is required")?, limit)?;
            json!(hits.iter().map(|h| json!({ "path": rel(&h.path), "title": h.title, "line": h.line + 1, "text": h.text })).collect::<Vec<_>>())
        }
        "read_note" => {
            let f = find(&all, &root, arg("path"), arg("title"))?;
            if excluded(&f.path) {
                return Err(format!("{} is excluded from the AI (ai_exclude)", rel(&f.path)));
            }
            return Ok(format!("# {} ({})\n\n{}", f.title, rel(&f.path), cut(crate::crypt::strip(&f.text).into_owned())));
        }
        "read_journal" => {
            let (p, day) = journal_path(&c, &root, arg("date"))?;
            if excluded(&p) {
                return Err(format!("{} is excluded from the AI (ai_exclude)", rel(&p)));
            }
            return match std::fs::read_to_string(&p) {
                Ok(text) => Ok(format!("# Journal {day} ({})\n\n{}", rel(&p), cut(crate::crypt::strip(&text).into_owned()))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(format!("No journal entry for {day} ({} doesn't exist)", rel(&p))),
                Err(e) => Err(e.to_string()),
            };
        }
        "list_notes" => json!(files.iter().map(|f| json!({ "path": rel(&f.path), "title": f.title, "tags": f.tags })).collect::<Vec<_>>()),
        "list_tasks" => {
            let kw = kw_of(&c);
            let state = arg("state").map(str::to_uppercase);
            let project = arg("project").map(str::to_lowercase);
            let done = state.as_deref().is_some_and(|s| kw.is_done(s));
            let items = org::todos(&files, &kw, done, |_, h| state.as_ref().is_none_or(|s| h.keyword.as_deref().is_some_and(|k| k.eq_ignore_ascii_case(s))), crate::today());
            let has = |i: &org::Item| project.as_ref().is_none_or(|p| std::iter::once(&i.category).chain(&i.tags).chain(&i.inherited).any(|t| t.to_lowercase() == *p));
            json!(items
                .iter()
                .filter(|i| has(i))
                .map(|i| json!({ "state": i.keyword, "priority": i.priority, "title": i.title, "tags": i.tags, "category": i.category, "date": (i.date != chrono::NaiveDate::MAX).then_some(i.date), "path": rel(&i.path), "line": i.line + 1 }))
                .collect::<Vec<_>>())
        }
        "time_report" => {
            let from = arg("from").map(crate::date).transpose()?;
            let (from, to) = match (from, arg("to").map(crate::date).transpose()?) {
                (Some(f), Some(t)) => (f, t),
                (f, _) => week_range(f, crate::today(), c.week_start()),
            };
            if to < from {
                return Err(format!("to ({to}) is before from ({from})"));
            }
            return Ok(range_report(&tc(), &saved_profile(&c), from, to));
        }
        "agenda" => return agenda(&c, &files, &rel, arg("from"), arg("to")),
        "list_projects" => json!(tc().load_projects()?),
        "clock_status" => {
            let profile = saved_profile(&c);
            let (cur, on_break, today) = tc_of(&c, &profile).status();
            json!({ "profile": profile, "clocked_in": cur.is_some(), "since": cur.as_ref().map(|c| c.0), "project": cur.as_ref().map(|c| &c.1),
                "task": cur.as_ref().map(|c| &c.2).filter(|t| !t.is_empty()), "on_break": on_break, "today_hours": (today * 100.0).round() / 100.0 })
        }
        "neighbors" => {
            let f = find(&files, &root, arg("path"), arg("title"))?;
            let linked: Vec<_> = notes::graph(&files, &f.path, 1).nodes.into_iter().filter(|n| n.hops == 1).map(|n| json!({ "path": rel(&n.path), "title": n.title })).collect();
            let back: Vec<_> = notes::backlinks(&files, &f.path).into_iter().map(|h| json!({ "path": rel(&h.path), "title": h.title, "line": h.line + 1, "text": h.text })).collect();
            json!({ "linked": linked, "backlinks": back })
        }
        "related_notes" | "search_by_meaning" => {
            let model = semantic_model(&c)?;
            // The note related_notes starts from, or search_by_meaning's query.
            let from = match name {
                "related_notes" => Ok(find(&all, &root, arg("path"), arg("title"))?),
                _ if embed_backend(&c) != ai::Backend::Ollama => return Err("search_by_meaning needs an Ollama embedding model (ai_backend = \"ollama\" and an Ollama ai_embed_model); with the built-in one, search by meaning in Margin (~ in Search all notes).".into()),
                _ => Err(arg("query").ok_or("query is required")?),
            };
            if let Some(f) = from.as_ref().ok().filter(|f| excluded(&f.path)) {
                return Err(format!("{} is excluded from the AI (ai_exclude)", rel(&f.path)));
            }
            // Read-only: the app alone writes the index (atomically, so a load never sees half a file).
            let ix = embed::Index::load(&embed::index_path(&ctx.local_dir, &root), model);
            if ix.files.is_empty() {
                return Err("The semantic index is empty, still building or made by another model: open Margin with semantic search on and let it index.".into());
            }
            let k = args.get("k").and_then(Value::as_u64).unwrap_or(10).clamp(1, 50) as usize;
            let hits = match from {
                Ok(f) => ix.related(&f.path, usize::MAX),
                Err(query) => {
                    let q = ai::embed(&c.ai_url, model, &[embed::prefixed(model, true, query)])?.pop().ok_or("Got no embedding.")?;
                    ix.top_k(&q, usize::MAX)
                }
            };
            let hits: Vec<_> = hits.into_iter().map(|(p, l, s)| (p.to_path_buf(), l, s)).collect();
            // found drops notes not in FILES, so excluded ones too.
            json!(embed::found(&files, &hits).iter().take(k).map(|h| json!({ "path": rel(&h.path), "title": h.title, "heading": h.heading, "line": h.line + 1, "text": h.text, "score": (h.score as f64 * 1000.0).round() / 1000.0 })).collect::<Vec<_>>())
        }
        n => return Err(format!("unknown tool {n}")),
    };
    Ok(serde_json::to_string_pretty(&out).unwrap())
}

/// Run write tool NAME (one of WRITE_TOOLS) with ARGS on the notes ALL under ROOT; what changed.
fn edit(c: &Config, root: &Path, all: &[Arc<org::OrgFile>], name: &str, args: &Value) -> Result<String, String> {
    let arg = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let excluded = |p: &Path| retrieve::excluded(p, root, &c.ai_exclude);
    let kw = kw_of(c);
    if name == "create_note" {
        let title = arg("title").ok_or("title is required")?;
        let dir = root.join(arg("folder").unwrap_or(""));
        check_in(&[root.to_path_buf()], &dir).map_err(|_| format!("{} isn't in the notes folder", dir.display()))?;
        if excluded(&dir.join("_")) || c.templates_path().is_some_and(|t| dir.starts_with(t)) {
            return Err(format!("{} is excluded from the AI (ai_exclude) or the templates folder", rel(&dir)));
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let (p, id) = notes::new_note(&dir, title, args.get("body").and_then(Value::as_str).unwrap_or("")).map_err(|e| e.to_string())?;
        return Ok(format!("Created {} (:ID: {id})", rel(&p)));
    }
    if name == "append_to_journal" {
        let text = args.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).ok_or("text is required")?;
        let (p, day) = journal_path(c, root, arg("date"))?;
        if excluded(&p) {
            return Err(format!("{} is excluded from the AI (ai_exclude)", rel(&p)));
        }
        let created = append_day(c, &p, day, arg("heading"), text)?;
        return Ok(format!("{} {}", if created { "Created and appended to" } else { "Appended to" }, rel(&p)));
    }
    let f = find(all, root, arg("path"), arg("title"))?;
    if excluded(&f.path) {
        return Err(format!("{} is excluded from the AI (ai_exclude)", rel(&f.path)));
    }
    // Edit the file as it is on disk now, not the scan cache's copy.
    let read = std::fs::read_to_string(&f.path).map_err(|e| e.to_string())?.replace("\r\n", "\n").replace('\r', "\n");
    let keywords = || kw.todo.iter().chain(&kw.done);
    let state = || -> Result<Option<String>, String> {
        let Some(s) = arg("state").map(str::to_uppercase) else { return Ok(None) };
        match keywords().any(|k| *k == s) {
            true => Ok(Some(s)),
            false => Err(format!("{s} isn't a task keyword ({})", keywords().cloned().collect::<Vec<_>>().join(", "))),
        }
    };
    let (new, done) = match name {
        "append_to_note" => {
            let text = args.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).ok_or("text is required")?;
            (org::capture_insert(&read, arg("heading"), text, &kw), format!("Appended to {}", rel(&f.path)))
        }
        "add_task" => {
            let task = arg("task").ok_or("task is required")?;
            let st = state()?.or_else(|| kw.todo.first().cloned()).unwrap_or_else(|| "TODO".into());
            (org::capture_insert(&read, arg("heading"), &format!("* {st} {task}"), &kw), format!("Added \"{st} {task}\" to {}", rel(&f.path)))
        }
        "set_task_state" => {
            let st = state()?.ok_or("state is required")?;
            let line = heading_line(&read, &f.path, &kw, arg("heading"), args.get("line").and_then(Value::as_u64))?;
            let new = org_edit_op(&read, line, "keyword", Some(st), &kw, timeclock::now(), c.log_done)?;
            let now = new.lines().nth(line).unwrap_or("").to_string();
            (new, format!("{} line {}: {now}", rel(&f.path), line + 1))
        }
        "set_task_properties" => {
            let line = heading_line(&read, &f.path, &kw, arg("heading"), args.get("line").and_then(Value::as_u64))?;
            // A given field, "" included (it clears); trimmed.
            let given = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim);
            let split = |t: &str| t.split([':', ' ', ',']).filter(|t| !t.is_empty()).map(String::from).collect::<Vec<_>>();
            let fields = ["scheduled", "deadline", "priority", "tags", "add_tags", "effort"];
            if !fields.iter().any(|k| given(k).is_some()) {
                return Err(format!("give at least one of {}", fields.join(", ")));
            }
            let mut t = read.clone();
            for (k, kind) in [("scheduled", "SCHEDULED"), ("deadline", "DEADLINE")] {
                if let Some(v) = given(k) {
                    t = crate::planning_at(&t, line, kind, if v.is_empty() { "rm" } else { v }, crate::timeclock::now()).map_err(|e| format!("{k}: {e}: {v}"))?;
                }
            }
            if c.log_reschedule {
                t = org::log_reschedule(&read, &t, line, timeclock::now());
            }
            if let Some(p) = given("priority") {
                if !p.is_empty() && !(p.len() == 1 && p.chars().all(|c| c.is_ascii_alphabetic())) {
                    return Err(format!("priority must be a letter like A, B or C, not {p}"));
                }
                t = org::set_priority(&t, line, &kw, Some(p).filter(|p| !p.is_empty()));
            }
            if given("tags").is_some() || given("add_tags").is_some() {
                let mut tags = match given("tags") {
                    Some(v) => split(v),
                    None => org::parse(&f.path, &t, &kw).headlines.into_iter().find(|h| h.line == line).map(|h| h.tags).unwrap_or_default(),
                };
                for a in split(given("add_tags").unwrap_or("")) {
                    if !tags.contains(&a) {
                        tags.push(a);
                    }
                }
                t = org::set_tags(&t, line, &kw, tags);
            }
            if let Some(e) = given("effort") {
                let m = Some(e).filter(|e| !e.is_empty()).map(|e| org::parse_effort(e).ok_or_else(|| format!("effort: not a duration: {e} (try 0:30, 2h or 45min)"))).transpose()?;
                t = org::set_effort(&t, line, m);
            }
            // The heading and the planning line under it, as they read now.
            let shown: Vec<_> = t.lines().skip(line).take(2).enumerate().filter(|(i, l)| *i == 0 || l.contains("SCHEDULED:") || l.contains("DEADLINE:")).map(|(_, l)| l).collect();
            let done = format!("{} line {}: {}", rel(&f.path), line + 1, shown.join("\n"));
            (t, done)
        }
        n => return Err(format!("unknown tool {n}")),
    };
    // NOTE_WRITES only serialises writers in one process, so between this server and a running app the
    // content check is the guard: the save fails if the file no longer holds what the caller read (and
    // the app's autosave in turn sees this write as changed-on-disk). What's left is the microseconds
    // between write_checked's re-read and write_atomic's rename, where the last rename wins.
    write_checked(&f.path, new, Some(args.get("expect").and_then(Value::as_str).unwrap_or(&read)))?;
    Ok(done)
}

/// C's ledger file, when it's in the notes folder and not excluded from the AI.
fn ledger_file(c: &Config) -> Result<PathBuf, String> {
    let (root, p) = (c.notes(), ledger_path(c)?);
    check_in(std::slice::from_ref(&root), &p).map_err(|_| format!("the ledger file {} isn't in the notes folder", p.display()))?;
    if retrieve::excluded(&p, &root, &c.ai_exclude) {
        return Err(format!("{} is excluded from the AI (ai_exclude)", c.ledger_file));
    }
    Ok(p)
}

/// MONTH (`YYYY-MM`, default this month) of the ledger as JSON, its totals and entries limited to FILTER
/// (`#category` / `@payee`, the entry's first one); budgets always count the whole month.
fn ledger_summary(c: &Config, root: &Path, month: Option<&str>, filter: Option<&str>) -> Result<String, String> {
    let p = ledger_file(c)?;
    let month = month.map_or_else(|| crate::today().format("%Y-%m").to_string(), str::to_string);
    chrono::NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").map_err(|_| format!("month must be YYYY-MM, not {month}"))?;
    let keep: Box<dyn Fn(&ledger::Entry) -> bool> = match filter {
        None => Box::new(|_| true),
        Some(f) => {
            let (want, name) = match (f.strip_prefix('#'), f.strip_prefix('@')) {
                (Some(n), _) if !n.is_empty() => (true, n.to_lowercase()),
                (_, Some(n)) if !n.is_empty() => (false, n.to_lowercase()),
                _ => return Err(format!("filter must be a #category or an @payee, not {f}")),
            };
            Box::new(move |e| if want { e.category() } else { e.payee() }.is_some_and(|w| w.to_lowercase() == name))
        }
    };
    let text = read_or_empty(&p)?;
    let (all, _) = ledger::summarize(&text, &month, &c.ledger_currency);
    // Other entries blanked, so line numbers stay the file's.
    let kept: String = text.lines().map(|l| if ledger::parse_entry(l).is_some_and(|e| !keep(&e)) { "" } else { l }).collect::<Vec<_>>().join("\n");
    let (totals, rows) = ledger::summarize(&kept, &month, &c.ledger_currency);
    let m = |cents: i64| cents as f64 / 100.0;
    let out = json!({
        "path": p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/"), "month": month, "filter": filter,
        "totals": totals.iter().map(|t| json!({ "currency": t.currency, "income": m(t.income), "expenses": m(t.expense), "net": m(t.net),
            "categories": t.categories.iter().map(|(k, n)| json!({ "category": k, "amount": m(*n) })).collect::<Vec<_>>(),
            "payees": t.payees.iter().map(|(k, n)| json!({ "payee": k, "amount": m(*n) })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "budgets": ledger::budgets(&c.ledger_budgets, &all, &c.ledger_currency).iter().map(|b| json!({ "category": b.category, "currency": b.currency, "budget": m(b.budget), "used": m(b.used) })).collect::<Vec<_>>(),
        "entries": rows.iter().map(|r| json!({ "date": r.date, "amount": m(r.cents), "currency": r.currency, "text": r.text, "line": r.line + 1 })).collect::<Vec<_>>(),
    });
    Ok(serde_json::to_string_pretty(&out).unwrap())
}

/// Quick-add LINE to the ledger under its month, like the app's ledger_add (auto-category included), written with
/// the changed-on-disk check against the text just read; a missing ledger file is created.
fn add_ledger_entry(c: &Config, root: &Path, line: &str) -> Result<String, String> {
    let p = ledger_file(c)?;
    let read = read_or_empty(&p)?.replace("\r\n", "\n").replace('\r', "\n");
    let mut e = ledger::parse_quick(line, crate::today(), &c.ledger_currency)?;
    ledger::autocategory(&read, &mut e);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    write_checked(&p, ledger::add(&read, &e, &kw_of(c)), Some(&read)).map_err(|e| if e == "changed-on-disk" { "the ledger changed while writing: try again".into() } else { e })?;
    Ok(format!("Added \"{}\" to {} under {}", ledger::format_entry(&e), p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/"), e.date.format("%Y-%m")))
}

/// Longest agenda window, in days.
const MAX_AGENDA_DAYS: i64 = 62;

/// The open agenda items of FILES over FROM..TO (default today..today+7, at most 62 days), and the resolved dates.
/// Shared with `margin --agenda`.
pub(crate) fn agenda_items(c: &Config, files: &[Arc<org::OrgFile>], from: Option<&str>, to: Option<&str>) -> Result<(Vec<org::Item>, chrono::NaiveDate, chrono::NaiveDate), String> {
    let today = crate::today();
    let from = from.map(|d| crate::date_at(d, today)).transpose()?.unwrap_or(today);
    let to = to.map(|d| crate::date_at(d, today)).transpose()?.unwrap_or(from + chrono::Duration::days(7));
    if to < from {
        return Err(format!("to ({to}) is before from ({from})"));
    }
    let days = (to - from).num_days() + 1;
    if days > MAX_AGENDA_DAYS {
        return Err(format!("{from}..{to} is {days} days; at most {MAX_AGENDA_DAYS}"));
    }
    let kw = kw_of(c);
    Ok((org::agenda(files, &kw, from, days, today).into_iter().filter(|i| !i.keyword.as_deref().is_some_and(|k| kw.is_done(k))).collect(), from, to))
}

/// The agenda of FILES over FROM..TO (default today..today+7) as org-like text: an Overdue section (when
/// today is in the window), then one section per day with entries. Done tasks are left out.
fn agenda(c: &Config, files: &[Arc<org::OrgFile>], rel: &dyn Fn(&Path) -> String, from: Option<&str>, to: Option<&str>) -> Result<String, String> {
    let (items, from, to) = agenda_items(c, files, from, to)?;
    let line = |i: &org::Item| {
        let mut s = String::from("-");
        let mut add = |p: &str| {
            s.push(' ');
            s.push_str(p);
        };
        i.time.as_deref().into_iter().chain(i.keyword.as_deref()).for_each(&mut add);
        if let Some(p) = &i.priority {
            add(&format!("[#{p}]"));
        }
        add(&i.title);
        if !i.label.is_empty() {
            add(&format!("({})", i.label));
        }
        if i.kind == "timestamp" {
            add("[event]");
        }
        if i.habit.is_some() {
            add("[habit]");
        }
        if !i.tags.is_empty() {
            add(&format!(":{}:", i.tags.join(":")));
        }
        if let Some(m) = i.effort {
            add(&format!("effort {}:{:02}", m / 60, m % 60));
        }
        if !i.category.is_empty() {
            add(&format!("project {}", i.category));
        }
        if let Some(b) = &i.blocked_by {
            add(&format!("[blocked by \"{}\"]", b.title));
        }
        format!("{s} ({}:{})\n", rel(&i.path), i.line + 1)
    };
    // Overdue items sit on today: "Overdue Nd" deadlines and "Scheduled Nd ago" tasks.
    let (late, rest): (Vec<_>, Vec<_>) = items.iter().partition(|i| i.kind == "overdue" || (i.kind == "scheduled" && !i.label.is_empty()));
    let mut out = String::new();
    if !late.is_empty() {
        out.push_str("* Overdue\n");
        late.iter().for_each(|i| out.push_str(&line(i)));
    }
    for day in rest.chunk_by(|a, b| a.date == b.date) {
        out.push_str(&format!("* {}\n", day[0].date.format("%Y-%m-%d %A")));
        day.iter().for_each(|i| out.push_str(&line(i)));
    }
    Ok(if out.is_empty() { format!("Nothing on the agenda from {from} to {to}.") } else { out })
}

/// Clock in on PROJECT with TASK: the app's tc_in under the same locks, minus its backup (the app's
/// next one takes it). Shared with `margin --clock`.
pub(crate) fn clock_in(c: &Config, project: &str, task: &str) -> Result<String, String> {
    tc_of(c, &saved_profile(c)).locked(|tc| tc.clock_in(project, task, None))?;
    Ok(format!("⏱ Clocked in on: {project}"))
}

/// Clock out with NOTE (may be empty), like tc_out. Shared with `margin --clock-out`.
pub(crate) fn clock_out(c: &Config, note: &str) -> Result<String, String> {
    Ok(match tc_of(c, &saved_profile(c)).locked(|tc| tc.clock_out(note))? {
        false => "Not clocked in.".into(),
        true if note.is_empty() => "⏱ Clocked out.".into(),
        true => format!("⏱ Clocked out. Task: {note}"),
    })
}

/// Pause the running clock, like tc_break. Shared with `margin --break`.
pub(crate) fn take_break(c: &Config) -> Result<String, String> {
    tc_of(c, &saved_profile(c)).locked(|tc| {
        // current() is None on a break too, so tell the two apart.
        if tc.on_break().is_some() {
            return Ok("Already on a break.".into());
        }
        Ok(tc.take_break()?.map_or("Not clocked in.".into(), |p| format!("☕ On a break from: {p}")))
    })
}

/// End the break, like tc_resume. Shared with `margin --resume`.
pub(crate) fn resume(c: &Config) -> Result<String, String> {
    Ok(tc_of(c, &saved_profile(c)).locked(|tc| tc.resume())?.map_or("Not on a break.".into(), |p| format!("▶ Resumed on: {p}")))
}

/// Append TEXT (org) to the day file P for DAY, under HEADING (created if missing) or at its end; the
/// file is created with the journal template if missing. Whether it was created.
pub(crate) fn append_day(c: &Config, p: &Path, day: chrono::NaiveDate, heading: Option<&str>, text: &str) -> Result<bool, String> {
    // A new day file isn't in the scan cache yet, so this works on the path itself, not find().
    let created = !p.exists();
    if created {
        new_day_file(p, &journal_template_for(c, day), day)?;
    }
    let read = std::fs::read_to_string(p).map_err(|e| e.to_string())?.replace("\r\n", "\n").replace('\r', "\n");
    write_checked(p, org::capture_insert(&read, heading, text, &kw_of(c)), Some(&read))?;
    Ok(created)
}

/// The journal's day file under ROOT for DATE (default today), checked to lie inside ROOT, and its day.
pub(crate) fn journal_path(c: &Config, root: &Path, date: Option<&str>) -> Result<(PathBuf, chrono::NaiveDate), String> {
    let now = timeclock::now();
    let day = date.map(|d| crate::date_at(d, now.date())).transpose()?.unwrap_or(now.date());
    let p = capture_file(root, &journal_file(&c.daily_dir), None, day.and_time(now.time()))?;
    check_in(&[root.to_path_buf()], &p).map_err(|_| format!("{} isn't in the notes folder", p.display()))?;
    Ok((p, day))
}

/// TEXT cut at MAX_NOTE bytes, with a note saying so.
fn cut(mut text: String) -> String {
    if text.len() > MAX_NOTE {
        let cut = (0..=MAX_NOTE).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        let len = text.len();
        text.truncate(cut);
        text.push_str(&format!("\n\n[truncated: first {cut} of {len} bytes]"));
    }
    text
}

/// The 0-based line of the heading in TEXT at LINE (1-based), else of the one titled HEADING (any
/// case); an error listing the candidates when several match.
fn heading_line(text: &str, path: &Path, kw: &org::Kw, heading: Option<&str>, line: Option<u64>) -> Result<usize, String> {
    let f = org::parse(path, text, kw);
    if let Some(n) = line {
        return f.headlines.iter().find(|h| h.line as u64 + 1 == n).map(|h| h.line).ok_or_else(|| format!("line {n} isn't a heading"));
    }
    let t = heading.ok_or("give a heading or a line")?;
    let hits: Vec<_> = f.headlines.iter().filter(|h| h.title.eq_ignore_ascii_case(t)).collect();
    match hits[..] {
        [h] => Ok(h.line),
        [] => Err(format!("no heading titled {t}")),
        _ => Err(format!("{} headings are titled {t}, at lines {}: pass line instead", hits.len(), hits.iter().map(|h| (h.line + 1).to_string()).collect::<Vec<_>>().join(", "))),
    }
}

/// The note at PATH (relative to ROOT, or absolute inside it), else the one titled TITLE (or with that alias; see retrieve::by_title).
fn find<'a>(files: &'a [Arc<org::OrgFile>], root: &Path, path: Option<&str>, title: Option<&str>) -> Result<&'a Arc<org::OrgFile>, String> {
    if let Some(p) = path {
        let p = root.join(p);
        check_in(&[root.to_path_buf()], &p).map_err(|_| format!("{} isn't in the notes folder", p.display()))?;
        return files.iter().find(|f| f.path == p).ok_or_else(|| format!("no note at {}", p.display()));
    }
    let t = title.ok_or("give a path or a title")?;
    retrieve::by_title(files, t).ok_or_else(|| format!("no note titled {}", t.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (PathBuf, Ctx) {
        let d = std::env::temp_dir().join(format!("margin-mcp-{}", notes::gen_id()));
        let n = d.join("notes");
        std::fs::create_dir_all(n.join("private")).unwrap();
        std::fs::write(n.join("a.org"), ":PROPERTIES:\n:ID: aaa\n:END:\n#+title: Alpha\n\nApples and pears.\nSee [[id:bbb][Beta]].\n* TODO Buy apples :shop:\n* DONE Eat pears\n").unwrap();
        std::fs::write(n.join("b.org"), ":PROPERTIES:\n:ID: bbb\n:END:\n#+title: Beta\n\nMore apples here.\n").unwrap();
        std::fs::write(n.join("private/s.org"), "#+title: Secret\n\nApples in secret.\n* TODO Hidden task\n").unwrap();
        std::fs::write(d.join("outside.org"), "#+title: Out\n").unwrap();
        let cfg = d.join("config.toml");
        let c = Config { notes_dir: n.to_string_lossy().into(), data_dir: d.join("data").to_string_lossy().into(), ai_exclude: vec!["/private/".into()], ..Config::default() };
        std::fs::write(&cfg, toml::to_string(&c).unwrap()).unwrap();
        (d.clone(), Ctx::new(cfg, d.join("local")))
    }

    fn rpc(ctx: &Ctx, method: &str, params: Value) -> Value {
        serde_json::from_str(&handle(ctx, &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string()).unwrap()).unwrap()
    }

    /// (text, isError) of tools/call NAME.
    fn tool(ctx: &Ctx, name: &str, args: Value) -> (String, bool) {
        let r = rpc(ctx, "tools/call", json!({ "name": name, "arguments": args }));
        (r["result"]["content"][0]["text"].as_str().unwrap().to_string(), r["result"]["isError"].as_bool().unwrap())
    }

    #[test]
    fn protocol() {
        let (_d, ctx) = setup();
        let r = rpc(&ctx, "initialize", json!({ "protocolVersion": "2025-03-26" }));
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "margin");
        let names: Vec<_> = rpc(&ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["search_notes", "read_note", "list_notes", "list_tasks", "time_report", "list_projects", "clock_status", "neighbors", "read_journal", "agenda"]);
        assert_eq!(handle(&ctx, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        assert_eq!(rpc(&ctx, "nope", json!({}))["error"]["code"], -32601);
        let bad: Value = serde_json::from_str(&handle(&ctx, "{oops").unwrap()).unwrap();
        assert_eq!(bad["error"]["code"], -32700);
        assert!(tool(&ctx, "nope", json!({})).1);
    }

    #[test]
    fn prompts() {
        let (_d, ctx) = setup();
        assert_eq!(rpc(&ctx, "initialize", json!({}))["result"]["capabilities"]["prompts"], json!({}));
        // Listed with mcp_write off, beside the tools.
        assert!(!rpc(&ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().is_empty());
        let list = rpc(&ctx, "prompts/list", json!({}))["result"]["prompts"].as_array().unwrap().clone();
        assert_eq!(list.len(), 3);
        for p in list {
            assert!(!p["description"].as_str().unwrap().is_empty(), "{p}");
            let r = rpc(&ctx, "prompts/get", json!({ "name": p["name"] }))["result"].clone();
            assert_eq!((r["description"].clone(), r["messages"].as_array().unwrap().len()), (p["description"].clone(), 1), "{r}");
            let m = &r["messages"][0];
            assert_eq!((&m["role"], &m["content"]["type"]), (&json!("user"), &json!("text")), "{m}");
            assert!(m["content"]["text"].as_str().unwrap().len() > 100, "{m}");
        }
        assert_eq!(rpc(&ctx, "prompts/get", json!({ "name": "nope" }))["error"]["code"], -32602);
        assert_eq!(rpc(&ctx, "prompts/get", json!({}))["error"]["code"], -32602);
    }

    #[test]
    fn encrypted_blocks_stay_out() {
        let (d, ctx) = setup();
        std::fs::write(d.join("notes/v.org"), "#+title: Vault\n* Locked :crypt:\n-----BEGIN MARGIN ENCRYPTED-----\nv=1 zebra\nzebra==\n-----END MARGIN ENCRYPTED-----\nvisible\n").unwrap();
        let (r, err) = tool(&ctx, "read_note", json!({ "title": "vault" }));
        assert!(!err && r.contains("visible") && !r.contains("zebra") && !r.contains("ENCRYPTED"), "{r}");
        assert_eq!(tool(&ctx, "search_notes", json!({ "query": "zebra" })).0, "[]");
    }

    #[test]
    fn notes_tools() {
        let (_d, ctx) = setup();
        assert!(ctx.cache.is_empty());
        let (s, err) = tool(&ctx, "search_notes", json!({ "query": "apples" }));
        assert!(!err && s.contains("a.org") && s.contains("b.org") && !s.contains("Secret"), "{s}");
        assert!(!ctx.cache.is_empty());
        let (s, err) = tool(&ctx, "search_notes", json!({ "query": "re:[a-" }));
        assert!(err && s.starts_with("bad pattern"), "{s}");
        let (l, _) = tool(&ctx, "list_notes", json!({}));
        assert!(l.contains("Alpha") && !l.contains("Secret"), "{l}");
        let (r, err) = tool(&ctx, "read_note", json!({ "title": "beta" }));
        assert!(!err && r.contains("More apples here."), "{r}");
        assert!(tool(&ctx, "read_note", json!({ "path": "a.org" })).0.contains("Apples and pears."));
        // Path traversal and the excluded note are refused.
        let (t, err) = tool(&ctx, "read_note", json!({ "path": "../outside.org" }));
        assert!(err && t.contains("isn't in the notes folder"), "{t}");
        let (x, err) = tool(&ctx, "read_note", json!({ "path": "private/s.org" }));
        assert!(err && x.contains("ai_exclude"), "{x}");
        let (n, _) = tool(&ctx, "neighbors", json!({ "title": "Beta" }));
        let n: Value = serde_json::from_str(&n).unwrap();
        assert_eq!(n["linked"][0]["title"], "Alpha");
        assert_eq!(n["backlinks"][0]["path"], "a.org");
    }

    #[test]
    fn write_tools() {
        let (d, ctx) = setup();
        let n = d.join("notes");
        let listed = |ctx: &Ctx| rpc(ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "create_note");
        // Off by default: hidden, refused, and the instructions say read-only.
        assert!(!listed(&ctx));
        let (e, err) = tool(&ctx, "create_note", json!({ "title": "New" }));
        assert!(err && e.contains("mcp_write"), "{e}");
        assert!(rpc(&ctx, "initialize", json!({}))["result"]["instructions"].as_str().unwrap().starts_with("Read-only"));
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        c.mcp_write = true;
        c.log_done = true;
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(listed(&ctx));
        assert!(!rpc(&ctx, "initialize", json!({}))["result"]["instructions"].as_str().unwrap().starts_with("Read-only"));

        // create_note, inside the notes folder only, never into an excluded one.
        let (r, err) = tool(&ctx, "create_note", json!({ "title": "Fresh idea", "body": "Body text.", "folder": "ideas" }));
        assert!(!err && r.starts_with("Created ideas/") && r.contains("fresh_idea"), "{r}");
        let made = std::fs::read_dir(n.join("ideas")).unwrap().next().unwrap().unwrap().path();
        let t = std::fs::read_to_string(made).unwrap();
        assert!(t.contains("#+title: Fresh idea") && t.ends_with("Body text.\n"), "{t}");
        assert!(tool(&ctx, "create_note", json!({ "title": "X", "folder": "../out" })).0.contains("isn't in the notes folder"));
        assert!(tool(&ctx, "create_note", json!({ "title": "X", "folder": "private" })).0.contains("ai_exclude"));
        assert!(ctx.cache.is_empty(), "create_note doesn't scan the notes tree");

        // append_to_note and add_task, under a heading (created if missing).
        let (r, err) = tool(&ctx, "append_to_note", json!({ "path": "b.org", "text": "A new line.", "heading": "Log" }));
        assert!(!err && r == "Appended to b.org", "{r}");
        let (r, err) = tool(&ctx, "add_task", json!({ "title": "Beta", "task": "Call Bob", "heading": "Log" }));
        assert!(!err && r.contains("TODO Call Bob"), "{r}");
        assert_eq!(std::fs::read_to_string(n.join("b.org")).unwrap(), ":PROPERTIES:\n:ID: bbb\n:END:\n#+title: Beta\n\nMore apples here.\n* Log\nA new line.\n** TODO Call Bob\n");
        assert!(tool(&ctx, "add_task", json!({ "path": "b.org", "task": "x", "state": "MAYBE" })).0.contains("isn't a task keyword"));

        // Traversal and excluded notes are refused, and nothing is written.
        assert!(tool(&ctx, "append_to_note", json!({ "path": "../outside.org", "text": "x" })).0.contains("isn't in the notes folder"));
        assert!(tool(&ctx, "append_to_note", json!({ "path": "private/s.org", "text": "x" })).0.contains("ai_exclude"));
        assert!(tool(&ctx, "set_task_state", json!({ "path": "private/s.org", "heading": "Hidden task", "state": "DONE" })).1);
        assert_eq!(std::fs::read_to_string(d.join("outside.org")).unwrap(), "#+title: Out\n");
        assert!(!std::fs::read_to_string(n.join("private/s.org")).unwrap().contains("DONE"));

        // set_task_state goes through org_edit_op (CLOSED with log_done); an ambiguous title lists the lines.
        let (r, err) = tool(&ctx, "set_task_state", json!({ "path": "a.org", "heading": "buy apples", "state": "done" }));
        assert!(!err && r == "a.org line 8: * DONE Buy apples :shop:", "{r}");
        assert!(std::fs::read_to_string(n.join("a.org")).unwrap().contains("* DONE Buy apples :shop:\nCLOSED: ["));
        std::fs::write(n.join("c.org"), "#+title: Gamma\n* TODO Dup\n* TODO Dup\n").unwrap();
        let (e, err) = tool(&ctx, "set_task_state", json!({ "path": "c.org", "heading": "Dup", "state": "DONE" }));
        assert!(err && e.contains("at lines 2, 3"), "{e}");
        assert!(!tool(&ctx, "set_task_state", json!({ "path": "c.org", "line": 3, "state": "DONE" })).1);
        assert_eq!(std::fs::read_to_string(n.join("c.org")).unwrap().lines().nth(1), Some("* TODO Dup"));

        // A stale EXPECT (the file changed since the caller read it) is refused.
        let (e, err) = tool(&ctx, "append_to_note", json!({ "path": "c.org", "text": "late", "expect": "#+title: Gamma\n" }));
        assert!(err && e.contains("changed since"), "{e}");
        assert!(!std::fs::read_to_string(n.join("c.org")).unwrap().contains("late"));
    }

    #[test]
    fn task_properties_tool() {
        let (d, ctx) = setup();
        let n = d.join("notes");
        let p = n.join("t.org");
        let read = || std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, "#+title: T\n* TODO Water plants :home:\nDEADLINE: <2026-03-01 Sun> SCHEDULED: <2026-01-05 Mon +1w -2d>\n* TODO Other\n").unwrap();
        // Off by default: hidden and refused.
        let (e, err) = tool(&ctx, "set_task_properties", json!({ "path": "t.org", "heading": "Other", "priority": "A" }));
        assert!(err && e.contains("mcp_write"), "{e}");
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        c.mcp_write = true;
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(rpc(&ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "set_task_properties"));
        assert!(rpc(&ctx, "initialize", json!({}))["result"]["instructions"].as_str().unwrap().contains("schedule"));

        // A new date keeps the repeater and warning, the other planning entry stays; priority, tags and effort together.
        let (r, err) = tool(&ctx, "set_task_properties", json!({ "path": "t.org", "heading": "water plants", "scheduled": "2026-02-02 9:00", "priority": "a", "add_tags": "garden home", "effort": "1h 30m" }));
        assert!(!err, "{r}");
        assert_eq!(r, "t.org line 2: * TODO [#A] Water plants :home:garden:\nDEADLINE: <2026-03-01 Sun> SCHEDULED: <2026-02-02 Mon 09:00 +1w -2d>");
        // The moved SCHEDULED day is logged (log_reschedule, on by default).
        let log = read().lines().find(|l| l.starts_with("- Rescheduled")).unwrap().to_string();
        assert!(log.starts_with("- Rescheduled from \"[2026-01-05 Mon]\" on ["), "{log}");
        assert_eq!(read(), format!("#+title: T\n* TODO [#A] Water plants :home:garden:\nDEADLINE: <2026-03-01 Sun> SCHEDULED: <2026-02-02 Mon 09:00 +1w -2d>\n:PROPERTIES:\n:EFFORT: 1:30\n:END:\n:LOGBOOK:\n{log}\n:END:\n* TODO Other\n"));
        // "" clears; tags replace.
        assert!(!tool(&ctx, "set_task_properties", json!({ "path": "t.org", "line": 2, "deadline": "", "priority": "", "tags": "x:y", "effort": "" })).1);
        assert_eq!(read(), format!("#+title: T\n* TODO Water plants :x:y:\nSCHEDULED: <2026-02-02 Mon 09:00 +1w -2d>\n:LOGBOOK:\n{log}\n:END:\n* TODO Other\n"));
        // Relative dates are read against today.
        assert!(!tool(&ctx, "set_task_properties", json!({ "path": "t.org", "heading": "Other", "deadline": "+3d" })).1);
        let due = (timeclock::now().date() + chrono::Duration::days(3)).format("%Y-%m-%d %a").to_string();
        assert!(read().ends_with(&format!("* TODO Other\nDEADLINE: <{due}>\n")), "{}", read());

        // Bad values, no fields and a stale EXPECT change nothing.
        let before = read();
        for (args, msg) in [
            (json!({ "path": "t.org", "heading": "Other", "priority": "A", "scheduled": "someday" }), "scheduled"),
            (json!({ "path": "t.org", "heading": "Other", "priority": "AA" }), "priority"),
            (json!({ "path": "t.org", "heading": "Other", "tags": "a", "effort": "soon" }), "not a duration"),
            (json!({ "path": "t.org", "heading": "Other" }), "at least one"),
            (json!({ "path": "t.org", "heading": "Other", "priority": "B", "expect": "#+title: T\n" }), "changed since"),
        ] {
            let (e, err) = tool(&ctx, "set_task_properties", args);
            assert!(err && e.contains(msg), "{e}");
        }
        assert_eq!(read(), before);
    }

    #[test]
    fn journal_tools() {
        let (d, ctx) = setup();
        let n = d.join("notes");
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        c.journal_template = "* Morning\n".into();
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        let today = timeclock::now().date().format("%Y-%m-%d").to_string();
        let day = n.join(format!("daily/{today}.org"));
        // Read-only: a missing day is no error; appending needs mcp_write.
        let (r, err) = tool(&ctx, "read_journal", json!({}));
        assert!(!err && r.starts_with(&format!("No journal entry for {today}")), "{r}");
        let (e, err) = tool(&ctx, "append_to_journal", json!({ "text": "x" }));
        assert!(err && e.contains("mcp_write") && !day.exists(), "{e}");
        c.mcp_write = true;
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(rpc(&ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "append_to_journal"));

        // The day file is created with the template, then appended to under a heading.
        let (r, err) = tool(&ctx, "append_to_journal", json!({ "text": "Coffee.", "heading": "Morning" }));
        assert!(!err && r == format!("Created and appended to daily/{today}.org"), "{r}");
        let (r, err) = tool(&ctx, "append_to_journal", json!({ "text": "Wrote code." }));
        assert!(!err && r == format!("Appended to daily/{today}.org"), "{r}");
        let t = std::fs::read_to_string(&day).unwrap();
        assert!(t.contains(&format!("#+title: {today}\n")) && t.ends_with("* Morning\nCoffee.\nWrote code.\n"), "{t}");
        let (r, err) = tool(&ctx, "read_journal", json!({ "date": today }));
        assert!(!err && r.starts_with(&format!("# Journal {today} (daily/{today}.org)")) && r.contains("Coffee."), "{r}");
        assert!(tool(&ctx, "read_journal", json!({ "date": "-1" })).0.starts_with("No journal entry"));
        assert!(tool(&ctx, "read_journal", json!({ "date": "not a date" })).1);

        // An excluded daily folder is refused, and no file is created; an empty daily_dir stays in the notes folder.
        c.ai_exclude = vec!["/daily/".into()];
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(tool(&ctx, "read_journal", json!({})).0.contains("ai_exclude"));
        let (e, err) = tool(&ctx, "append_to_journal", json!({ "text": "x", "date": "-1" }));
        assert!(err && e.contains("ai_exclude") && std::fs::read_dir(n.join("daily")).unwrap().count() == 1, "{e}");
        c.daily_dir = "/".into();
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(!tool(&ctx, "append_to_journal", json!({ "text": "x" })).1);
        assert!(n.join(format!("{today}.org")).exists());
        // Neither journal tool parsed the notes tree.
        assert!(ctx.cache.is_empty());
    }

    #[test]
    fn clock_tools() {
        let (d, ctx) = setup();
        let log = d.join("data/work/timelog.jsonl");
        // Off by default: hidden and refused, nothing written.
        assert!(!rpc(&ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "clock_in"));
        let (e, err) = tool(&ctx, "clock_in", json!({ "project": "Margin" }));
        assert!(err && e.contains("mcp_write") && !log.exists(), "{e}");
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        c.mcp_write = true;
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        // Works without a notes folder, like the time tools.
        std::fs::remove_dir_all(d.join("notes")).unwrap();
        assert_eq!(tool(&ctx, "clock_out", json!({})), ("Not clocked in.".to_string(), false));
        assert!(tool(&ctx, "clock_in", json!({})).1);
        assert_eq!(tool(&ctx, "clock_in", json!({ "project": "Margin", "task": "MCP" })), ("⏱ Clocked in on: Margin".to_string(), false));
        assert_eq!(tc_of(&load(&ctx), "Work").current().map(|c| (c.1, c.2)), Some(("Margin".into(), "MCP".into())));
        // A break pauses it (twice doesn't stack), resume picks project and task up again.
        let st = |ctx: &Ctx| serde_json::from_str::<Value>(&tool(ctx, "clock_status", json!({})).0).unwrap();
        assert_eq!(tool(&ctx, "resume", json!({})), ("Not on a break.".to_string(), false));
        assert_eq!(tool(&ctx, "take_break", json!({})), ("☕ On a break from: Margin".to_string(), false));
        assert_eq!(tool(&ctx, "take_break", json!({})), ("Already on a break.".to_string(), false));
        let s = st(&ctx);
        assert_eq!((&s["clocked_in"], &s["on_break"]), (&json!(false), &json!("Margin")), "{s}");
        assert_eq!(tool(&ctx, "resume", json!({})), ("▶ Resumed on: Margin".to_string(), false));
        assert_eq!(tool(&ctx, "resume", json!({})), ("Not on a break.".to_string(), false));
        assert_eq!(tc_of(&load(&ctx), "Work").current().map(|c| (c.1, c.2)), Some(("Margin".into(), "MCP".into())));
        assert_eq!(tool(&ctx, "clock_out", json!({ "note": "Wrote tools" })), ("⏱ Clocked out. Task: Wrote tools".to_string(), false));
        assert_eq!(tc_of(&load(&ctx), "Work").current(), None);
        assert_eq!(tool(&ctx, "take_break", json!({})), ("Not clocked in.".to_string(), false));
        assert!(d.join("data/work/.timelog.lock").exists());
    }

    #[test]
    fn ledger_tools() {
        let (d, ctx) = setup();
        let ledger = d.join("notes/ledger.org");
        let names = |ctx: &Ctx| rpc(ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        // Write off: refused, nothing written; no ledger file: no summary tool.
        assert!(!names(&ctx).iter().any(|n| n.starts_with("ledger") || n == "add_ledger_entry"));
        assert!(tool(&ctx, "add_ledger_entry", json!({ "line": "12.50 lunch" })).0.contains("mcp_write") && !ledger.exists());
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        (c.mcp_write, c.ledger_budgets) = (true, vec!["food=20".into()]);
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        // A bad line writes nothing.
        let (e, err) = tool(&ctx, "add_ledger_entry", json!({ "line": "lunch 12.50" }));
        assert!(err && e.contains("amount") && !ledger.exists(), "{e}");
        assert_eq!(tool(&ctx, "add_ledger_entry", json!({ "line": "2026-03-05 12.50 lunch @anna #food" })), ("Added \"- 2026-03-05 -12.50 EUR lunch @anna #food\" to ledger.org under 2026-03".to_string(), false));
        // Same payee: its category; income and another currency; a later month gets its own heading.
        assert!(tool(&ctx, "add_ledger_entry", json!({ "line": "2026-03-06 8 coffee @Anna" })).0.ends_with("coffee @Anna #food\" to ledger.org under 2026-03"));
        tool(&ctx, "add_ledger_entry", json!({ "line": "2026-03-31 +1000 salary" }));
        tool(&ctx, "add_ledger_entry", json!({ "line": "2026-03-20 5 USD snack @bob" }));
        tool(&ctx, "add_ledger_entry", json!({ "line": "2026-04-01 3 tea" }));
        let text = std::fs::read_to_string(&ledger).unwrap();
        assert!(text.starts_with("* 2026-03\n- 2026-03-05 -12.50 EUR lunch @anna #food\n- 2026-03-06 -8.00 EUR coffee @Anna #food\n") && text.contains("* 2026-04\n- 2026-04-01 -3.00 EUR tea"), "{text}");
        assert!(names(&ctx).contains(&"ledger_summary".to_string()));
        let sum = |args: Value| serde_json::from_str::<Value>(&tool(&ctx, "ledger_summary", args).0).unwrap();
        let s = sum(json!({ "month": "2026-03" }));
        assert_eq!((&s["totals"][0]["currency"], &s["totals"][0]["income"], &s["totals"][0]["expenses"], &s["totals"][0]["net"]), (&json!("EUR"), &json!(1000.0), &json!(-20.5), &json!(979.5)), "{s}");
        assert_eq!(s["totals"][1]["currency"], "USD");
        assert_eq!(s["totals"][0]["categories"][0], json!({ "category": null, "amount": 1000.0 }));
        assert_eq!(s["budgets"], json!([{ "category": "food", "currency": "EUR", "budget": 20.0, "used": 20.5 }]));
        assert_eq!((s["entries"].as_array().unwrap().len(), &s["entries"][0]["line"]), (4, &json!(2)));
        // A filter narrows totals and entries (line numbers stay the file's), not the budgets.
        let f = sum(json!({ "month": "2026-03", "filter": "@ANNA" }));
        assert_eq!((&f["totals"][0]["net"], f["entries"].as_array().unwrap().len(), &f["entries"][1]["line"], &f["budgets"][0]["used"]), (&json!(-20.5), 2, &json!(3), &json!(20.5)), "{f}");
        assert_eq!(sum(json!({ "month": "2026-03", "filter": "#food" }))["entries"].as_array().unwrap().len(), 2);
        assert!(tool(&ctx, "ledger_summary", json!({ "filter": "food" })).1);
        assert!(tool(&ctx, "ledger_summary", json!({ "month": "March" })).1);
        // Excluded from the AI: hidden, refused, untouched.
        c.ai_exclude.push("ledger.org".into());
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(!names(&ctx).contains(&"ledger_summary".to_string()));
        assert!(tool(&ctx, "ledger_summary", json!({})).0.contains("ai_exclude"));
        assert!(tool(&ctx, "add_ledger_entry", json!({ "line": "1 x" })).0.contains("ai_exclude"));
        assert_eq!(std::fs::read_to_string(&ledger).unwrap(), text);
    }

    #[test]
    fn related_notes_tool() {
        let (d, ctx) = setup();
        let n = d.join("notes");
        let listed = |ctx: &Ctx| rpc(ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "related_notes");
        // Off by default: hidden and refused.
        assert!(!listed(&ctx));
        let (e, err) = tool(&ctx, "related_notes", json!({ "path": "a.org" }));
        assert!(err && e.contains("Semantic search is off"), "{e}");
        let mut c = Config::load(&ctx.cfg_path).unwrap();
        c.ai_semantic = true;
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        assert!(listed(&ctx));
        // No index yet (or one by another model).
        let (e, err) = tool(&ctx, "related_notes", json!({ "path": "a.org" }));
        assert!(err && e.contains("index is empty"), "{e}");
        let file = embed::index_path(&ctx.local_dir, &c.notes());
        let v = |path: &str, vec: Vec<f32>| embed::Indexed { path: n.join(path), mtime: 1, chunks: vec![embed::Vector { line: 5, hash: 0, vec }] };
        let mut ix = embed::Index::new("other-model");
        ix.dim = 2;
        ix.files = vec![v("a.org", vec![1.0, 0.0]), v("b.org", vec![0.6, 0.8]), v("private/s.org", vec![1.0, 0.1])];
        ix.save(&file).unwrap();
        assert!(tool(&ctx, "related_notes", json!({ "path": "a.org" })).0.contains("index is empty"));
        ix.model = "nomic-embed-text".into();
        ix.save(&file).unwrap();
        // B is found, the excluded note (closer) is skipped, and the index file is left alone.
        let before = std::fs::read(&file).unwrap();
        let (r, err) = tool(&ctx, "related_notes", json!({ "title": "alpha", "k": 5 }));
        assert!(!err, "{r}");
        assert_eq!(serde_json::from_str::<Value>(&r).unwrap(), json!([{ "path": "b.org", "title": "Beta", "heading": "", "line": 6, "text": "More apples here.", "score": 0.6 }]));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(tool(&ctx, "related_notes", json!({ "path": "private/s.org" })).0.contains("ai_exclude"));
        assert!(tool(&ctx, "related_notes", json!({ "path": "../outside.org" })).0.contains("isn't in the notes folder"));

        // search_by_meaning embeds the query through Ollama (a stub here), with the model's query prefix.
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        c.ai_url = format!("http://{}", l.local_addr().unwrap());
        std::fs::write(&ctx.cfg_path, toml::to_string(&c).unwrap()).unwrap();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut req, mut buf) = (vec![], [0; 4096]);
            while !String::from_utf8_lossy(&req).contains("}") {
                let n = s.read(&mut buf).unwrap();
                req.extend_from_slice(&buf[..n]);
            }
            let body = r#"{"embeddings":[[0.0,1.0]]}"#;
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8_lossy(&req).into_owned()
        });
        let (r, err) = tool(&ctx, "search_by_meaning", json!({ "query": "fruit" }));
        assert!(!err, "{r}");
        assert_eq!(serde_json::from_str::<Value>(&r).unwrap(), json!([{ "path": "b.org", "title": "Beta", "heading": "", "line": 6, "text": "More apples here.", "score": 0.8 },
            { "path": "a.org", "title": "Alpha", "heading": "", "line": 6, "text": "Apples and pears.", "score": 0.0 }]));
        assert!(srv.join().unwrap().contains(r#""input":["search_query: fruit"]"#));
        assert!(tool(&ctx, "search_by_meaning", json!({})).0.contains("query is required"));
        // Not offered with the built-in backend (no e5 model load in this process).
        let names = |ctx: &Ctx| rpc(ctx, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(names(&ctx).contains(&"search_by_meaning".into()));
        // Nor with Ollama chat and the built-in embedder (#1148): its id is never sent to Ollama (the
        // stub has quit, so a call would fail some other way).
        let builtin = |c: &mut Config| {
            std::fs::write(&ctx.cfg_path, toml::to_string(c).unwrap()).unwrap();
            assert!(listed(&ctx) && !names(&ctx).contains(&"search_by_meaning".into()));
            let (e, err) = tool(&ctx, "search_by_meaning", json!({ "query": "fruit" }));
            assert!(err && e.contains("needs an Ollama embedding model"), "{e}");
        };
        c.ai_embed_model = crate::ai::EMBED_MODELS[0].id.into();
        builtin(&mut c);
        c.ai_embed_model = "nomic-embed-text".into();
        c.ai_backend = crate::ai::Backend::Embedded;
        builtin(&mut c);
    }

    #[test]
    fn agenda_tool() {
        let (d, ctx) = setup();
        let n = d.join("notes");
        let day = |k: i64| timeclock::now().date() + chrono::Duration::days(k);
        let ts = |k: i64| day(k).format("%Y-%m-%d %a").to_string();
        std::fs::write(n.join("plan.org"), format!(
            "#+title: Plan\n* TODO Late report\nSCHEDULED: <{}>\n* NEXT [#A] Pay rent\nDEADLINE: <{}>\n:PROPERTIES:\n:EFFORT: 0:30\n:END:\n* TODO Standup :work:\nSCHEDULED: <{} 09:00>\n* Dentist\n<{} 14:00>\n* DONE Old thing\nSCHEDULED: <{}>\n",
            ts(-3), ts(-1), ts(0), ts(2), ts(1))).unwrap();
        std::fs::write(n.join("private/p.org"), format!("#+title: P\n* TODO Secret plan\nSCHEDULED: <{}>\n", ts(0))).unwrap();
        let (r, err) = tool(&ctx, "agenda", json!({}));
        assert!(!err, "{r}");
        let today = day(0).format("%Y-%m-%d %A").to_string();
        assert!(r.starts_with(&format!("* Overdue\n- NEXT [#A] Pay rent (Overdue 1d) effort 0:30 project plan (plan.org:4)\n- TODO Late report (Scheduled 3d ago) project plan (plan.org:2)\n* {today}\n- 09:00 TODO Standup :work: project plan (plan.org:9)\n")), "{r}");
        assert!(r.contains(&format!("* {}\n- 14:00 Dentist [event] project plan (plan.org:11)\n", day(2).format("%Y-%m-%d %A"))), "{r}");
        // Each overdue task once, no done tasks, no excluded notes.
        assert_eq!((r.matches("Late report").count(), r.matches("Pay rent").count()), (1, 1), "{r}");
        assert!(!r.contains("Old thing") && !r.contains("Secret"), "{r}");
        // A past window has no Overdue section; relative days work; bad ranges are refused.
        let (r, err) = tool(&ctx, "agenda", json!({ "from": "-3", "to": "-1" }));
        assert!(!err && r.starts_with(&format!("* {}\n- TODO Late report project plan", day(-3).format("%Y-%m-%d %A"))) && !r.contains("Overdue"), "{r}");
        assert_eq!(tool(&ctx, "agenda", json!({ "from": "+10", "to": "+11" })).0, format!("Nothing on the agenda from {} to {}.", day(10), day(11)));
        assert!(tool(&ctx, "agenda", json!({ "from": "+2", "to": "+1" })).0.contains("before"));
        assert!(tool(&ctx, "agenda", json!({ "to": "+100" })).0.contains("at most 62"));
        assert!(tool(&ctx, "agenda", json!({ "from": "someday" })).1);
    }

    #[test]
    fn tasks_time_and_errors() {
        let (d, ctx) = setup();
        let (t, _) = tool(&ctx, "list_tasks", json!({}));
        assert!(t.contains("Buy apples") && !t.contains("Eat pears") && !t.contains("Hidden task"), "{t}");
        assert!(tool(&ctx, "list_tasks", json!({ "state": "done" })).0.contains("Eat pears"));
        assert!(tool(&ctx, "list_tasks", json!({ "project": "SHOP" })).0.contains("Buy apples"));
        assert_eq!(tool(&ctx, "list_tasks", json!({ "project": "none" })).0, "[]");
        let (r, err) = tool(&ctx, "time_report", json!({ "from": "2026-01-05", "to": "2026-01-11" }));
        assert!(!err && r.contains("2026-01-05"), "{r}");
        assert!(tool(&ctx, "time_report", json!({ "from": "2026-01-05", "to": "2026-01-01" })).1);
        assert_eq!(tool(&ctx, "list_projects", json!({})), ("{}".to_string(), false));
        let status = |ctx: &Ctx| serde_json::from_str::<Value>(&tool(ctx, "clock_status", json!({})).0).unwrap();
        let s = status(&ctx);
        assert_eq!((&s["profile"], &s["clocked_in"], &s["project"], &s["today_hours"]), (&json!("Work"), &json!(false), &Value::Null, &json!(0.0)));
        tc_of(&load(&ctx), "Work").clock_in("Margin", "MCP", None).unwrap();
        let s = status(&ctx);
        assert_eq!((&s["clocked_in"], &s["project"], &s["task"]), (&json!(true), &json!("Margin"), &json!("MCP")), "{s}");
        assert!(s["since"].is_string(), "{s}");
        std::fs::remove_dir_all(d.join("notes")).unwrap();
        let (e, err) = tool(&ctx, "list_notes", json!({}));
        assert!(err && e.contains("doesn't exist"), "{e}");
    }
}
