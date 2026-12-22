// todo.txt / Todoist CSV (#1677) / Taskwarrior JSON (#1681) task import: every task becomes an org heading in a new note
// <notes>/imported/<name>.org (`<name>-2.org`… on a re-run). The source is only read; the note is
// created new, never written over.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;
use serde::Serialize;
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

#[derive(Default)]
struct Task {
    level: usize,
    /// None for a Todoist section or `* ` note-only item: a plain heading.
    todo: Option<bool>,
    pri: Option<char>,
    title: String,
    tags: Vec<String>,
    closed: Option<NaiveDate>,
    deadline: Option<String>,
    scheduled: Option<String>,
    created: Option<NaiveDate>,
    body: Vec<String>,
}

#[derive(Serialize, Default, Debug)]
pub struct Summary {
    /// `todo.txt`, `Todoist CSV` or `Taskwarrior JSON`.
    pub format: String,
    pub tasks: usize,
    pub done: usize,
    /// Tasks with a deadline or scheduled date.
    pub dated: usize,
    pub priorities: usize,
    /// Lines/rows that held no task (an empty title, a Todoist note without a task, an unknown row type).
    pub skipped: usize,
    /// The note written (or to be written), relative to the notes folder.
    pub file: String,
}

/// `2026-01-05`, `2026-01-05 10:00` or `2026-01-05T10:00:00…` as a date and optional time.
fn date(s: &str) -> Option<(NaiveDate, Option<NaiveTime>)> {
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some((d, None));
    }
    let t = NaiveDateTime::parse_from_str(&s.get(..16)?.replace('T', " "), "%Y-%m-%d %H:%M").ok()?;
    Some((t.date(), Some(t.time())))
}

/// An active org timestamp `<2026-01-05 Mon 10:00 +1w>`.
fn stamp((d, t): (NaiveDate, Option<NaiveTime>), rep: &str) -> String {
    let t = t.map_or(String::new(), |t| t.format(" %H:%M").to_string());
    format!("<{}{t}{}{rep}>", d.format("%Y-%m-%d %a"), if rep.is_empty() { "" } else { " " })
}

/// todo.txt `rec:1w` (from completion, `.+1w`) or `rec:+1w` (strict, `+1w`); business days (`b`) don't map.
fn todotxt_rec(s: &str) -> Option<String> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\+?)(\d+)([dwmy])$").unwrap());
    let c = R.captures(s)?;
    Some(format!("{}{}{}", if c[1].is_empty() { ".+" } else { "+" }, &c[2], &c[3]))
}

/// Todoist `every day`, `every 2 weeks`, `weekly`… as a `+1d` repeater.
fn todoist_rec(s: &str) -> Option<String> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:every\s+(?:(\d+)\s+)?(day|week|month|year)s?|(dai|week|month|year)ly)$").unwrap());
    let c = R.captures(s.trim())?;
    let unit = c.get(2).or(c.get(3)).unwrap().as_str().to_ascii_lowercase();
    Some(format!("+{}{}", c.get(1).map_or("1", |m| m.as_str()), if unit == "dai" { 'd' } else { unit.as_bytes()[0] as char }))
}

/// Todoist `every friday` / `every fri`: the next such day on or after TODAY.
fn todoist_weekly(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let w = s.trim().to_ascii_lowercase();
    let w = w.strip_prefix("every")?.trim_start();
    const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
    let i = DAYS.iter().position(|d| w.len() >= 3 && d.starts_with(w))? as i64;
    Some(today + chrono::Duration::days((i - today.weekday().num_days_from_monday() as i64).rem_euclid(7)))
}

/// A Todoist DATE column as a stamp: ISO, `every 2 weeks`, `every monday`, else what the date prompts read
/// (`tomorrow`, `mon`, `next fri 9am`…, but no repeater or warning cookie of its own).
fn todoist_due(due: &str, today: NaiveDate) -> Option<String> {
    if due.is_empty() {
        return None;
    }
    if let Some(d) = date(due) {
        return Some(stamp(d, ""));
    }
    if let Some(r) = todoist_rec(due) {
        return Some(stamp((today, None), &r));
    }
    if let Some(d) = todoist_weekly(due, today) {
        return Some(stamp((d, None), "+1w"));
    }
    // A yearless date is this year's, even when past (an export lists what it already has), not rolled forward.
    let lower = due.to_lowercase();
    let w: Vec<&str> = lower.split_whitespace().collect();
    let md = match crate::org::month_day(&w) {
        Some((m, d, None, n)) => Some((m, d, n)),
        _ => w.first().and_then(|f| f.split_once('-')).and_then(|(m, d)| Some((m.parse().ok()?, d.parse().ok()?, 1))).filter(|_| w[0].len() <= 5),
    };
    let year_fixed;
    let due = match md {
        Some((m, d, n)) => {
            NaiveDate::from_ymd_opt(today.year(), m, d)?;
            year_fixed = format!("{}-{m:02}-{d:02} {}", today.year(), w[n..].join(" "));
            year_fixed.as_str()
        }
        None => due,
    };
    match crate::org::read_date(due, today)? {
        (d, t, None, None) => Some(stamp((d, t.and_then(|t| NaiveTime::parse_from_str(t.get(..5)?, "%H:%M").ok())), "")),
        _ => None,
    }
}

fn parse_todotxt(text: &str, s: &mut Summary) -> Vec<Task> {
    let mut out = vec![];
    for line in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        let mut t = Task { level: 1, todo: Some(true), ..Default::default() };
        let mut i = 0;
        let at = |i: usize| w.get(i).copied().unwrap_or("");
        let pri = |x: &str| (x.len() == 3 && x.starts_with('(') && x.ends_with(')') && x.as_bytes()[1].is_ascii_uppercase()).then(|| x.as_bytes()[1] as char);
        if at(0) == "x" {
            t.todo = Some(false);
            i = 1;
            if let Some((d, None)) = date(at(i)) {
                t.closed = Some(d);
                i += 1;
            }
        }
        if let Some(p) = pri(at(i)) {
            t.pri = Some(p);
            i += 1;
        }
        if let Some((d, None)) = date(at(i)) {
            t.created = Some(d);
            i += 1;
        }
        let (mut title, mut due, mut thr, mut rec) = (vec![], None, None, None);
        for &x in &w[i.min(w.len())..] {
            match x.split_once(':') {
                Some(("due", v)) if !v.is_empty() => due = Some(v),
                Some(("t", v)) if !v.is_empty() => thr = Some(v),
                Some(("rec", v)) if !v.is_empty() => rec = Some(v),
                Some(("pri", v)) if v.len() == 1 && v.as_bytes()[0].is_ascii_uppercase() => t.pri = t.pri.or(v.chars().next()),
                _ if x.len() > 1 && (x.starts_with('+') || x.starts_with('@')) => t.tags.extend(crate::highlights::org_tags(x)),
                _ => title.push(x),
            }
        }
        t.title = title.join(" ");
        let rep = rec.and_then(todotxt_rec);
        let (due_d, thr_d) = (due.and_then(date), thr.and_then(date));
        let on_due = due_d.is_some();
        let r = |on: bool| if on { rep.as_deref().unwrap_or("") } else { "" };
        t.deadline = due_d.map(|d| stamp(d, r(true)));
        t.scheduled = thr_d.map(|d| stamp(d, r(!on_due)));
        for (k, v, ok) in [("Due", due, on_due), ("Threshold", thr, thr_d.is_some()), ("Repeat", rec, rep.is_some() && (on_due || thr_d.is_some()))] {
            if let (Some(v), false) = (v, ok) {
                t.body.push(format!("{k}: {v}"));
            }
        }
        push(&mut out, t, s);
    }
    out
}

fn parse_todoist(rows: &[Vec<String>], today: NaiveDate, s: &mut Summary) -> Vec<Task> {
    let head = &rows[0];
    let col = |n: &str| head.iter().position(|h| h.trim().eq_ignore_ascii_case(n));
    let (ty, content, desc, pri, indent, date_c, dl) = (col("TYPE"), col("CONTENT"), col("DESCRIPTION"), col("PRIORITY"), col("INDENT"), col("DATE"), col("DEADLINE"));
    let mut out: Vec<Task> = vec![];
    let mut section = 0;
    for r in &rows[1..] {
        let get = |c: Option<usize>| c.and_then(|c| r.get(c)).map_or("", |v| v.trim());
        let (kind, text) = (get(ty), get(content));
        match kind {
            "meta" => continue,
            "" if text.is_empty() => continue,
            "section" if !text.is_empty() => {
                section = 1;
                push(&mut out, Task { level: 1, title: text.into(), ..Default::default() }, s);
            }
            "note" if !text.is_empty() && out.last().is_some_and(|t| t.todo.is_some()) => {
                out.last_mut().unwrap().body.extend(text.lines().map(str::to_string));
            }
            "task" if !text.is_empty() => {
                let indent: usize = get(indent).parse().unwrap_or(1).max(1);
                let plain = text.starts_with("* ");
                let mut t = Task { level: section + indent, todo: (!plain).then_some(true), ..Default::default() };
                let mut title = vec![];
                for x in text.trim_start_matches("* ").split_whitespace() {
                    if x.len() > 1 && x.starts_with('@') { t.tags.extend(crate::highlights::org_tags(x)) } else { title.push(x) }
                }
                t.title = title.join(" ");
                t.pri = match get(pri) { "1" => Some('A'), "2" => Some('B'), "3" => Some('C'), _ => None };
                let (due, dead) = (get(date_c), get(dl));
                let dead_d = date(dead);
                let due_s = todoist_due(due, today);
                if dead_d.is_some() { t.scheduled = due_s.clone() } else { t.deadline = due_s.clone() }
                if let Some(d) = dead_d {
                    t.deadline = Some(stamp(d, ""));
                }
                if !due.is_empty() && due_s.is_none() {
                    t.body.push(format!("Due: {due}"));
                }
                if !dead.is_empty() && dead_d.is_none() {
                    t.body.push(format!("Deadline: {dead}"));
                }
                t.body.extend(get(desc).lines().filter(|l| !l.trim().is_empty()).map(str::to_string));
                push(&mut out, t, s);
            }
            _ => s.skipped += 1,
        }
    }
    out
}

/// Taskwarrior `recur` (`weekly`, `2d`, `3wks`, `2mo`, `quarterly`…) as a strict `+2d` repeater; minutes,
/// hours and `weekdays` don't map.
fn taskwarrior_rec(s: &str) -> Option<String> {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d*)\s*(d|days?|w|wks?|weeks?|mo|mos|months?|q|qtrs?|quarters?|y|yrs?|years?)$").unwrap());
    let s = s.trim().to_ascii_lowercase();
    let (n, unit) = match s.as_str() {
        "daily" | "day" => (1, 'd'),
        "weekly" | "week" => (1, 'w'),
        "biweekly" | "fortnight" => (2, 'w'),
        "monthly" | "month" => (1, 'm'),
        "bimonthly" => (2, 'm'),
        "quarterly" | "quarter" => (3, 'm'),
        "yearly" | "annual" | "year" => (1, 'y'),
        "biannual" | "biyearly" => (2, 'y'),
        _ => {
            let c = R.captures(&s)?;
            let n: u32 = if c[1].is_empty() { 1 } else { c[1].parse().ok()? };
            match c[2].as_bytes()[0] {
                b'q' => (n.checked_mul(3)?, 'm'),
                b'd' => (n, 'd'),
                b'w' => (n, 'w'),
                b'm' => (n, 'm'),
                _ => (n, 'y'),
            }
        }
    };
    (n > 0).then(|| format!("+{n}{unit}"))
}

/// A Taskwarrior export (`task export`: a JSON array, or one object per line from older versions). Its UTC
/// dates (`20260105T100000Z`) are shown in TZ; local midnight is a plain date. Deleted tasks and recurring
/// templates are skipped (each pending instance carries the `recur`), as are unknown statuses.
fn parse_taskwarrior<Tz: chrono::TimeZone>(text: &str, tz: &Tz, s: &mut Summary) -> Result<Vec<Task>, String> {
    use serde_json::Value;
    let text = text.trim_start_matches('\u{feff}').trim();
    let items: Vec<Value> = if text.starts_with('[') {
        serde_json::from_str(text).map_err(|e| format!("not a Taskwarrior JSON export: {e}"))?
    } else {
        let lines = text.lines().map(|l| l.trim().trim_end_matches(',')).filter(|l| !l.is_empty());
        lines.map(|l| serde_json::from_str(l).map_err(|e| format!("not a Taskwarrior JSON export: {e}"))).collect::<Result<_, _>>()?
    };
    let at = |v: &Value| {
        let t = chrono::NaiveDateTime::parse_from_str(v.as_str()?, "%Y%m%dT%H%M%SZ").ok()?;
        let t = tz.from_utc_datetime(&t).naive_local();
        Some((t.date(), Some(t.time()).filter(|t| *t != NaiveTime::MIN)))
    };
    let mut out = vec![];
    for v in &items {
        let todo = match v["status"].as_str() {
            Some("pending" | "waiting") => true,
            Some("completed") => false,
            _ => {
                s.skipped += 1;
                continue;
            }
        };
        let mut t = Task { level: 1, todo: Some(todo), title: v["description"].as_str().unwrap_or("").trim().to_string(), ..Default::default() };
        t.pri = match v["priority"].as_str() { Some("H") => Some('A'), Some("M") => Some('B'), Some("L") => Some('C'), _ => None };
        let project = v["project"].as_str().map(|p| p.replace('.', "_"));
        for x in v["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(project.as_deref()) {
            for x in crate::highlights::org_tags(x) {
                if !t.tags.contains(&x) {
                    t.tags.push(x);
                }
            }
        }
        if !todo {
            t.closed = at(&v["end"]).map(|d| d.0);
        }
        t.created = at(&v["entry"]).map(|d| d.0);
        let recur = v["recur"].as_str();
        let rep = recur.and_then(taskwarrior_rec);
        let (due, sch) = (at(&v["due"]), at(&v["scheduled"]));
        let r = |on: bool| if on { rep.as_deref().unwrap_or("") } else { "" };
        t.deadline = due.map(|d| stamp(d, r(true)));
        t.scheduled = sch.map(|d| stamp(d, r(due.is_none())));
        if let Some((d, tm)) = at(&v["wait"]) {
            t.body.push(format!("Wait: {}{}", d.format("%Y-%m-%d %a"), tm.map_or(String::new(), |t| t.format(" %H:%M").to_string())));
        }
        if let (Some(r), false) = (recur, rep.is_some() && (due.is_some() || sch.is_some())) {
            t.body.push(format!("Repeat: {r}"));
        }
        let notes = v["annotations"].as_array().into_iter().flatten().filter_map(|a| a["description"].as_str());
        t.body.extend(notes.flat_map(str::lines).filter(|l| !l.trim().is_empty()).map(str::to_string));
        push(&mut out, t, s);
    }
    Ok(out)
}

/// Count T into S and keep it, unless its title is empty.
fn push(out: &mut Vec<Task>, t: Task, s: &mut Summary) {
    if t.title.is_empty() {
        s.skipped += 1;
        return;
    }
    if t.todo.is_some() {
        s.tasks += 1;
        s.done += (t.todo == Some(false)) as usize;
        s.dated += (t.deadline.is_some() || t.scheduled.is_some()) as usize;
        s.priorities += t.pri.is_some() as usize;
    }
    out.push(t);
}

fn render(t: &Task, todo: &str, done: &str) -> String {
    let kw = match t.todo { Some(true) => format!("{todo} "), Some(false) => format!("{done} "), None => String::new() };
    let pri = t.pri.map_or(String::new(), |p| format!("[#{p}] "));
    let tags = if t.tags.is_empty() { String::new() } else { format!(" :{}:", t.tags.join(":")) };
    let mut s = format!("{} {kw}{pri}{}{tags}\n", "*".repeat(t.level), t.title);
    let plan: Vec<String> = [t.closed.map(|d| format!("CLOSED: [{}]", d.format("%Y-%m-%d %a"))), t.deadline.as_ref().map(|d| format!("DEADLINE: {d}")), t.scheduled.as_ref().map(|d| format!("SCHEDULED: {d}"))].into_iter().flatten().collect();
    if !plan.is_empty() {
        s += &format!("{}\n", plan.join(" "));
    }
    if let Some(c) = t.created {
        s += &format!(":PROPERTIES:\n:CREATED: [{}]\n:END:\n", c.format("%Y-%m-%d %a"));
    }
    for l in &t.body {
        // a body line starting with `*` would be read as a heading
        s += &format!("{}{l}\n", if l.starts_with('*') { " " } else { "" });
    }
    s
}

/// Import the todo.txt, Todoist CSV or Taskwarrior JSON file SRC into NOTES/imported/<name>.org, headings using the first of
/// TODO/DONE keywords; TODAY anchors Todoist `every …` dates. DRY only reports. The caller holds the note-write lock.
pub fn import(src: &Path, notes: &Path, todo: &[String], done: &[String], today: NaiveDate, dry: bool) -> Result<Summary, String> {
    if !src.is_absolute() || !src.is_file() {
        return Err(format!("{} must be an absolute path to a file", src.display()));
    }
    if std::fs::metadata(src).map_err(|e| e.to_string())?.len() > 50 << 20 {
        return Err(format!("{} is larger than 50 MB", src.display()));
    }
    let text = std::fs::read_to_string(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let rows = crate::ledger::csv_rows(text.lines().next().unwrap_or(""), ',');
    let todoist = rows.first().is_some_and(|h| ["TYPE", "CONTENT"].iter().all(|n| h.iter().any(|c| c.trim().eq_ignore_ascii_case(n))));
    let json = text.trim_start_matches('\u{feff}').trim_start().starts_with(['[', '{']);
    let mut s = Summary { format: if json { "Taskwarrior JSON" } else if todoist { "Todoist CSV" } else { "todo.txt" }.into(), ..Default::default() };
    let tasks = if json {
        parse_taskwarrior(&text, &chrono::Local, &mut s)?
    } else if todoist {
        parse_todoist(&crate::ledger::csv_rows(&text, ','), today, &mut s)
    } else {
        parse_todotxt(&text, &mut s)
    };
    let stem = src.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let slug = Some(crate::notes::slug(&stem)).filter(|s| !s.is_empty()).unwrap_or_else(|| "tasks".into());
    let dir = notes.join("imported");
    let path = (1..).map(|n| dir.join(if n == 1 { format!("{slug}.org") } else { format!("{slug}-{n}.org") })).find(|p| !p.exists()).unwrap();
    s.file = path.strip_prefix(notes).unwrap().to_string_lossy().into_owned();
    if dry || s.tasks == 0 {
        return Ok(s);
    }
    let (todo, done) = (todo.first().map_or("TODO", String::as_str), done.first().map_or("DONE", String::as_str));
    let body: String = tasks.iter().map(|t| render(t, todo, done)).collect();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(format!("#+title: {stem}\n\n{body}").as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODOTXT: &str = "\u{feff}(A) 2026-01-01 Call mom +Family @phone due:2026-01-05 rec:+1w\r\n\
x 2026-01-03 2026-01-01 File taxes +Money pri:B\n\
\n\
Water plants @home t:2026-02-01 rec:2d\n\
Read book due:someday rec:1b http://x.y/z\n\
+onlytag\n";

    const TODOIST: &str = "\u{feff}TYPE,CONTENT,DESCRIPTION,PRIORITY,INDENT,AUTHOR,RESPONSIBLE,DATE,DATE_LANG,TIMEZONE,DEADLINE\n\
meta,view_style=list,,,,,,,,,\n\
task,Plan trip @travel @Big-Ideas,\"Line one\nline two\",1,1,me,,2026-03-01,en,UTC,\n\
task,Book hotel,,4,2,me,,every 2 weeks,en,UTC,2026-03-10\n\
,,,,,,,,,,\n\
note,Remember passport,,,,,,,,,\n\
section,Later,,,,,,,,,\n\
task,* Ideas,,4,1,me,,,en,UTC,\n\
task,Write post,,2,2,me,,every monday,en,UTC,\n\
project,Odd,,,,,,,,,\n";

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("margin-ti-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(dir: &Path, file: &str, text: &str, dry: bool) -> (Summary, String) {
        let src = dir.join(file);
        std::fs::write(&src, text).unwrap();
        let kw = |k: &str| vec![k.to_string()];
        let s = import(&src, &dir.join("notes"), &kw("NEXT"), &kw("FIN"), NaiveDate::from_ymd_opt(2026, 1, 10).unwrap(), dry).unwrap();
        let out = std::fs::read_to_string(dir.join("notes").join(&s.file)).unwrap_or_default();
        assert_eq!(std::fs::read_to_string(&src).unwrap(), text, "source untouched");
        (s, out)
    }

    #[test]
    fn todotxt_maps_priority_dates_tags_and_repeaters() {
        let d = tmp("txt");
        let (s, out) = run(&d, "todo.txt", TODOTXT, false);
        assert_eq!((s.format.as_str(), s.tasks, s.done, s.dated, s.priorities, s.skipped), ("todo.txt", 4, 1, 2, 2, 1));
        assert_eq!(s.file, "imported/todo.org");
        assert_eq!(
            out,
            "#+title: todo\n\n\
* NEXT [#A] Call mom :Family:@phone:\nDEADLINE: <2026-01-05 Mon +1w>\n:PROPERTIES:\n:CREATED: [2026-01-01 Thu]\n:END:\n\
* FIN [#B] File taxes :Money:\nCLOSED: [2026-01-03 Sat]\n:PROPERTIES:\n:CREATED: [2026-01-01 Thu]\n:END:\n\
* NEXT Water plants :@home:\nSCHEDULED: <2026-02-01 Sun .+2d>\n\
* NEXT Read book http://x.y/z\nDue: someday\nRepeat: 1b\n"
        );
        // the app reads it back: keywords, priority, tags, planning
        let kw = crate::org::Kw { todo: vec!["NEXT".into()], done: vec!["FIN".into()] };
        let h = crate::org::parse(Path::new("/n/todo.org"), &out, &kw).headlines;
        assert_eq!(h.iter().map(|h| h.keyword.as_deref().unwrap_or("")).collect::<Vec<_>>(), ["NEXT", "FIN", "NEXT", "NEXT"]);
        assert_eq!((h[0].priority.as_deref(), h[0].tags.clone(), h[0].deadline.is_some(), h[1].closed.is_some(), h[2].scheduled.is_some()), (Some("A"), vec!["Family".to_string(), "@phone".into()], true, true, true));
    }

    #[test]
    fn todoist_nests_sections_and_indents_and_keeps_notes() {
        let d = tmp("csv");
        let (s, out) = run(&d, "My Project.csv", TODOIST, false);
        assert_eq!((s.format.as_str(), s.tasks, s.done, s.dated, s.priorities, s.skipped), ("Todoist CSV", 3, 0, 3, 2, 1));
        assert_eq!(s.file, "imported/my_project.org");
        assert_eq!(
            out,
            "#+title: My Project\n\n\
* NEXT [#A] Plan trip :@travel:@BigIdeas:\nDEADLINE: <2026-03-01 Sun>\nLine one\nline two\n\
** NEXT Book hotel\nDEADLINE: <2026-03-10 Tue> SCHEDULED: <2026-01-10 Sat +2w>\nRemember passport\n\
* Later\n\
** Ideas\n\
*** NEXT [#B] Write post\nDEADLINE: <2026-01-12 Mon +1w>\n"
        );
    }

    const TASKWARRIOR: &str = r#"[
{"uuid":"a","status":"pending","description":"Call mom","priority":"H","project":"Home.Family","tags":["phone","Big-Ideas"],"entry":"20260101T090000Z","due":"20260105T100000Z","annotations":[{"entry":"20260102T090000Z","description":"*urgent* ask about dinner"}]},
{"uuid":"b","status":"completed","description":"File taxes","priority":"L","entry":"20260101T000000Z","end":"20260103T230000Z"},
{"uuid":"c","status":"deleted","description":"Old thing"},
{"uuid":"d","status":"recurring","description":"Water plants","recur":"weekly","due":"20260106T230000Z"},
{"uuid":"e","status":"pending","parent":"d","description":"Water plants","recur":"weekly","due":"20260106T230000Z","wait":"20260105T230000Z"},
{"uuid":"f","status":"waiting","description":"Renew passport","recur":"weekdays","scheduled":"20260201T230000Z"},
{"uuid":"g","status":"pending","description":"  "},
{"uuid":"h","status":"pending","description":"Stretch","recur":"2d"}
]"#;

    #[test]
    fn taskwarrior_maps_status_dates_tags_and_recurrence() {
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let mut s = Summary::default();
        let tasks = parse_taskwarrior(TASKWARRIOR, &tz, &mut s).unwrap();
        assert_eq!((s.tasks, s.done, s.dated, s.priorities, s.skipped), (5, 1, 3, 2, 3));
        let out: String = tasks.iter().map(|t| render(t, "NEXT", "FIN")).collect();
        assert_eq!(
            out,
            "* NEXT [#A] Call mom :phone:BigIdeas:Home_Family:\nDEADLINE: <2026-01-05 Mon 11:00>\n:PROPERTIES:\n:CREATED: [2026-01-01 Thu]\n:END:\n *urgent* ask about dinner\n\
* FIN [#C] File taxes\nCLOSED: [2026-01-04 Sun]\n:PROPERTIES:\n:CREATED: [2026-01-01 Thu]\n:END:\n\
* NEXT Water plants\nDEADLINE: <2026-01-07 Wed +1w>\nWait: 2026-01-06 Tue\n\
* NEXT Renew passport\nSCHEDULED: <2026-02-02 Mon>\nRepeat: weekdays\n\
* NEXT Stretch\nRepeat: 2d\n"
        );
        let kw = crate::org::Kw { todo: vec!["NEXT".into()], done: vec!["FIN".into()] };
        let h = crate::org::parse(Path::new("/n/tw.org"), &out, &kw).headlines;
        assert_eq!(h.iter().map(|h| h.keyword.as_deref().unwrap_or("")).collect::<Vec<_>>(), ["NEXT", "FIN", "NEXT", "NEXT", "NEXT"]);
        assert_eq!((h[0].priority.as_deref(), h[0].deadline.is_some(), h[1].closed.is_some(), h[3].scheduled.is_some()), (Some("A"), true, true, true));
        for (r, want) in [("daily", Some("+1d")), ("biweekly", Some("+2w")), ("quarterly", Some("+3m")), ("3wks", Some("+3w")), ("2mo", Some("+2m")), ("1y", Some("+1y")), ("2q", Some("+6m")), ("5min", None), ("1m", None), ("0d", None)] {
            assert_eq!(taskwarrior_rec(r).as_deref(), want, "{r}");
        }
    }

    #[test]
    fn taskwarrior_json_lines_import_and_bad_json() {
        let d = tmp("tw");
        let lines = "{\"status\":\"pending\",\"description\":\"One\"},\n{\"status\":\"completed\",\"description\":\"Two\"}\n";
        let (s, out) = run(&d, "export.json", lines, false);
        assert_eq!((s.format.as_str(), s.tasks, s.done, s.file.as_str()), ("Taskwarrior JSON", 2, 1, "imported/export.org"));
        assert_eq!(out, "#+title: export\n\n* NEXT One\n* FIN Two\n");
        let src = d.join("bad.json");
        std::fs::write(&src, "[{\"status\":").unwrap();
        assert!(import(&src, &d.join("notes"), &[], &[], NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), false).unwrap_err().contains("Taskwarrior"));
        assert!(!d.join("notes/imported/bad.org").exists());
    }

    #[test]
    fn todoist_due_strings() {
        let fri = NaiveDate::from_ymd_opt(2026, 1, 9).unwrap();
        let due = |s: &str| todoist_due(s, fri);
        assert_eq!(due("every friday").as_deref(), Some("<2026-01-09 Fri +1w>"), "today when it is that day");
        assert_eq!(due("Every Mon").as_deref(), Some("<2026-01-12 Mon +1w>"));
        assert_eq!(due("tomorrow").as_deref(), Some("<2026-01-10 Sat>"));
        assert_eq!(due("mon 9am").as_deref(), Some("<2026-01-12 Mon 09:00>"));
        assert_eq!(due("monthly").as_deref(), Some("<2026-01-09 Fri +1m>"), "a repeater, not a Monday");
        assert_eq!(due("Jan 5").as_deref(), Some("<2026-01-05 Mon>"), "past stays this year");
        assert_eq!(due("5 Jan 9am").as_deref(), Some("<2026-01-05 Mon 09:00>"));
        assert_eq!(due("Dec 30").as_deref(), Some("<2026-12-30 Wed>"));
        assert_eq!(due("01-05").as_deref(), Some("<2026-01-05 Mon>"));
        assert_eq!(due("Jan 5 2027").as_deref(), Some("<2027-01-05 Tue>"));
        for s in ["Feb 30", "", "every weekday", "every 3rd", "every last day", "someday", "mon +1w"] {
            assert_eq!(due(s), None, "{s}");
        }
    }

    #[test]
    fn dry_run_writes_nothing_and_reimport_never_overwrites() {
        let d = tmp("dry");
        let (s, out) = run(&d, "todo.txt", TODOTXT, true);
        assert_eq!((s.tasks, s.file.as_str(), out.as_str()), (4, "imported/todo.org", ""));
        assert!(!d.join("notes/imported").exists());
        run(&d, "todo.txt", TODOTXT, false);
        let (s, out) = run(&d, "todo.txt", TODOTXT, false);
        assert_eq!(s.file, "imported/todo-2.org");
        assert!(out.starts_with("#+title: todo\n"));
        let (s, _) = run(&d, "empty.txt", "\n\n", false);
        assert_eq!(s.tasks, 0);
        assert!(!d.join("notes/imported/empty.org").exists());
    }

    #[test]
    fn rejects_relative_or_missing_paths() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert!(import(Path::new("todo.txt"), Path::new("/n"), &[], &[], today, true).is_err());
        assert!(import(Path::new("/nonexistent/todo.txt"), Path::new("/n"), &[], &[], today, true).is_err());
    }
}
