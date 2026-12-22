// todo.txt / Todoist CSV task import (#1677): every task becomes an org heading in a new note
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
    /// `todo.txt` or `Todoist CSV`.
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

/// Import the todo.txt or Todoist CSV file SRC into NOTES/imported/<name>.org, headings using the first of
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
    let mut s = Summary { format: if todoist { "Todoist CSV" } else { "todo.txt" }.into(), ..Default::default() };
    let tasks = if todoist { parse_todoist(&crate::ledger::csv_rows(&text, ','), today, &mut s) } else { parse_todotxt(&text, &mut s) };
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

    #[test]
    fn todoist_due_strings() {
        let fri = NaiveDate::from_ymd_opt(2026, 1, 9).unwrap();
        let due = |s: &str| todoist_due(s, fri);
        assert_eq!(due("every friday").as_deref(), Some("<2026-01-09 Fri +1w>"), "today when it is that day");
        assert_eq!(due("Every Mon").as_deref(), Some("<2026-01-12 Mon +1w>"));
        assert_eq!(due("tomorrow").as_deref(), Some("<2026-01-10 Sat>"));
        assert_eq!(due("mon 9am").as_deref(), Some("<2026-01-12 Mon 09:00>"));
        assert_eq!(due("monthly").as_deref(), Some("<2026-01-09 Fri +1m>"), "a repeater, not a Monday");
        for s in ["", "every weekday", "every 3rd", "every last day", "someday", "mon +1w"] {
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
