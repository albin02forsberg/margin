// Line-based org parser covering what the agenda and zettel index need:
// headlines, TODO keywords, priority, tags, planning lines, property
// drawers, active timestamps and id:/file: links. Plus the text transforms
// (TODO cycling with repeaters, SCHEDULED/DEADLINE) shared by editor and agenda.

use chrono::{Datelike, Duration, Months, NaiveDate, NaiveDateTime, Weekday};
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Instant, SystemTime};

static TS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<(\d{4}-\d{2}-\d{2})(?:\s+[^\s>\d+\-.][^\s>\d]*)?(?:\s+(\d{1,2}:\d{2})(?:-(\d{1,2}:\d{2}))?)?(?:\s+(\.\+|\+\+|\+)(\d+)([hdwmy])(?:/(\d+)([hdwmy]))?)?(?:\s+--?(\d+)([dwmy]))?[^>]*>").unwrap()
});
/// A repeater cookie as typed after a date: `+1w`, `++1m`, `.+2d/3d`.
pub static REPEATER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\.\+|\+\+|\+)(\d+)([hdwmy])(?:/\d+[hdwmy])?$").unwrap());
/// A warning cookie as typed after a date: `-3d`, `-1w`.
static WARN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-\d+[dwmy]$").unwrap());
static ALIAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)"|(\S+)"#).unwrap());
static TS_HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<\d{4}-\d{2}-\d{2}(?:\s+[^\s>\d+\-.][^\s>\d]*)?").unwrap());
pub(crate) static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[(id|file):([^\]]+)\](?:\[([^\]]*)\])?\]").unwrap());
pub(crate) static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+(:[^\s]+:)\s*$").unwrap());
static STATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*- State "([^"]+)"\s+from .*?\[(\d{4}-\d{2}-\d{2})"#).unwrap());
/// A `- Rescheduled from "…"` line (see log_reschedule).
static RESCHEDULED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*- Rescheduled from ""#).unwrap());
/// The `from` stamp (date 1) and `on` date (2) of a `- Rescheduled from` line.
static RESCHED_PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^- Rescheduled from "\[((\d{4}-\d{2}-\d{2})[^\]]*)\]" on \[(\d{4}-\d{2}-\d{2})"#).unwrap());
static CLOSED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"CLOSED:\s*\[(\d{4}-\d{2}-\d{2})(?:\s+[^\s\]\d]+)?(?:\s+(\d{1,2}:\d{2}))?[^\]]*\]\s*").unwrap());
/// An entry in a `:BLOCKER:` value: `[[id:x][desc]]` (id 1, desc 2) or a bare `x` (3).
static BLOCKER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[id:([^\]]+)\](?:\[([^\]]*)\])?\]|(\S+)").unwrap());
/// The id of a BLOCKER match.
fn blocker_id<'a>(b: &regex::Captures<'a>) -> &'a str {
    b.get(1).or(b.get(3)).unwrap().as_str()
}
static PROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*:([^:\s]+):\s*(.*?)\s*$").unwrap());
static EFFORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:(\d{1,5}):(\d{2})|(?:(\d{1,5})\s*h)?\s*(?:(\d+)\s*m(?:in)?)?)$").unwrap());

/// An `:EFFORT:` value in minutes: `1:30`, `2h`, `45min`, `1h 30m`, or plain minutes `45`.
pub fn parse_effort(s: &str) -> Option<u32> {
    let s = s.trim().to_lowercase();
    if let Ok(m) = s.parse() {
        return Some(m);
    }
    let c = EFFORT.captures(&s).filter(|_| !s.is_empty())?;
    let n = |i: usize| c.get(i).map_or(Some(0), |m| m.as_str().parse::<u32>().ok());
    Some(n(1)? * 60 + n(2)? + n(3)? * 60 + n(4)?)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Kw {
    pub todo: Vec<String>,
    pub done: Vec<String>,
}

impl Kw {
    fn is_kw(&self, w: &str) -> bool {
        self.todo.iter().chain(&self.done).any(|k| k == w)
    }
    pub fn is_done(&self, w: &str) -> bool {
        self.done.iter().any(|k| k == w)
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Ts {
    pub date: NaiveDate,
    pub time: Option<String>,
    /// (kind "+", "++" or ".+", n, unit)
    pub repeater: Option<(String, u32, char)>,
    /// Habit max of `.+2d/3d`: (3, 'd').
    pub max: Option<(u32, char)>,
    /// Deadline warning cookie of `<... -3d>` (or `--3d`): (3, 'd').
    pub warn: Option<(u32, char)>,
    /// End of a time range `<... 10:00-11:00>`, or the time of a range's second timestamp.
    pub end_time: Option<String>,
    /// Last day of a date range `<a>--<b>`.
    pub end: Option<NaiveDate>,
}

impl Ts {
    /// The time as the agenda shows it: "10:00", or "10:00-11:00" for a time range.
    pub fn span(&self) -> Option<String> {
        let t = self.time.clone()?;
        Some(match self.end_time.as_ref().filter(|_| self.end.is_none()) {
            Some(e) => format!("{t}-{e}"),
            None => t,
        })
    }
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Headline {
    pub line: usize,
    pub level: usize,
    pub keyword: Option<String>,
    pub priority: Option<String>,
    pub title: String,
    pub tags: Vec<String>,
    /// Tags from `#+FILETAGS:` and ancestor headings, minus its own.
    pub inherited: Vec<String>,
    pub scheduled: Option<Ts>,
    pub deadline: Option<Ts>,
    pub timestamps: Vec<Ts>,
    pub id: Option<String>,
    pub category: String,
    /// `:STYLE: habit`
    pub habit: bool,
    /// Dates of `- State "DONE" from ...` log entries (any done keyword).
    pub done_log: Vec<NaiveDate>,
    /// Number of `- Rescheduled from "…"` log entries (own body only, not children's).
    pub pushed: u32,
    /// `CLOSED: [date time]` on the planning line (midnight without a time).
    pub closed: Option<NaiveDateTime>,
    /// `:EFFORT:` in minutes.
    pub effort: Option<u32>,
    /// `:ORDERED: t`: a child task is blocked while an earlier sibling task is open.
    pub ordered: bool,
    /// IDs in `:BLOCKER:` (org-depend): blocked while any of them is an open task.
    pub blockers: Vec<String>,
    /// Raw `:TARGET:` (a goal's `YYYY-MM-DD` target date, see goals).
    pub target: Option<String>,
    /// Raw `:START:` (a goal's `YYYY-MM-DD` start date, see goal_status).
    pub start: Option<String>,
    /// Raw `:BIRTHDAY:` of a person's heading (see birthdays).
    pub birthday: Option<String>,
    /// Raw `:ANNIVERSARY:` of a person's heading (see birthdays).
    pub anniversary: Option<String>,
}

impl Headline {
    /// In a subtree tagged `:ARCHIVE:` (archived in place), which org's agenda skips.
    pub fn archived(&self) -> bool {
        self.tags.iter().chain(&self.inherited).any(|t| t == "ARCHIVE")
    }

    /// Parked as someday/maybe (#833): see someday.
    pub fn someday(&self) -> bool {
        someday(&self.tags, &self.inherited)
    }
}

/// One `#+TAGS:` group line, `{ G : a b }` or `[ G : a b ]` (a brace list without a colon is an exclusive set: none).
fn tag_group(v: &str) -> Option<(String, Vec<String>)> {
    let v = v.trim();
    let inner = v.strip_prefix('{').and_then(|r| r.strip_suffix('}')).or_else(|| v.strip_prefix('[').and_then(|r| r.strip_suffix(']')))?;
    let w: Vec<String> = inner.split_whitespace().map(|t| t.split('(').next().unwrap_or("").to_lowercase()).collect();
    (w.get(1).is_some_and(|t| t == ":")).then(|| (w[0].clone(), w[2..].iter().filter(|t| !t.is_empty()).cloned().collect()))
}

/// Does `tags` contain `name` or, via the file's groups, a member of it (nested groups, cycle-safe)?
fn has_tag<'a>(groups: &[(String, Vec<String>)], tags: impl Iterator<Item = &'a String> + Clone, name: &str, seen: &mut Vec<String>) -> bool {
    if tags.clone().any(|t| t.to_lowercase() == name) { return true }
    if seen.iter().any(|s| s == name) { return false }
    seen.push(name.to_string());
    groups.iter().filter(|(g, _)| g == name).flat_map(|(_, m)| m).any(|m| has_tag(groups, tags.clone(), m, seen))
}

/// Tagged `:someday:` (any case), own or inherited from an ancestor or `#+filetags`: hidden from the Today, Tasks,
/// stuck-projects and inbox views (not from org::agenda, so reminders still fire), found with `tag:someday`.
pub fn someday(tags: &[String], inherited: &[String]) -> bool {
    tags.iter().chain(inherited).any(|t| t.eq_ignore_ascii_case("someday"))
}

#[derive(Serialize, Clone, Debug)]
pub struct Link {
    /// An ID, or for `file:` links (FILE set) the raw path.
    pub target: String,
    pub file: bool,
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct OrgFile {
    pub path: PathBuf,
    pub title: String,
    pub category: String,
    pub id: Option<String>,
    pub headlines: Vec<Headline>,
    pub links: Vec<Link>,
    /// `:ROAM_ALIASES:` of the file ("quoted names" may contain spaces).
    pub aliases: Vec<String>,
    /// `#+FILETAGS:` of the file.
    pub tags: Vec<String>,
    /// `#+TAGS: { Group : a b }` groups (lowercase): `tag:group` also matches the members.
    pub tag_groups: Vec<(String, Vec<String>)>,
    /// The text it was parsed from, so searches needn't re-read the file.
    pub text: String,
    /// Modification time when `scan` read it (None for parses made elsewhere).
    pub mtime: Option<SystemTime>,
    /// Raw file-level `:BIRTHDAY:` (a person's note, see birthdays).
    pub birthday: Option<String>,
    /// Raw file-level `:ANNIVERSARY:` (see birthdays).
    pub anniversary: Option<String>,
}

fn parse_ts(c: &regex::Captures) -> Option<Ts> {
    Some(Ts {
        date: c[1].parse().ok()?,
        time: c.get(2).map(|m| m.as_str().to_string()),
        end_time: c.get(3).map(|m| m.as_str().to_string()),
        repeater: c.get(4).map(|k| (k.as_str().to_string(), c[5].parse().unwrap_or(1), c[6].chars().next().unwrap())),
        max: c.get(7).map(|m| (m.as_str().parse().unwrap_or(1), c[8].chars().next().unwrap())),
        warn: c.get(9).map(|m| (m.as_str().parse().unwrap_or(0), c[10].chars().next().unwrap())),
        end: None,
    })
}

pub(crate) fn heading_level(line: &str) -> Option<usize> {
    let n = line.bytes().take_while(|&b| b == b'*').count();
    (n > 0 && line[n..].starts_with(' ')).then_some(n)
}

pub(crate) fn is_planning(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("SCHEDULED:") || t.starts_with("DEADLINE:") || t.starts_with("CLOSED:")
}

/// (level, keyword, priority, title, tags)
pub(crate) type HeadParts = (usize, Option<String>, Option<String>, String, Vec<String>);

/// Split a headline into its parts.
pub(crate) fn split_headline(line: &str, kw: &Kw) -> Option<HeadParts> {
    let level = heading_level(line)?;
    let mut rest = line[level..].trim();
    let mut tags = vec![];
    if let Some(c) = TAGS.captures(rest) {
        tags = c[1].split(':').filter(|t| !t.is_empty()).map(String::from).collect();
        rest = rest[..c.get(0).unwrap().start()].trim_end();
    } else if rest.starts_with(':') && rest.ends_with(':') && !rest.contains(' ') && rest.len() > 1 {
        tags = rest.split(':').filter(|t| !t.is_empty()).map(String::from).collect();
        rest = "";
    }
    let (first, after) = rest.split_once(' ').unwrap_or((rest, ""));
    let keyword = kw.is_kw(first).then(|| first.to_string());
    if keyword.is_some() {
        rest = after.trim_start();
    }
    let mut priority = None;
    if rest.len() >= 4 && rest.starts_with("[#") && rest.as_bytes()[3] == b']' {
        priority = Some(rest[2..3].to_string());
        rest = rest[4..].trim_start();
    }
    Some((level, keyword, priority, rest.to_string(), tags))
}

pub fn parse(path: &Path, text: &str, kw: &Kw) -> OrgFile {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let mut f = OrgFile { path: path.to_path_buf(), title: stem.clone(), text: text.to_string(), ..Default::default() };
    let mut file_cat = stem;
    let mut cats: Vec<(usize, String)> = vec![]; // (level, category) stack
    let mut file_tags: Vec<String> = vec![];
    let mut tag_stack: Vec<(usize, Vec<String>)> = vec![]; // (level, own + inherited tags)
    let mut cur: Option<Headline> = None;
    let mut in_drawer = false;
    for (i, &line) in lines.iter().enumerate() {
        for c in LINK.captures_iter(line) {
            f.links.push(Link { target: c[2].to_string(), file: &c[1] == "file", line: i, text: line.trim().to_string() });
        }
        if let Some((level, keyword, priority, title, tags)) = split_headline(line, kw) {
            if let Some(h) = cur.take() {
                cats.push((h.level, h.category.clone()));
                tag_stack.push((h.level, h.inherited.iter().chain(&h.tags).cloned().collect()));
                f.headlines.push(h);
            }
            in_drawer = false;
            while cats.last().is_some_and(|(l, _)| *l >= level) {
                cats.pop();
            }
            while tag_stack.last().is_some_and(|(l, _)| *l >= level) {
                tag_stack.pop();
            }
            let category = cats.last().map_or(file_cat.clone(), |(_, c)| c.clone());
            let mut inherited: Vec<String> = vec![];
            for t in tag_stack.last().map_or(&file_tags, |(_, t)| t) {
                if !tags.contains(t) && !inherited.contains(t) {
                    inherited.push(t.clone());
                }
            }
            cur = Some(Headline { line: i, level, keyword, priority, title, tags, inherited, category, ..Default::default() });
            continue;
        }
        let lower = line.trim_start().to_lowercase();
        let Some(h) = cur.as_mut() else {
            // File-level preamble.
            if lower.starts_with("#+title:") {
                f.title = line.trim_start()[8..].trim().to_string();
            } else if lower.starts_with("#+category:") {
                file_cat = line.trim_start()[11..].trim().to_string();
            } else if lower.starts_with("#+filetags:") {
                file_tags.extend(line.trim_start()[11..].split(':').map(str::trim).filter(|t| !t.is_empty()).map(String::from));
                f.tags = file_tags.clone();
            } else if lower.starts_with("#+tags:") {
                f.tag_groups.extend(tag_group(&line.trim_start()[7..]));
            } else if let Some(c) = PROP.captures(line) {
                if c[1].eq_ignore_ascii_case("ID") {
                    f.id = Some(c[2].to_string());
                } else if c[1].eq_ignore_ascii_case("CATEGORY") {
                    file_cat = c[2].to_string();
                } else if c[1].eq_ignore_ascii_case("BIRTHDAY") {
                    f.birthday = Some(c[2].to_string());
                } else if c[1].eq_ignore_ascii_case("ANNIVERSARY") {
                    f.anniversary = Some(c[2].to_string());
                } else if c[1].eq_ignore_ascii_case("ROAM_ALIASES") {
                    f.aliases = ALIAS.captures_iter(&c[2]).map(|a| a.get(1).or(a.get(2)).unwrap().as_str().to_string()).collect();
                }
            }
            continue;
        };
        if is_planning(line) && i == h.line + 1 {
            h.closed = CLOSED.captures(line).and_then(|c| {
                let t = c.get(2).map_or(Some(Default::default()), |t| chrono::NaiveTime::parse_from_str(t.as_str(), "%H:%M").ok());
                Some(c[1].parse::<NaiveDate>().ok()?.and_time(t?))
            });
            for c in TS.captures_iter(line) {
                let kw_before = &line[..c.get(0).unwrap().start()];
                if kw_before.trim_end().ends_with("SCHEDULED:") {
                    h.scheduled = parse_ts(&c);
                } else if kw_before.trim_end().ends_with("DEADLINE:") {
                    h.deadline = parse_ts(&c);
                }
            }
            continue;
        }
        if lower.trim() == ":properties:" {
            in_drawer = true;
            continue;
        }
        if in_drawer {
            if lower.trim() == ":end:" {
                in_drawer = false;
            } else if let Some(c) = PROP.captures(line) {
                if c[1].eq_ignore_ascii_case("ID") {
                    h.id = Some(c[2].to_string());
                } else if c[1].eq_ignore_ascii_case("CATEGORY") {
                    h.category = c[2].to_string();
                } else if c[1].eq_ignore_ascii_case("STYLE") {
                    h.habit = c[2].eq_ignore_ascii_case("habit");
                } else if c[1].eq_ignore_ascii_case("EFFORT") {
                    h.effort = parse_effort(&c[2]);
                } else if c[1].eq_ignore_ascii_case("ORDERED") {
                    h.ordered = !matches!(c[2].to_lowercase().as_str(), "" | "nil");
                } else if c[1].eq_ignore_ascii_case("BLOCKER") {
                    h.blockers = BLOCKER.captures_iter(&c[2]).map(|b| blocker_id(&b).to_string()).collect();
                } else if c[1].eq_ignore_ascii_case("TARGET") {
                    h.target = Some(c[2].trim().to_string());
                } else if c[1].eq_ignore_ascii_case("START") {
                    h.start = Some(c[2].trim().to_string());
                } else if c[1].eq_ignore_ascii_case("BIRTHDAY") {
                    h.birthday = Some(c[2].to_string());
                } else if c[1].eq_ignore_ascii_case("ANNIVERSARY") {
                    h.anniversary = Some(c[2].to_string());
                }
            }
            continue;
        }
        if RESCHEDULED.is_match(line) {
            h.pushed += 1;
        }
        if let Some(c) = STATE.captures(line).filter(|c| kw.is_done(&c[1])) {
            h.done_log.extend(c[2].parse::<NaiveDate>().ok());
            continue;
        }
        // `<a>--<b>` folds into one ranged timestamp.
        let mut prev = usize::MAX;
        for c in TS.captures_iter(line) {
            let m = c.get(0).unwrap();
            let Some(ts) = parse_ts(&c) else { continue };
            match h.timestamps.last_mut() {
                Some(a) if line.get(prev..m.start()) == Some("--") && a.end.is_none() && ts.date >= a.date => (a.end, a.end_time) = ((ts.date > a.date).then_some(ts.date), ts.time),
                _ => h.timestamps.push(ts),
            }
            prev = m.end();
        }
    }
    if let Some(h) = cur {
        f.headlines.push(h);
    }
    f.category = file_cat;
    f
}

// ---------------------------------------------------------------- scanning

#[derive(Default)]
pub struct Cache(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    map: HashMap<PathBuf, (SystemTime, Arc<OrgFile>)>,
    /// The latest scan: when it started, its dir and keywords, and the result.
    last: Option<(Instant, PathBuf, Kw, Vec<Arc<OrgFile>>)>,
}

impl Cache {
    pub fn clear(&self) {
        *self.0.lock().unwrap() = Inner::default();
    }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        let i = self.0.lock().unwrap();
        i.map.is_empty() && i.last.is_none()
    }
}

pub fn org_paths(dir: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "org"))
        .map(|e| e.into_path())
        .collect()
}

/// Parse every .org file under DIR, reusing cached parses whose mtime is unchanged.
/// Concurrent callers queued on the lock share a scan that started after they asked.
pub fn scan(dir: &Path, kw: &Kw, cache: &Cache) -> Vec<Arc<OrgFile>> {
    let asked = Instant::now();
    let mut inner = cache.0.lock().unwrap();
    if let Some((t, d, k, v)) = &inner.last {
        if *t >= asked && d == dir && k == kw {
            return v.clone();
        }
    }
    let started = Instant::now();
    let map = &mut inner.map;
    let mut fresh = HashMap::new();
    for p in org_paths(dir) {
        let Ok(mtime) = std::fs::metadata(&p).and_then(|m| m.modified()) else { continue };
        let f = match map.remove(&p) {
            Some((t, f)) if t == mtime => f,
            _ => {
                let mut f = parse(&p, &std::fs::read_to_string(&p).unwrap_or_default(), kw);
                f.mtime = Some(mtime);
                Arc::new(f)
            }
        };
        fresh.insert(p, (mtime, f));
    }
    *map = fresh;
    let mut v: Vec<_> = map.values().map(|(_, f)| f.clone()).collect();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    inner.last = Some((started, dir.to_path_buf(), kw.clone(), v.clone()));
    v
}

// ---------------------------------------------------------------- agenda

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub date: NaiveDate,
    pub kind: &'static str,
    pub label: String,
    pub time: Option<String>,
    pub path: PathBuf,
    pub line: usize,
    pub keyword: Option<String>,
    pub priority: Option<String>,
    pub title: String,
    pub tags: Vec<String>,
    pub inherited: Vec<String>,
    pub category: String,
    /// Set on today's agenda entry of a habit, and on its Tasks entry.
    pub habit: Option<Habit>,
    pub closed: Option<NaiveDateTime>,
    /// `:EFFORT:` in minutes.
    pub effort: Option<u32>,
    /// Times the task was rescheduled (LOGBOOK `- Rescheduled from` entries).
    pub pushed: u32,
    /// Minutes clocked on the task (timeclock::spent_on); filled in by the commands.
    pub spent: Option<u32>,
    /// Can't be done yet: an earlier sibling under `:ORDERED:` or a `:BLOCKER:` task is open (see blocked).
    pub blocked: bool,
    /// The first open task it waits on, when blocked.
    pub blocked_by: Option<Blocker>,
    /// A deadline's own warning period in days (`-3d` cookie), for reminders.
    #[serde(skip)]
    pub warn: Option<i64>,
}

/// The open task another one waits on (see blocked).
#[derive(Debug, Clone, Serialize)]
pub struct Blocker {
    pub title: String,
    pub path: PathBuf,
    pub line: usize,
}

/// Days of a deadline's `-3d`/`-1w` warning cookie.
pub fn warn_days(ts: &Ts) -> Option<i64> {
    ts.warn.map(|(n, u)| i64::from(n) * match u { 'w' => 7, 'm' => 30, 'y' => 365, _ => 1 })
}

fn item(f: &OrgFile, h: &Headline, date: NaiveDate, kind: &'static str, label: String, time: Option<String>) -> Item {
    Item {
        date,
        kind,
        label,
        time,
        path: f.path.clone(),
        line: h.line,
        keyword: h.keyword.clone(),
        priority: h.priority.clone(),
        title: h.title.clone(),
        tags: h.tags.clone(),
        inherited: h.inherited.clone(),
        category: h.category.clone(),
        habit: None,
        closed: h.closed,
        effort: h.effort,
        pushed: h.pushed,
        spent: None,
        blocked: false,
        blocked_by: None,
        warn: None,
    }
}

pub const HABIT_DAYS: i64 = 21;

/// A habit's last HABIT_DAYS days ending today, one char per day: 'x' done,
/// '-' due but not yet overdue (between min and max of `.+2d/3d`), '!' due
/// and overdue, '.' not due; STREAK counts completions in a row with none
/// late (0 when overdue now), BEST the longest such run ever. PCT: share
/// (0–100) of the window's due occurrences done on time, i.e. on-time
/// completions in it ÷ its completions plus one if overdue now.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Habit {
    pub bar: String,
    pub streak: u32,
    pub best: u32,
    pub pct: u32,
}

/// History of H if it is a habit. The due date in effect before each logged
/// completion is rebuilt from the repeater as org would have shifted it:
/// `.+` previous completion + interval; `+` SCHEDULED minus one interval per
/// later completion; `++` the first SCHEDULED - k·interval after the previous
/// completion (early completions aren't recorded, so they're assumed on time).
/// Before the first completion it is unknown, except for `+`.
pub fn habit(h: &Headline, today: NaiveDate) -> Option<Habit> {
    habit_n(h, today, HABIT_DAYS)
}

/// habit over the last DAYS days (bar length and PCT window).
pub fn habit_n(h: &Headline, today: NaiveDate, days: i64) -> Option<Habit> {
    let s = h.scheduled.as_ref().filter(|_| h.habit)?;
    let (k, n, u) = s.repeater.clone()?;
    let mut done = h.done_log.clone();
    done.sort();
    done.dedup();
    let m = done.len();
    let back = |j: usize| sub_interval(s.date, n.saturating_mul(j as u32), u);
    // Due date before done[i]; i == m is now.
    let due = |i: usize| match k.as_str() {
        _ if i == m => Some(s.date),
        "+" => Some(back(m - i)),
        _ if i == 0 => None,
        ".+" => Some(add_interval(done[i - 1], n, u)),
        _ => (0..2000).map(back).take_while(|&g| g > done[i - 1]).last(),
    };
    // Overdue after this; the due date itself without a max.
    let late = |d: NaiveDate| s.max.map_or(d, |(mn, mu)| d.checked_add_signed(add_interval(d, mn, mu) - add_interval(d, n, u)).unwrap_or(d));
    let bar = (0..days)
        .map(|i| today - Duration::days(days - 1 - i))
        .map(|d| {
            let i = done.partition_point(|&c| c < d);
            match due(i) {
                _ if done.get(i) == Some(&d) => 'x',
                Some(due) if d >= due && d <= late(due) && late(due) > due => '-',
                Some(due) if d >= due => '!',
                _ => '.',
            }
        })
        .collect();
    let on_time = |i: usize| due(i).is_none_or(|d| done[i] <= late(d));
    let overdue = today > late(s.date);
    let streak = if m == 0 || overdue { 0 } else { 1 + (1..m).rev().take_while(|&i| on_time(i)).count() as u32 };
    let best = (0..m).scan(0, |run, i| { *run = if i > 0 && on_time(i) { *run + 1 } else { 1 }; Some(*run) }).max().unwrap_or(0);
    let start = done.partition_point(|&c| c <= today - Duration::days(days));
    let ok = (start..m).filter(|&i| on_time(i)).count();
    let due_n = m - start + overdue as usize;
    let pct = (ok * 100).checked_div(due_n).unwrap_or(0) as u32;
    Some(Habit { bar, streak, best, pct })
}

/// Open habit headings with their history over the last DAYS days, worst PCT first.
pub fn habits(files: &[Arc<OrgFile>], kw: &Kw, today: NaiveDate, days: i64) -> Vec<Item> {
    let mut out: Vec<Item> = files.iter().flat_map(|f| f.headlines.iter().filter(|h| !h.archived() && h.keyword.as_deref().is_some_and(|k| !kw.is_done(k))).filter_map(move |h| {
        let hb = habit_n(h, today, days)?;
        Some(Item { habit: Some(hb), ..item(f, h, h.scheduled.as_ref().map_or(today, |t| t.date), "habit", String::new(), None) })
    })).collect();
    out.sort_by_key(|i| i.habit.as_ref().map(|h| (h.pct, h.streak)));
    out
}

pub fn add_interval(d: NaiveDate, n: u32, unit: char) -> NaiveDate {
    match unit {
        'd' => d.checked_add_signed(Duration::days(n as i64)).unwrap_or(d),
        'w' => d.checked_add_signed(Duration::weeks(n as i64)).unwrap_or(d),
        'm' => d.checked_add_months(Months::new(n)).unwrap_or(d),
        'y' => n.checked_mul(12).and_then(|m| d.checked_add_months(Months::new(m))).unwrap_or(d),
        _ => d,
    }
}

fn sub_interval(d: NaiveDate, n: u32, unit: char) -> NaiveDate {
    match unit {
        'm' => d.checked_sub_months(Months::new(n)).unwrap_or(d),
        'y' => n.checked_mul(12).and_then(|m| d.checked_sub_months(Months::new(m))).unwrap_or(d),
        _ => d.checked_sub_signed(add_interval(d, n, unit) - d).unwrap_or(d),
    }
}

/// Dates within [start, end] on which TS occurs, projecting repeaters forward.
fn occurrences(ts: &Ts, start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    let mut out = vec![];
    let mut d = ts.date;
    for _ in 0..2000 {
        if d > end {
            break;
        }
        if d >= start {
            out.push(d);
        }
        match &ts.repeater {
            Some((_, n, u)) if *n > 0 && "dwmy".contains(*u) => d = add_interval(d, *n, *u),
            _ => break,
        }
    }
    out
}

pub fn agenda(files: &[Arc<OrgFile>], kw: &Kw, start: NaiveDate, days: i64, today: NaiveDate) -> Vec<Item> {
    let end = start + Duration::days(days - 1);
    let today_in = start <= today && today <= end;
    let bl = blocked(files, kw);
    let mut out = vec![];
    for f in files {
        for h in f.headlines.iter().filter(|h| !h.archived()) {
            let done = h.keyword.as_deref().is_some_and(|k| kw.is_done(k));
            if let Some(s) = &h.scheduled {
                // A `-Nd` cookie on SCHEDULED is org's delay: hide the first occurrence until N days after its date.
                let delay = warn_days(s).unwrap_or(0).max(0);
                let overdue = !done && s.date < today && today_in && today >= s.date + Duration::days(delay);
                let hb = |d| habit(h, today).filter(|_| d == today);
                let mut ds = occurrences(s, start, end);
                // The delayed first occurrence lands on date+N (unless a repeater already hits it).
                let moved = s.date + Duration::days(delay);
                if delay > 0 && (start..=end).contains(&moved) && !ds.contains(&moved) {
                    ds.push(moved);
                }
                for d in ds {
                    if !(overdue && d == today) && !(delay > 0 && d == s.date) {
                        out.push(Item { habit: hb(d), ..item(f, h, d, "scheduled", String::new(), s.span()) });
                    }
                }
                if overdue {
                    let label = format!("Scheduled {}d ago", (today - s.date).num_days());
                    out.push(Item { habit: hb(today), ..item(f, h, today, "scheduled", label, None) });
                }
            }
            if let Some(dl) = &h.deadline {
                for d in occurrences(dl, start, end) {
                    out.push(Item { warn: warn_days(dl), ..item(f, h, d, "deadline", "Due".into(), dl.span()) });
                }
                let diff = (dl.date - today).num_days();
                // Warning period: the deadline's own `-3d` cookie, else org's default 14 days.
                let warn = warn_days(dl).unwrap_or(14);
                if !done && today_in && diff < 0 {
                    out.push(item(f, h, today, "overdue", format!("Overdue {}d", -diff), None));
                } else if !done && today_in && (1..=warn).contains(&diff) {
                    out.push(item(f, h, today, "warning", format!("Due in {diff}d"), None));
                }
            }
            for ts in &h.timestamps {
                if let Some(last) = ts.end {
                    // A date range shows on each of its days as "(i/n)", with the start time on the first.
                    let n = (last - ts.date).num_days() + 1;
                    for d in ts.date.max(start).iter_days().take_while(|&d| d <= last.min(end)) {
                        let i = (d - ts.date).num_days() + 1;
                        out.push(item(f, h, d, "timestamp", format!("({i}/{n})"), ts.time.clone().filter(|_| i == 1)));
                    }
                    continue;
                }
                for d in occurrences(ts, start, end) {
                    out.push(item(f, h, d, "timestamp", String::new(), ts.span()));
                }
            }
        }
    }
    for i in &mut out {
        i.blocked_by = bl.get(&(i.path.clone(), i.line)).cloned();
        i.blocked = i.blocked_by.is_some();
    }
    let rank = |k: &str| ["overdue", "deadline", "scheduled", "warning", "timestamp"].iter().position(|x| *x == k);
    out.sort_by(|a, b| {
        (a.date, a.time.is_none(), &a.time, rank(a.kind), &a.priority).cmp(&(b.date, b.time.is_none(), &b.time, rank(b.kind), &b.priority))
    });
    out
}

/// A `:BIRTHDAY:` value: `1984-03-12` or year-less `--03-12`, as (year, month, day); None when not a date.
pub fn parse_birthday(s: &str) -> Option<(Option<i32>, u32, u32)> {
    let s = s.trim();
    let (y, md) = match s.strip_prefix("--") {
        Some(md) => (None, md),
        None => (Some(s.get(..4)?.parse().ok()?), s.get(4..)?.strip_prefix('-')?),
    };
    let (m, d) = md.split_once('-')?;
    let (m, d) = (m.parse().ok()?, d.parse().ok()?);
    NaiveDate::from_ymd_opt(y.unwrap_or(2000), m, d)?; // 2000 is a leap year, so a year-less Feb 29 passes
    Some((y, m, d))
}

/// The birthday M-D in YEAR: Feb 29 falls on Feb 28 in other years.
pub fn birthday_on(year: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, m, d).or_else(|| NaiveDate::from_ymd_opt(year, m, d - 1)).unwrap_or_default()
}

/// Birthdays (`:BIRTHDAY:` on a heading tagged with exactly one `@name` of its own, or in a note whose `#+FILETAGS` has
/// exactly one) as read-only `birthday` items: one on each day in [START, START+DAYS) ("Turns 42", or "Birthday"
/// without a birth year), and a heads-up on TODAY (when in range) for one in the next LEAD days ("Turns 42 in 3d").
/// `:ANNIVERSARY:` works the same with "Anniversary: 5 years" (or "Anniversary").
/// TITLE is the heading's (note's) title, TAGS the `@name`. Archived headings, bad dates and duplicates are skipped.
pub fn birthdays(files: &[Arc<OrgFile>], start: NaiveDate, days: i64, today: NaiveDate, lead: i64) -> Vec<Item> {
    let end = start + Duration::days(days - 1);
    let one_person = |tags: &[String]| match tags.iter().filter(|t| t.starts_with('@') && t.len() > 1).collect::<Vec<_>>()[..] {
        [t] => Some(t.clone()),
        _ => None,
    };
    let mut seen = HashSet::new();
    let mut out = vec![];
    for f in files {
        let file = one_person(&f.tags).filter(|_| f.birthday.is_some() || f.anniversary.is_some())
            .map(|t| (Headline { title: f.title.clone(), tags: vec![t], category: f.category.clone(), ..Default::default() }, &f.birthday, &f.anniversary));
        let heads = f.headlines.iter().filter(|h| !h.archived() && (h.birthday.is_some() || h.anniversary.is_some()))
            .filter_map(|h| Some((Headline { tags: vec![one_person(&h.tags)?], ..h.clone() }, &h.birthday, &h.anniversary)));
        for (h, bday, anniv) in file.into_iter().chain(heads) {
            for (raw, ann) in [(bday, false), (anniv, true)] {
                let Some((born, m, d)) = raw.as_deref().and_then(parse_birthday) else { continue };
                if !seen.insert((h.tags[0].to_lowercase(), ann, m, d)) {
                    continue;
                }
                let what = |y: i32| match (ann, born.map(|b| y - b).filter(|&a| a > 0)) {
                    (false, Some(a)) => format!("Turns {a}"),
                    (false, None) => "Birthday".to_string(),
                    (true, Some(n)) => format!("Anniversary: {n} year{}", if n == 1 { "" } else { "s" }),
                    (true, None) => "Anniversary".to_string(),
                };
                let mk = |date, label| Item { keyword: None, priority: None, effort: None, closed: None, pushed: 0, ..item(f, &h, date, "birthday", label, None) };
                for y in start.year()..=end.year() {
                    let on = birthday_on(y, m, d);
                    if (start..=end).contains(&on) {
                        out.push(mk(on, what(y)));
                    }
                }
                let next = [today.year(), today.year() + 1].map(|y| (y, birthday_on(y, m, d))).into_iter().find(|(_, on)| *on >= today);
                if let Some((y, on)) = next.filter(|_| (start..=end).contains(&today)) {
                    let n = (on - today).num_days();
                    if (1..=lead).contains(&n) {
                        out.push(mk(today, format!("{} in {n}d", what(y))));
                    }
                }
            }
        }
    }
    out.sort_by_key(|i| i.date);
    out
}

/// (path, line) of open tasks whose SCHEDULED date (after any `-Nd` delay) is before TODAY: what the
/// agenda labels "Scheduled Nd ago". Habits and archived subtrees are left out.
pub fn overdue_scheduled(files: &[Arc<OrgFile>], kw: &Kw, today: NaiveDate) -> Vec<(PathBuf, usize)> {
    let mut out = vec![];
    for f in files {
        for h in f.headlines.iter().filter(|h| !h.archived() && !h.habit && h.keyword.as_deref().is_some_and(|k| !kw.is_done(k))) {
            if h.scheduled.as_ref().is_some_and(|s| s.date < today && today >= s.date + Duration::days(warn_days(s).unwrap_or(0).max(0))) {
                out.push((f.path.clone(), h.line));
            }
        }
    }
    out
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Stuck {
    pub path: PathBuf,
    pub line: usize,
    pub title: String,
    /// Open tasks below it.
    pub open: usize,
}

/// Stuck projects, as org's `org-stuck-projects`: open tasks with open subtasks of which none is
/// scheduled, has a deadline or carries a NEXT keyword. Only the innermost of nested stuck projects
/// is listed; plain headings, done tasks, `:ARCHIVE:` and `:someday:` subtrees never count.
pub fn stuck(files: &[Arc<OrgFile>], kw: &Kw, next: &[String]) -> Vec<Stuck> {
    let open = |h: &Headline| !h.archived() && !h.someday() && h.keyword.as_deref().is_some_and(|k| !kw.is_done(k));
    let mut out = vec![];
    for f in files {
        let hs = &f.headlines;
        // Whether each heading is a stuck project, filled bottom-up.
        let mut st = vec![false; hs.len()];
        for i in (0..hs.len()).rev() {
            if !open(&hs[i]) {
                continue;
            }
            let end = hs[i + 1..].iter().position(|h| h.level <= hs[i].level).map_or(hs.len(), |p| i + 1 + p);
            let sub = (i + 1..end).filter(|&j| open(&hs[j]));
            let n = sub.clone().count();
            let acts = sub.clone().any(|j| hs[j].scheduled.is_some() || hs[j].deadline.is_some() || next.iter().any(|k| hs[j].keyword.as_deref() == Some(k)));
            st[i] = n > 0 && !acts;
            if st[i] && !sub.clone().any(|j| st[j]) {
                out.push(Stuck { path: f.path.clone(), line: hs[i].line, title: hs[i].title.clone(), open: n });
            }
        }
    }
    out.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    out
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    OnTrack,
    AtRisk,
}

/// Whether DONE of TOTAL tasks keeps up with the share of START..TARGET elapsed by TODAY: at risk when more than
/// 10 points behind. None without a valid start before the target, or without tasks.
pub fn goal_status(start: Option<NaiveDate>, target: Option<NaiveDate>, today: NaiveDate, done: usize, total: usize) -> Option<GoalStatus> {
    let (start, target) = (start?, target?);
    if start >= target || total == 0 {
        return None;
    }
    let elapsed = ((today - start).num_days() as f64 / (target - start).num_days() as f64).clamp(0.0, 1.0);
    Some(if done as f64 / total as f64 + 0.1 < elapsed { GoalStatus::AtRisk } else { GoalStatus::OnTrack })
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Goal {
    pub path: PathBuf,
    pub line: usize,
    pub title: String,
    pub done: usize,
    pub total: usize,
    /// Rounded done/total, None without tasks.
    pub percent: Option<u32>,
    pub target: Option<NaiveDate>,
    /// Days from today to the target (negative: overdue).
    pub days_left: Option<i64>,
    /// `:TARGET:` is set but isn't a `YYYY-MM-DD` date.
    pub bad_target: bool,
    /// Progress against the time elapsed between `:START:` and the target.
    pub status: Option<GoalStatus>,
    /// Minutes clocked on the goal heading and its subtree tasks.
    pub spent: u32,
}

/// A `:TARGET:` / `:START:` value: `YYYY-MM-DD`, optionally inside `<>` or `[]` with a weekday/time after.
fn prop_date(t: &str) -> Option<NaiveDate> {
    let t = t.trim();
    let t = t.strip_prefix(['<', '[']).map_or(t, |r| r.strip_suffix(['>', ']']).unwrap_or(r));
    t.parse().ok().or_else(|| t.get(..10).filter(|_| t.as_bytes().get(10).is_some_and(|b| b.is_ascii_whitespace())).and_then(|d| d.parse().ok()))
}

/// Headings with their own `:GOAL:` tag (not archived) and the progress of the tasks in their subtree
/// (nested goals count for both). A done keyword named CANCELLED (or CANCELED) drops out of the total.
/// The target is `:TARGET:`, else the heading's deadline. Soonest target first, then those without.
/// SPENT gives the clocked minutes of a (category, title).
pub fn goals(files: &[Arc<OrgFile>], kw: &Kw, today: NaiveDate, spent: &dyn Fn(&str, &str) -> Option<u32>) -> Vec<Goal> {
    // The keyword of a heading that counts as a goal task (not archived, not CANCELLED).
    fn task<'a>(h: &'a Headline, kw: &Kw) -> Option<&'a str> {
        h.keyword.as_deref().filter(|k| !h.archived() && (!matches!(*k, "CANCELLED" | "CANCELED") || !kw.is_done(k)))
    }
    // `[[id:x]]` links by id -> (file, heading index) of the heading they sit under (a task's title or body).
    let mut linked: HashMap<&str, HashSet<(usize, usize)>> = HashMap::new();
    for (fi, f) in files.iter().enumerate() {
        for l in f.links.iter().filter(|l| !l.file) {
            if let Some(hi) = f.headlines.partition_point(|h| h.line <= l.line).checked_sub(1) {
                linked.entry(&l.target).or_default().insert((fi, hi));
            }
        }
    }
    let mut out = vec![];
    for (fi, f) in files.iter().enumerate() {
        let hs = &f.headlines;
        for (i, g) in hs.iter().enumerate().filter(|(_, h)| h.tags.iter().any(|t| t == "GOAL") && !h.archived()) {
            let end = hs[i + 1..].iter().position(|h| h.level <= g.level).map_or(hs.len(), |p| i + 1 + p);
            let mut ks: Vec<&str> = hs[i + 1..end].iter().filter_map(|h| task(h, kw)).collect();
            // Tasks elsewhere that link to the goal's :ID:.
            for &(lf, hi) in g.id.as_deref().and_then(|id| linked.get(id)).into_iter().flatten() {
                if lf != fi || !(i..end).contains(&hi) {
                    ks.extend(task(&files[lf].headlines[hi], kw));
                }
            }
            let (total, done) = (ks.len(), ks.iter().filter(|k| kw.is_done(k)).count());
            let spent = [g].into_iter().chain(hs[i + 1..end].iter().filter(|h| h.keyword.is_some() && !h.archived())).filter_map(|h| spent(&h.category, &h.title)).sum();
            let parsed = g.target.as_deref().map(prop_date);
            let target = parsed.unwrap_or_else(|| g.deadline.as_ref().map(|d| d.date));
            out.push(Goal {
                path: f.path.clone(),
                line: g.line,
                title: g.title.clone(),
                done,
                total,
                percent: (total > 0).then(|| (done as f64 * 100.0 / total as f64).round() as u32),
                target,
                days_left: target.map(|t| (t - today).num_days()),
                bad_target: parsed == Some(None),
                status: goal_status(g.start.as_deref().and_then(prop_date), target, today, done, total),
                spent,
            });
        }
    }
    out.sort_by(|a, b| (a.target.is_none(), a.target, &a.path, a.line).cmp(&(b.target.is_none(), b.target, &b.path, b.line)));
    out
}

/// (path, line) of open tasks that can't be done yet, as org-depend: one of its ancestors (or itself)
/// sits under an `:ORDERED:` parent after a still-open sibling task, or a `:BLOCKER:` id names an open
/// task (unknown ids and non-tasks don't block; neither does a blocker that is itself waiting on this
/// task, so a cycle hides nothing). Maps each to the first open task it waits on (for inherited
/// ordering: the waiting ancestor's earlier sibling).
pub fn blocked(files: &[Arc<OrgFile>], kw: &Kw) -> HashMap<(PathBuf, usize), Blocker> {
    let open = |h: &Headline| h.keyword.as_deref().is_some_and(|k| !kw.is_done(k));
    let ids: HashMap<&str, (&OrgFile, &Headline)> = files.iter().flat_map(|f| f.headlines.iter().map(move |h| (&**f, h))).filter_map(|(f, h)| Some((h.id.as_deref()?, (f, h)))).collect();
    // Whether open task FROM reaches id TO through `:BLOCKER:` links.
    let reaches = |from: &str, to: &str| {
        let (mut seen, mut stack) = (HashSet::new(), vec![from]);
        while let Some(x) = stack.pop() {
            if x == to {
                return true;
            }
            if seen.insert(x) {
                stack.extend(ids.get(x).filter(|(_, h)| open(h)).into_iter().flat_map(|(_, h)| h.blockers.iter().map(String::as_str)));
            }
        }
        false
    };
    let mut out = HashMap::new();
    for f in files {
        let hs = &f.headlines;
        let blocker = |h: &Headline| Blocker { title: h.title.clone(), path: f.path.clone(), line: h.line };
        // Ancestors of the current heading; each heading's parent, and whether it waits on an earlier ordered sibling.
        let mut path: Vec<usize> = vec![];
        let (mut parent, mut waits) = (vec![None; hs.len()], vec![None; hs.len()]);
        for (i, h) in hs.iter().enumerate() {
            while path.last().is_some_and(|&p| hs[p].level >= h.level) {
                path.pop();
            }
            parent[i] = path.last().copied();
            if let Some(p) = parent[i].filter(|&p| hs[p].ordered) {
                waits[i] = (p + 1..i).find(|&j| parent[j] == Some(p) && open(&hs[j]) && !hs[j].archived());
            }
            let up = waits[i].or_else(|| path.iter().rev().find_map(|&p| waits[p])).map(|j| blocker(&hs[j]));
            let by_id = || h.blockers.iter().find_map(|b| ids.get(b.as_str()).filter(|(_, x)| open(x) && h.id.as_deref().is_none_or(|me| !reaches(b, me))).map(|(o, x)| Blocker { title: x.title.clone(), path: o.path.clone(), line: x.line }));
            if open(h) && !h.archived() {
                if let Some(b) = up.or_else(by_id) {
                    out.insert((f.path.clone(), h.line), b);
                }
            }
            path.push(i);
        }
    }
    out
}

/// Tasks for which KEEP holds (open ones only, unless DONE), by priority then date.
pub fn todos(files: &[Arc<OrgFile>], kw: &Kw, done: bool, keep: impl Fn(&OrgFile, &Headline) -> bool, today: NaiveDate) -> Vec<Item> {
    todos_with(files, &blocked(files, kw), kw, done, keep, today)
}

/// todos with BL, the precomputed `blocked` map (callers that already have it skip a second pass).
pub fn todos_with(files: &[Arc<OrgFile>], bl: &HashMap<(PathBuf, usize), Blocker>, kw: &Kw, done: bool, keep: impl Fn(&OrgFile, &Headline) -> bool, today: NaiveDate) -> Vec<Item> {
    let mut out = vec![];
    for f in files {
        for h in f.headlines.iter().filter(|h| !h.archived()) {
            if let Some(k) = h.keyword.as_deref().filter(|k| (done || !kw.is_done(k)) && keep(f, h)) {
                let date = h.scheduled.as_ref().or(h.deadline.as_ref()).map_or(NaiveDate::MAX, |t| t.date);
                out.push(Item { habit: habit(h, today), blocked_by: bl.get(&(f.path.clone(), h.line)).cloned(), blocked: bl.contains_key(&(f.path.clone(), h.line)), ..item(f, h, date, "todo", k.to_string(), None) });
            }
        }
    }
    out.sort_by(|a, b| (&a.priority.is_none(), &a.priority, a.date).cmp(&(&b.priority.is_none(), &b.priority, b.date)));
    out
}

// ---------------------------------------------------------------- task queries

type Filter = Box<dyn Fn(&OrgFile, &Headline) -> bool>;
/// Minutes of a headline: its estimate, or the time clocked on it.
type Minutes = std::rc::Rc<dyn Fn(&Headline) -> Option<u32>>;

/// Parse a task query: space-separated terms, all of which must hold. `todo:NEXT`,
/// `tag:work`, `pri:A`, `file:inbox` (file name contains), `scheduled:` / `due:` /
/// `closed:` with an optional `<`, `<=`, `>`, `>=` before a read_date date (`due:<+7d`,
/// `closed:>=-7d`) or `none` / `any`; anything else (or a `"quoted phrase"`) must appear
/// in the title. `effort:` compares the `:EFFORT:` estimate the same way (`effort:<=30`,
/// `effort:>1h`, `effort:0:45`) or takes `none` / `any`; unestimated tasks never match a
/// comparison. `spent:` compares the minutes clocked on it (SPENT) the same way, and `over:yes`
/// / `over:no` whether an estimated task ran over its estimate, `blocked:yes` / `blocked:no` whether
/// BLOCKED holds for it (see blocked). Values may be quoted too: `tag:"my tag"`, `file:"my notes"`.
/// A leading `-` negates a term. The bool says whether done tasks should be searched
/// too, i.e. the query asks for a done keyword (`todo:DONE`) or a `closed:` date.
pub fn query(
    q: &str,
    today: NaiveDate,
    kw: &Kw,
    spent: impl Fn(&Headline) -> Option<u32> + 'static,
    blocked: impl Fn(&OrgFile, &Headline) -> bool + 'static,
) -> Result<(Filter, bool), String> {
    use std::rc::Rc;
    let spent: Minutes = Rc::new(spent);
    let blocked: Rc<Filter> = Rc::new(Box::new(blocked));
    let mut words = vec![];
    let (mut cur, mut quoted) = (String::new(), false);
    for c in q.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(c);
    }
    words.extend(Some(cur).filter(|c| !c.is_empty()));
    let mut terms: Vec<Filter> = vec![];
    let mut done = false;
    for word in &words {
        let (neg, w) = match word.strip_prefix('-') {
            Some(w) if !w.is_empty() => (true, w),
            _ => (false, word.as_str()),
        };
        let (key, val) = if w.starts_with('"') { ("", w) } else { w.split_once(':').unwrap_or(("", w)) };
        let val = val.trim_matches('"');
        let v = val.to_lowercase();
        let t: Filter = match key.to_lowercase().as_str() {
            "todo" => {
                done |= !neg && kw.done.iter().any(|k| k.to_lowercase() == v);
                Box::new(move |_, h| h.keyword.as_ref().is_some_and(|k| k.to_lowercase() == v))
            }
            "tag" => Box::new(move |f, h| has_tag(&f.tag_groups, h.tags.iter().chain(&h.inherited), &v, &mut vec![])),
            "pri" => Box::new(move |_, h| h.priority.as_ref().is_some_and(|p| p.to_lowercase() == v)),
            "file" => Box::new(move |f, _| f.path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().contains(&v))),
            k @ ("scheduled" | "due" | "closed") => {
                let get: fn(&Headline) -> Option<NaiveDate> = match k {
                    "due" => |h: &Headline| h.deadline.as_ref().map(|t| t.date),
                    "closed" => |h: &Headline| h.closed.map(|c| c.date()),
                    _ => |h: &Headline| h.scheduled.as_ref().map(|t| t.date),
                };
                done |= k == "closed" && !neg && v != "none";
                match v.as_str() {
                    "none" => Box::new(move |_, h| get(h).is_none()),
                    "any" => Box::new(move |_, h| get(h).is_some()),
                    _ => {
                        let (op, rest) = ["<=", ">=", "<", ">"].iter().find_map(|o| v.strip_prefix(o).map(|r| (*o, r))).unwrap_or(("=", &v));
                        let d = read_date(rest, today).ok_or_else(|| format!("can't read date in \"{word}\""))?.0;
                        Box::new(move |_, h| {
                            let Some(x) = get(h) else { return false };
                            match op { "<=" => x <= d, ">=" => x >= d, "<" => x < d, ">" => x > d, _ => x == d }
                        })
                    }
                }
            }
            k @ ("effort" | "spent") => {
                let get: Minutes = if k == "effort" { Rc::new(|h: &Headline| h.effort) } else { spent.clone() };
                match v.as_str() {
                    "none" => Box::new(move |_, h| get(h).is_none()),
                    "any" => Box::new(move |_, h| get(h).is_some()),
                    _ => {
                        let (op, rest) = ["<=", ">=", "<", ">"].iter().find_map(|o| v.strip_prefix(o).map(|r| (*o, r))).unwrap_or(("=", &v));
                        let m = parse_effort(rest).ok_or_else(|| format!("can't read duration in \"{word}\""))?;
                        Box::new(move |_, h| {
                            let Some(x) = get(h) else { return false };
                            match op { "<=" => x <= m, ">=" => x >= m, "<" => x < m, ">" => x > m, _ => x == m }
                        })
                    }
                }
            }
            "over" => {
                let want = match v.as_str() { "yes" => true, "no" => false, _ => return Err(format!("over: takes yes or no, not \"{val}\"")) };
                let s = spent.clone();
                Box::new(move |_, h| h.effort.is_some_and(|e| s(h).unwrap_or(0) > e) == want)
            }
            "blocked" => {
                let want = match v.as_str() { "yes" => true, "no" => false, _ => return Err(format!("blocked: takes yes or no, not \"{val}\"")) };
                let b = blocked.clone();
                Box::new(move |f, h| b(f, h) == want)
            }
            _ => Box::new(move |_, h| h.title.to_lowercase().contains(&v)),
        };
        terms.push(if neg { Box::new(move |f, h| !t(f, h)) } else { t });
    }
    Ok((Box::new(move |f, h| terms.iter().all(|t| t(f, h))), done))
}

// ---------------------------------------------------------------- text transforms

/// Line of the headline at or above LINE.
pub fn headline_at(lines: &[String], line: usize) -> Option<usize> {
    (0..=line.min(lines.len().saturating_sub(1))).rev().find(|&i| heading_level(&lines[i]).is_some())
}

pub fn ts_string(d: NaiveDate, time: Option<&str>, repeater: Option<&str>, warn: Option<&str>) -> String {
    let mut s = format!("<{}", d.format("%Y-%m-%d %a"));
    for p in [time, repeater, warn].into_iter().flatten() {
        s += &format!(" {p}");
    }
    s + ">"
}

/// Replace the date (and day name) of the timestamp following KIND on a
/// planning line; F returns None to leave it alone.
fn shift_planning(line: &str, kind: &str, f: impl Fn(&Ts) -> Option<NaiveDate>) -> String {
    let Some(pos) = line.find(&format!("{kind}:")) else { return line.to_string() };
    let rest = &line[pos..];
    let Some(c) = TS.captures(rest) else { return line.to_string() };
    let Some(new) = parse_ts(&c).and_then(|ts| f(&ts)) else { return line.to_string() };
    let m = c.get(0).unwrap();
    let shifted = TS_HEAD.replace(m.as_str(), format!("<{}", new.format("%Y-%m-%d %a")));
    format!("{}{}{}{}", &line[..pos], &rest[..m.start()], shifted, &rest[m.end()..])
}

/// The editable parts of a headline.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Parts {
    pub level: usize,
    pub keyword: Option<String>,
    pub priority: Option<String>,
    pub title: String,
    pub tags: Vec<String>,
}

impl Parts {
    fn parse(line: &str, kw: &Kw) -> Option<Parts> {
        split_headline(line, kw).map(|(level, keyword, priority, title, tags)| Parts { level, keyword, priority, title, tags })
    }
    fn line(&self) -> String {
        let mut s = "*".repeat(self.level);
        if let Some(k) = &self.keyword {
            s += &format!(" {k}");
        }
        if let Some(p) = &self.priority {
            s += &format!(" [#{p}]");
        }
        if !self.title.is_empty() {
            s += &format!(" {}", self.title);
        }
        if !self.tags.is_empty() {
            s += &format!(" :{}:", self.tags.join(":"));
        }
        s
    }
}

fn to_lines(text: &str) -> Vec<String> {
    text.lines().map(String::from).collect()
}

/// The headline at or above LINE.
pub fn heading(text: &str, line: usize, kw: &Kw) -> Option<Parts> {
    let lines = to_lines(text);
    Parts::parse(&lines[headline_at(&lines, line)?], kw)
}

fn edit_heading(text: &str, line: usize, kw: &Kw, f: impl FnOnce(&mut Parts)) -> String {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let Some(mut p) = Parts::parse(&lines[hl], kw) else { return text.to_string() };
    f(&mut p);
    lines[hl] = p.line();
    join(lines, text)
}

/// Line of the next headline after HL (or the end): the limit of its own text.
fn heading_end(lines: &[String], hl: usize) -> usize {
    (hl + 1..lines.len()).find(|&i| heading_level(&lines[i]).is_some()).unwrap_or(lines.len())
}

/// Line of the `:END:` closing the drawer opened at START, if it is closed
/// before the next headline.
fn drawer_end(lines: &[String], start: usize) -> Option<usize> {
    let lim = (start + 1..lines.len()).find(|&i| heading_level(&lines[i]).is_some()).unwrap_or(lines.len());
    (start + 1..lim).find(|&j| lines[j].trim().eq_ignore_ascii_case(":END:"))
}

/// Whether the heading at HL has `:NAME: t|true` (case-insensitive) in its drawer.
fn drawer_flag(lines: &[String], hl: usize, name: &str) -> bool {
    lines.get(hl + 2).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
        && drawer_end(lines, hl + 2).is_some_and(|e| {
            lines[hl + 3..e].iter().any(|l| {
                let l = l.trim().to_ascii_uppercase();
                l.strip_prefix(&format!(":{name}:")).is_some_and(|v| matches!(v.trim(), "T" | "TRUE"))
            })
        })
}

/// With `:RESET_SUBTASKS: t` in the heading's drawer, reopen its done
/// descendants (first TODO keyword, `CLOSED` dropped). Children with their own
/// repeater manage themselves. Run after the repeat step has inserted its lines.
fn reset_subtasks(lines: &mut Vec<String>, hl: usize, kw: &Kw) {
    let Some(todo) = kw.todo.first() else { return };
    if !drawer_flag(lines, hl, "RESET_SUBTASKS") {
        return;
    }
    let end = subtree_range(lines, hl).1;
    for i in (hl + 1..end).rev() {
        let Some(mut p) = Parts::parse(&lines[i], kw).filter(|p| p.keyword.as_deref().is_some_and(|k| kw.is_done(k))) else { continue };
        let plan = i + 1 < lines.len() && is_planning(&lines[i + 1]);
        if plan && TS.captures_iter(&lines[i + 1]).any(|c| c.get(4).is_some()) {
            continue;
        }
        p.keyword = Some(todo.clone());
        lines[i] = p.line();
        if plan && CLOSED.is_match(&lines[i + 1]) {
            let old = lines[i + 1].clone();
            let indent = &old[..old.len() - old.trim_start().len()];
            let rest = CLOSED.replace(old.trim(), "").trim().to_string();
            if rest.is_empty() {
                lines.remove(i + 1);
            } else {
                lines[i + 1] = format!("{indent}{rest}");
            }
        }
    }
}

/// With `:RESET_CHECK_BOXES: t` in the heading's drawer, untick the checkbox
/// items of its own text (not children, not the LOGBOOK). Run after the repeat
/// step has inserted its lines. A `[n/m]` cookie in the heading is left as is.
fn reset_checkboxes(lines: &mut [String], hl: usize) {
    static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\s*(?:[-+*]|\d+[.)])\s+)\[[Xx-]\]").unwrap());
    let end = heading_end(lines, hl);
    if !drawer_flag(lines, hl, "RESET_CHECK_BOXES") {
        return;
    }
    let mut log = false;
    for l in &mut lines[hl + 1..end] {
        match l.trim().to_ascii_uppercase().as_str() {
            ":LOGBOOK:" => log = true,
            ":END:" => log = false,
            _ if !log => {
                let n = BOX.replace(l, "${1}[ ]").into_owned();
                *l = n;
            }
            _ => {}
        }
    }
}

/// Set the TODO keyword (None clears it). Marking a repeating task done
/// shifts its dates, sets `:LAST_REPEAT:`, logs `- State "DONE" from "TODO"
/// [date time]` below the planning line and drawers (inside a LOGBOOK if
/// there is one) and resets it, like org. Otherwise, with LOG, finishing a
/// task stamps `CLOSED: [date time]` first on its planning line; reopening it
/// (to an open keyword or none) always removes that stamp.
pub fn set_keyword(text: &str, line: usize, kw: &Kw, new: Option<&str>, now: NaiveDateTime, log: bool) -> String {
    let today = now.date();
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let Some(mut p) = Parts::parse(&lines[hl], kw) else { return text.to_string() };
    let mut next = new.map(String::from);
    let planning = hl + 1 < lines.len() && is_planning(&lines[hl + 1]);
    let repeats = planning && TS.captures_iter(&lines[hl + 1]).any(|c| c.get(4).is_some());
    if next.as_deref().is_some_and(|k| kw.is_done(k)) && repeats {
        for kind in ["SCHEDULED", "DEADLINE"] {
            lines[hl + 1] = shift_planning(&lines[hl + 1], kind, |ts| {
                let (k, n, u) = ts.repeater.as_ref()?;
                Some(match k.as_str() {
                    ".+" => add_interval(today, *n, *u),
                    "++" => {
                        let mut d = add_interval(ts.date, *n, *u);
                        // Stop when the date no longer advances (+0d, overflow clamp).
                        for _ in 0..10_000 {
                            let nd = add_interval(d, *n, *u);
                            if d > today || nd <= d {
                                break;
                            }
                            d = nd;
                        }
                        d
                    }
                    _ => add_interval(ts.date, *n, *u),
                })
            });
        }
        let stamp = format!("[{}]", now.format("%Y-%m-%d %a %H:%M"));
        let last = format!(":LAST_REPEAT: {stamp}");
        if lines.get(hl + 2).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
            let end = drawer_end(&lines, hl + 2).unwrap_or_else(|| heading_end(&lines, hl));
            match (hl + 3..end).find(|&j| lines[j].trim_start().to_ascii_uppercase().starts_with(":LAST_REPEAT:")) {
                Some(j) => lines[j] = last,
                None => lines.insert(end, last),
            }
        } else {
            lines.splice(hl + 2..hl + 2, [":PROPERTIES:".into(), last, ":END:".into()]);
        }
        let q = |k: Option<&str>| format!("\"{}\"", k.unwrap_or(""));
        let log = format!("- State {:<12} from {:<12} {stamp}", q(next.as_deref()), q(p.keyword.as_deref()));
        let mut i = hl + 2;
        if lines.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
            i = drawer_end(&lines, i).map_or(i, |j| j + 1);
        }
        if lines.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":LOGBOOK:")) {
            i += 1;
        }
        lines.insert(i, log);
        reset_checkboxes(&mut lines, hl);
        reset_subtasks(&mut lines, hl, kw);
        next = p.keyword.clone().filter(|k| !kw.is_done(k)).or(kw.todo.first().cloned());
    } else {
        let done = |k: Option<&str>| k.is_some_and(|k| kw.is_done(k));
        let is = done(next.as_deref());
        if (log && is && !done(p.keyword.as_deref())) || (!is && planning && CLOSED.is_match(&lines[hl + 1])) {
            let old = if planning { lines[hl + 1].clone() } else { String::new() };
            let indent = &old[..old.len() - old.trim_start().len()];
            let rest = CLOSED.replace(old.trim(), "").trim().to_string();
            let new = if !is {
                format!("{indent}{rest}")
            } else {
                format!("{indent}CLOSED: [{}]{}{rest}", now.format("%Y-%m-%d %a %H:%M"), if rest.is_empty() { "" } else { " " })
            };
            if !planning {
                lines.insert(hl + 1, new);
            } else if rest.is_empty() && !is {
                lines.remove(hl + 1);
            } else {
                lines[hl + 1] = new;
            }
        }
    }
    p.keyword = next;
    lines[hl] = p.line();
    join(lines, text)
}

/// Cycle the TODO keyword of the headline at LINE by DIR (+1/-1).
pub fn cycle_todo(text: &str, line: usize, kw: &Kw, dir: i32, now: NaiveDateTime, log: bool) -> String {
    let Some(p) = heading(text, line, kw) else { return text.to_string() };
    let seq: Vec<Option<&str>> = std::iter::once(None).chain(kw.todo.iter().chain(&kw.done).map(|s| Some(s.as_str()))).collect();
    let i = seq.iter().position(|k| *k == p.keyword.as_deref()).unwrap_or(0) as i32;
    set_keyword(text, line, kw, seq[(i + dir).rem_euclid(seq.len() as i32) as usize], now, log)
}

pub fn set_priority(text: &str, line: usize, kw: &Kw, prio: Option<&str>) -> String {
    edit_heading(text, line, kw, |p| p.priority = prio.map(|s| s.to_uppercase()))
}

/// S-up (DIR 1) raises priority C → B → A → none → C, like org.
pub fn cycle_priority(text: &str, line: usize, kw: &Kw, dir: i32) -> String {
    edit_heading(text, line, kw, |p| {
        let seq = [None, Some("A"), Some("B"), Some("C")];
        let i = seq.iter().position(|x| p.priority.as_deref() == *x).unwrap_or(0) as i32;
        p.priority = seq[(i - dir).rem_euclid(4) as usize].map(String::from);
    })
}

/// Replace the title (keyword, priority, tags kept); a blank title is ignored.
pub fn set_title(text: &str, line: usize, kw: &Kw, title: &str) -> String {
    edit_heading(text, line, kw, |p| if !title.trim().is_empty() { p.title = title.trim().to_string() })
}

pub fn set_tags(text: &str, line: usize, kw: &Kw, tags: Vec<String>) -> String {
    edit_heading(text, line, kw, |p| p.tags = tags.into_iter().filter(|t| !t.is_empty()).collect())
}

/// Set (Some minutes, written `H:MM` like org) or remove the `:EFFORT:` of the
/// heading at LINE. Removing it drops the drawer only when nothing else is left in it.
pub fn set_effort(text: &str, line: usize, minutes: Option<u32>) -> String {
    set_prop(text, line, "EFFORT", minutes.map(|m| format!("{}:{:02}", m / 60, m % 60)).as_deref())
}

/// Set (Some VAL) or remove `:KEY:` (matched case-insensitively, written as given) in the
/// property drawer at line AT, or create one there if `lines[AT]` is not a drawer. Removing
/// the last entry drops the drawer. False if the drawer is unclosed (nothing changed).
fn upsert_prop(lines: &mut Vec<String>, at: usize, key: &str, val: Option<&str>) -> bool {
    let entry = val.map(|v| format!(":{key}: {v}"));
    if !lines.get(at).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
        if let Some(e) = entry {
            lines.splice(at..at, [":PROPERTIES:".to_string(), e, ":END:".to_string()]);
        }
        return true;
    }
    let Some(end) = drawer_end(lines, at) else { return false };
    let old = (at + 1..end).find(|&j| PROP.captures(&lines[j]).is_some_and(|c| c[1].eq_ignore_ascii_case(key)));
    match (old, entry) {
        (Some(j), Some(e)) => lines[j] = e,
        (None, Some(e)) => lines.insert(end, e),
        (Some(_), None) if end == at + 2 => { lines.drain(at..=end); },
        (Some(j), None) => { lines.remove(j); },
        (None, None) => {}
    }
    true
}

/// Set (Some value) or remove the property KEY (matched case-insensitively) in the
/// drawer of the heading at LINE, creating the drawer below the planning line if
/// needed. Removing the last entry drops the drawer; an unclosed drawer is left alone.
pub fn set_prop(text: &str, line: usize, key: &str, val: Option<&str>) -> String {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let i = if lines.get(hl + 1).is_some_and(|l| is_planning(l)) { hl + 2 } else { hl + 1 };
    if upsert_prop(&mut lines, i, key, val) { join(lines, text) } else { text.to_string() }
}

/// Value of KEY (case-insensitive) in the closed drawer of the heading at or above LINE.
fn get_prop(lines: &[String], line: usize, key: &str) -> Option<String> {
    let hl = headline_at(lines, line)?;
    let i = if lines.get(hl + 1).is_some_and(|l| is_planning(l)) { hl + 2 } else { hl + 1 };
    if !lines.get(i)?.trim().eq_ignore_ascii_case(":PROPERTIES:") { return None }
    lines[i + 1..drawer_end(lines, i)?].iter().find_map(|l| PROP.captures(l).filter(|c| c[1].eq_ignore_ascii_case(key)).map(|c| c[2].to_string()))
}

/// get_prop for callers outside this module; LINES is the file's text split once (`text.lines()`).
pub fn heading_prop(lines: &[String], line: usize, key: &str) -> Option<String> {
    get_prop(lines, line, key)
}

// ---------------------------------------------------------------- waiting for (#808)

/// The open keyword of waiting-for tasks: `WAIT` (or `WAITING`), if the user's keywords have one.
pub fn wait_kw(kw: &Kw) -> Option<&str> {
    kw.todo.iter().map(String::as_str).find(|k| matches!(*k, "WAIT" | "WAITING"))
}

/// Mark the task at LINE as waiting on WHO (blank: unspecified): the wait keyword, `:WAITING_ON:`, and
/// `:WAITING_SINCE: [date]` from NOW (kept when it already waited).
pub fn set_waiting(text: &str, line: usize, kw: &Kw, who: &str, now: NaiveDateTime) -> Result<String, String> {
    let w = wait_kw(kw).ok_or("No WAIT keyword: add WAIT to your todo keywords in Settings.")?;
    let hl = headline_at(&to_lines(text), line).ok_or(NO_HEADING)?;
    let was = heading(text, hl, kw).ok_or(NO_HEADING)?.keyword.as_deref() == Some(w);
    let t = if was { text.to_string() } else { set_keyword(text, hl, kw, Some(w), now, false) };
    let t = set_prop(&t, hl, "WAITING_ON", Some(who.trim()).filter(|w| !w.is_empty()));
    if was && get_prop(&to_lines(&t), hl, "WAITING_SINCE").is_some() { return Ok(t) }
    Ok(set_prop(&t, hl, "WAITING_SINCE", Some(&format!("[{}]", now.format("%Y-%m-%d %a")))))
}

/// Drop `:WAITING_ON:` / `:WAITING_SINCE:` from the heading at HL once it no longer has the wait keyword.
pub fn drop_waiting(text: &str, hl: usize, kw: &Kw) -> String {
    let lines = to_lines(text);
    let Some(p) = lines.get(hl).and_then(|l| Parts::parse(l, kw)) else { return text.to_string() };
    let keys = ["WAITING_ON", "WAITING_SINCE"];
    if p.keyword.is_some() && p.keyword.as_deref() == wait_kw(kw) || keys.iter().all(|k| get_prop(&lines, hl, k).is_none()) {
        return text.to_string();
    }
    keys.iter().fold(text.to_string(), |t, k| set_prop(&t, hl, k, None))
}

/// An open waiting-for task: whom it waits on (`:WAITING_ON:`) and since when (`:WAITING_SINCE:`).
#[derive(Serialize, Clone, Debug)]
pub struct Waiting {
    #[serde(flatten)]
    pub item: Item,
    pub who: Option<String>,
    pub since: Option<NaiveDate>,
}

/// Open tasks with the wait keyword, by who (unspecified last, case-insensitive), then the longest waiting first.
pub fn waiting(files: &[Arc<OrgFile>], kw: &Kw, today: NaiveDate) -> Vec<Waiting> {
    let Some(w) = wait_kw(kw) else { return vec![] };
    let mut lines: HashMap<PathBuf, Vec<String>> = HashMap::new();
    let mut out: Vec<Waiting> = todos(files, kw, false, |_, h| h.keyword.as_deref() == Some(w), today)
        .into_iter()
        .map(|item| {
            let ls = lines.entry(item.path.clone()).or_insert_with(|| files.iter().find(|f| f.path == item.path).map_or(vec![], |f| to_lines(&f.text)));
            let who = get_prop(ls, item.line, "WAITING_ON").filter(|w| !w.trim().is_empty());
            let since = get_prop(ls, item.line, "WAITING_SINCE").and_then(|s| s.trim_start_matches(['[', '<']).get(..10)?.parse().ok());
            Waiting { item, who, since }
        })
        .collect();
    out.sort_by_key(|x| (x.who.is_none(), x.who.as_ref().map(|w| w.to_lowercase()), x.since.is_none(), x.since));
    out
}

/// Append `[[id:ID][TITLE]]` to the `:BLOCKER:` of the heading at LINE (org-depend);
/// unchanged when ID is already listed, an error when it is the heading's own `:ID:`.
const NO_HEADING: &str = "Put the cursor on a task heading first.";

pub fn add_blocker(text: &str, line: usize, id: &str, title: &str) -> Result<String, String> {
    let lines = to_lines(text);
    if headline_at(&lines, line).is_none() { return Err(NO_HEADING.into()) }
    if get_prop(&lines, line, "ID").as_deref() == Some(id) { return Err("A task can't block itself.".into()) }
    let old = get_prop(&lines, line, "BLOCKER").unwrap_or_default();
    if BLOCKER.captures_iter(&old).any(|b| blocker_id(&b) == id) { return Ok(text.to_string()) }
    let link = format!("[[id:{id}][{}]]", title.replace(']', ")"));
    Ok(set_prop(text, line, "BLOCKER", Some(format!("{old} {link}").trim_start())))
}

/// Drop ID from the `:BLOCKER:` of the heading at LINE, keeping the other entries as written;
/// the property goes when none remain. Unchanged when ID isn't listed.
pub fn remove_blocker(text: &str, line: usize, id: &str) -> String {
    let old = get_prop(&to_lines(text), line, "BLOCKER").unwrap_or_default();
    let (keep, drop): (Vec<_>, Vec<_>) = BLOCKER.captures_iter(&old).partition(|b| blocker_id(b) != id);
    if drop.is_empty() { return text.to_string() }
    let v = keep.iter().map(|b| b.get(0).unwrap().as_str()).collect::<Vec<_>>().join(" ");
    set_prop(text, line, "BLOCKER", Some(v.as_str()).filter(|v| !v.is_empty()))
}

/// A `:BLOCKER:` entry of a heading, resolved through the `:ID:` index (see heading_blockers).
#[derive(Debug, Serialize, PartialEq)]
pub struct Dep {
    pub id: String,
    /// The task's title, else the link's description, else the id.
    pub title: String,
    /// Where the task is; None when no heading has the id.
    pub at: Option<(PathBuf, usize)>,
}

/// The `:BLOCKER:` entries of the heading at LINE of TEXT (duplicates once), looked up in FILES.
pub fn heading_blockers(text: &str, line: usize, files: &[Arc<OrgFile>]) -> Vec<Dep> {
    let old = get_prop(&to_lines(text), line, "BLOCKER").unwrap_or_default();
    let mut seen = HashSet::new();
    BLOCKER.captures_iter(&old).filter(|b| seen.insert(blocker_id(b).to_string())).map(|b| {
        let id = blocker_id(&b);
        let hit = files.iter().find_map(|f| f.headlines.iter().find(|h| h.id.as_deref() == Some(id)).map(|h| (f, h)));
        let desc = b.get(2).map(|d| d.as_str()).filter(|d| !d.is_empty()).unwrap_or(id);
        Dep { id: id.to_string(), title: hit.map_or(desc, |(_, h)| h.title.as_str()).to_string(), at: hit.map(|(f, h)| (f.path.clone(), h.line)) }
    }).collect()
}

/// The open task blocking the heading at or above LINE of TEXT (PATH's buffer, already in FILES), if any.
pub fn blocked_at(text: &str, line: usize, files: &[Arc<OrgFile>], kw: &Kw, path: &Path) -> Option<Blocker> {
    let head = headline_at(&to_lines(text), line)?;
    blocked(files, kw).remove(&(path.to_path_buf(), head))
}

/// Turn `:ORDERED:` (children done in order) on (`t`) or off for the heading at LINE.
pub fn toggle_ordered(text: &str, line: usize) -> Result<String, String> {
    if headline_at(&to_lines(text), line).is_none() { return Err(NO_HEADING.into()) }
    let on = get_prop(&to_lines(text), line, "ORDERED").is_some_and(|v| !matches!(v.to_lowercase().as_str(), "" | "nil"));
    Ok(set_prop(text, line, "ORDERED", (!on).then_some("t")))
}

/// Set `:KEY: VALUE` in the file-level property drawer (the one before the first heading,
/// creating it above everything else), replacing an existing KEY. KEY is upper-cased with
/// spaces as `_`; anything but letters, digits, `_` and `-` is an error.
pub fn set_file_prop(text: &str, key: &str, val: &str) -> Result<String, String> {
    let key = prop_key(key);
    if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("Not a property name: {key}"));
    }
    let mut lines = to_lines(text);
    let at = top_drawer(&lines).unwrap_or(0);
    if !upsert_prop(&mut lines, at, &key, Some(val.trim())) {
        return Err("Unclosed property drawer".into());
    }
    Ok(join(lines, text))
}

/// A file property name as `set_file_prop` stores it: upper-cased, spaces as `_`.
pub fn prop_key(key: &str) -> String {
    key.trim().replace(' ', "_").to_uppercase()
}

/// Line of the file-level `:PROPERTIES:` (first line that isn't blank or `#+`), if there is one.
fn top_drawer(lines: &[String]) -> Option<usize> {
    lines.iter().position(|l| !l.trim().is_empty() && !l.starts_with("#+")).filter(|&i| lines[i].trim().eq_ignore_ascii_case(":PROPERTIES:"))
}

/// The file-level drawer's `(KEY upper-cased, value)` entries, as `set_file_prop` writes them;
/// empty without one or when it is unclosed.
pub fn file_props(text: &str) -> Vec<(String, String)> {
    let lines = to_lines(text);
    let Some(end) = top_drawer(&lines).and_then(|i| drawer_end(&lines, i).map(|e| (i, e))) else { return vec![] };
    lines[end.0 + 1..end.1].iter().filter_map(|l| PROP.captures(l)).map(|c| (c[1].to_uppercase(), c[2].to_string())).collect()
}

/// One day for `metric_trend`: its journal file props (empty without one), hours clocked
/// and expected hours after leave.
pub struct MetricDay {
    pub date: NaiveDate,
    pub props: Vec<(String, String)>,
    pub hours: f64,
    pub expected: f64,
}

/// A metric's summary over the range; `long`/`rest` are its mean on days with hours >= expected
/// vs the other days with expected hours (days without expected hours are in neither).
#[derive(Serialize, Debug, PartialEq)]
pub struct MetricStat {
    pub name: String,
    pub n: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub latest: Option<f64>,
    pub long: Option<f64>,
    pub rest: Option<f64>,
}

/// A day row: each metric's value (None: not logged or not a number) and hours clocked.
#[derive(Serialize, Debug, PartialEq)]
pub struct MetricRow {
    pub date: String,
    pub values: Vec<Option<f64>>,
    pub hours: f64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct MetricTrend {
    pub stats: Vec<MetricStat>,
    pub days: Vec<MetricRow>,
}

/// A logged value as a number (`7,5` too); anything else is None.
fn metric_value(v: &str) -> Option<f64> {
    v.trim().replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

/// METRICS (config names) over DAYS (oldest first): a row per day and a summary per metric (#721).
pub fn metric_trend(days: &[MetricDay], metrics: &[String]) -> MetricTrend {
    let keys: Vec<String> = metrics.iter().map(|m| prop_key(m)).collect();
    let days_out: Vec<MetricRow> = days.iter().map(|d| MetricRow {
        date: d.date.to_string(),
        values: keys.iter().map(|k| d.props.iter().find(|(p, _)| p == k).and_then(|(_, v)| metric_value(v))).collect(),
        hours: d.hours,
    }).collect();
    let mean = |xs: &[f64]| (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64);
    let stats = metrics.iter().enumerate().map(|(i, name)| {
        let vals: Vec<(f64, &MetricDay)> = days_out.iter().zip(days).filter_map(|(r, d)| r.values[i].map(|v| (v, d))).collect();
        let xs: Vec<f64> = vals.iter().map(|v| v.0).collect();
        let split = |long: bool| vals.iter().filter(|(_, d)| d.expected > 0.0 && (d.hours >= d.expected) == long).map(|v| v.0).collect::<Vec<_>>();
        MetricStat {
            name: name.trim().to_string(),
            n: xs.len(),
            min: xs.iter().copied().reduce(f64::min),
            max: xs.iter().copied().reduce(f64::max),
            mean: mean(&xs),
            latest: xs.last().copied(),
            long: mean(&split(true)),
            rest: mean(&split(false)),
        }
    }).collect();
    MetricTrend { stats, days: days_out }
}

/// Add `- Note taken on [date time] \\` plus NOTE (indented) under the
/// headline at LINE, below its planning line and drawers, newest first like
/// org with `org-log-into-drawer` nil.
pub fn add_note(text: &str, line: usize, note: &str, now: NaiveDateTime) -> String {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let mut i = hl + 1;
    if lines.get(i).is_some_and(|l| is_planning(l)) {
        i += 1;
    }
    while lines.get(i).is_some_and(|l| [":PROPERTIES:", ":LOGBOOK:"].iter().any(|d| l.trim().eq_ignore_ascii_case(d))) {
        // An unclosed drawer: insert before it rather than running on into later headings.
        let Some(j) = drawer_end(&lines, i) else { break };
        i = j + 1;
    }
    let head = format!("- Note taken on [{}] \\\\", now.format("%Y-%m-%d %a %H:%M"));
    let body = note.trim().lines().map(|l| if l.trim().is_empty() { String::new() } else { format!("  {}", l.trim_end()) });
    lines.splice(i..i, std::iter::once(head).chain(body));
    join(lines, text)
}

/// Append `** TODO TITLE` (one level below the headline at LINE) as its last child, after the whole subtree.
pub fn add_child(text: &str, line: usize, kw: &Kw, title: &str) -> String {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let (_, end) = subtree_range(&lines, hl);
    let lvl = heading_level(&lines[hl]).unwrap_or(1);
    lines.insert(end, format!("{} {} {}", "*".repeat(lvl + 1), kw.todo.first().map_or("TODO", |s| s.as_str()), title.trim()));
    join(lines, text)
}

/// Move the KIND (SCHEDULED/DEADLINE) date of the headline at LINE by DAYS.
pub fn shift_date(text: &str, line: usize, kind: &str, days: i64) -> String {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    if hl + 1 < lines.len() && is_planning(&lines[hl + 1]) {
        lines[hl + 1] = shift_planning(&lines[hl + 1], kind, |ts| Some(ts.date + Duration::days(days)));
    }
    join(lines, text)
}

// ---------------------------------------------------------------- subtrees: refile, archive, capture

/// [start, end) line range of the subtree whose headline is at HL.
pub(crate) fn subtree_range(lines: &[String], hl: usize) -> (usize, usize) {
    let lvl = heading_level(&lines[hl]).unwrap_or(0);
    let end = (hl + 1..lines.len()).find(|&i| heading_level(&lines[i]).is_some_and(|l| l <= lvl)).unwrap_or(lines.len());
    (hl, end)
}

/// Shift heading levels so the first heading in SUB lands at LEVEL.
fn relevel(sub: &mut [String], level: usize) {
    let Some(base) = sub.iter().find_map(|l| heading_level(l)) else { return };
    for l in sub.iter_mut() {
        if let Some(n) = heading_level(l) {
            let new = (n as isize + level as isize - base as isize).max(1) as usize;
            *l = format!("{}{}", "*".repeat(new), &l[n..]);
        }
    }
}

/// Insert SUB as the last child of the heading at DST, or at top level at the end.
fn insert_subtree(lines: &mut Vec<String>, dst: Option<usize>, mut sub: Vec<String>) {
    let at = match dst {
        Some(d) => {
            relevel(&mut sub, heading_level(&lines[d]).unwrap_or(0) + 1);
            subtree_range(lines, d).1
        }
        None => {
            relevel(&mut sub, 1);
            lines.len()
        }
    };
    lines.splice(at..at, sub);
}

fn take_subtree(lines: &mut Vec<String>, line: usize) -> Result<Vec<String>, String> {
    let hl = headline_at(lines, line).ok_or("not on a heading")?;
    let (s, e) = subtree_range(lines, hl);
    Ok(lines.drain(s..e).collect())
}

fn check_target(lines: &[String], dst: Option<usize>) -> Result<(), String> {
    match dst {
        Some(d) if lines.get(d).and_then(|l| heading_level(l)).is_none() => Err("refile target is not a heading".into()),
        _ => Ok(()),
    }
}

/// Move the subtree at LINE of SRC under heading DST_LINE of DST (None: top level).
pub fn refile(src: &str, line: usize, dst: &str, dst_line: Option<usize>) -> Result<(String, String), String> {
    let mut s = to_lines(src);
    let sub = take_subtree(&mut s, line)?;
    let mut d = to_lines(dst);
    check_target(&d, dst_line)?;
    insert_subtree(&mut d, dst_line, sub);
    Ok((join(s, src), join_nl(d)))
}

/// Cut the subtrees at LINES (none nested) out of S, returned in source order.
fn take_many(s: &mut Vec<String>, lines: &[usize]) -> Result<Vec<Vec<String>>, String> {
    let mut ls = lines.to_vec();
    ls.sort_unstable_by(|a, b| b.cmp(a));
    ls.dedup();
    let mut subs = ls.iter().map(|&l| take_subtree(s, l)).collect::<Result<Vec<_>, _>>()?;
    subs.reverse();
    Ok(subs)
}

/// `refile` for several subtrees of SRC (not nested), kept in source order under DST_LINE.
pub fn refile_many(src: &str, lines: &[usize], dst: &str, dst_line: Option<usize>) -> Result<(String, String), String> {
    let mut s = to_lines(src);
    let subs = take_many(&mut s, lines)?;
    let mut d = to_lines(dst);
    check_target(&d, dst_line)?;
    for sub in subs {
        insert_subtree(&mut d, dst_line, sub);
    }
    Ok((join(s, src), join_nl(d)))
}

/// Refile within one file.
pub fn refile_same(text: &str, line: usize, dst_line: Option<usize>) -> Result<String, String> {
    let mut l = to_lines(text);
    check_target(&l, dst_line)?;
    let hl = headline_at(&l, line).ok_or("not on a heading")?;
    let (s, e) = subtree_range(&l, hl);
    let dst = match dst_line {
        Some(d) if (s..e).contains(&d) => return Err("can't refile a subtree under itself".into()),
        Some(d) if d >= e => Some(d - (e - s)),
        d => d,
    };
    let sub: Vec<String> = l.drain(s..e).collect();
    insert_subtree(&mut l, dst, sub);
    Ok(join(l, text))
}

/// `refile_same` for several subtrees (not nested), kept in source order; also returns
/// DST_LINE adjusted for the lines cut above it.
pub fn refile_same_many(text: &str, lines: &[usize], dst_line: Option<usize>) -> Result<(String, Option<usize>), String> {
    let mut l = to_lines(text);
    check_target(&l, dst_line)?;
    let mut dst = dst_line;
    if let Some(d) = dst_line {
        let mut ranges = lines.iter().map(|&n| headline_at(&l, n).map(|h| subtree_range(&l, h)).ok_or("not on a heading")).collect::<Result<Vec<_>, _>>()?;
        ranges.sort_unstable();
        ranges.dedup();
        if ranges.iter().any(|r| (r.0..r.1).contains(&d)) {
            return Err("can't refile a subtree under itself".into());
        }
        dst = Some(d - ranges.iter().filter(|r| r.1 <= d).map(|r| r.1 - r.0).sum::<usize>());
    }
    for sub in take_many(&mut l, lines)? {
        insert_subtree(&mut l, dst, sub);
    }
    Ok((join(l, text), dst))
}

/// Drop every `:ID:` property in SUB (so the copy doesn't duplicate it), and a
/// `:PROPERTIES:` drawer that this leaves empty.
fn strip_ids(sub: Vec<String>) -> Vec<String> {
    let is_id = |l: &str| l.trim_start().get(..4).is_some_and(|p| p.eq_ignore_ascii_case(":ID:"));
    let mut out = Vec::with_capacity(sub.len());
    let mut i = 0;
    while i < sub.len() {
        if sub[i].trim().eq_ignore_ascii_case(":PROPERTIES:") {
            if let Some(end) = drawer_end(&sub, i) {
                let kept: Vec<&String> = sub[i + 1..end].iter().filter(|l| !is_id(l)).collect();
                if !kept.is_empty() || end == i + 1 {
                    out.push(sub[i].clone());
                    out.extend(kept.into_iter().cloned());
                    out.push(sub[end].clone());
                }
                i = end + 1;
                continue;
            }
        }
        out.push(sub[i].clone());
        i += 1;
    }
    out
}

/// TEXT as the body of a duplicate note: without the top-of-file properties
/// block and `#+title:` (the new note writes its own), and without heading `:ID:`s.
pub fn duplicate_body(text: &str) -> String {
    let mut l = to_lines(text);
    let first = l.iter().position(|x| !x.trim().is_empty()).unwrap_or(l.len());
    if l.get(first).is_some_and(|x| x.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
        if let Some(end) = drawer_end(&l, first) {
            l.drain(..=end);
        }
    }
    let head = l.iter().position(|x| heading_level(x).is_some()).unwrap_or(l.len());
    let is_title = |x: &String| x.trim_start().get(..8).is_some_and(|p| p.eq_ignore_ascii_case("#+title:"));
    let mut n = 0;
    l.retain(|x| {
        n += 1;
        n > head || !is_title(x)
    });
    join(strip_ids(l), text)
}

/// Copy of the subtree at LINE, without its `:ID:`s.
fn copy_subtree(lines: &[String], line: usize) -> Result<Vec<String>, String> {
    let hl = headline_at(lines, line).ok_or("not on a heading")?;
    let (s, e) = subtree_range(lines, hl);
    Ok(strip_ids(lines[s..e].to_vec()))
}

/// Copy the subtree at LINE of SRC under heading DST_LINE of DST (None: top
/// level), like org-refile-copy. Returns the new DST; SRC is unchanged.
pub fn refile_copy(src: &str, line: usize, dst: &str, dst_line: Option<usize>) -> Result<String, String> {
    let sub = copy_subtree(&to_lines(src), line)?;
    let mut d = to_lines(dst);
    check_target(&d, dst_line)?;
    insert_subtree(&mut d, dst_line, sub);
    Ok(join_nl(d))
}

/// Copy within one file; copying under the subtree itself is fine.
pub fn refile_copy_same(text: &str, line: usize, dst_line: Option<usize>) -> Result<String, String> {
    let mut l = to_lines(text);
    check_target(&l, dst_line)?;
    let sub = copy_subtree(&l, line)?;
    insert_subtree(&mut l, dst_line, sub);
    Ok(join(l, text))
}

static STEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\+?(\d{1,4})([dwmy])$").unwrap());

/// Insert N copies of the subtree at LINE right after it, copy k with every
/// active timestamp moved k×STEP (`+1w`, `2d`, `1m`, `1y`), like
/// org-clone-subtree-with-time-shift. Copies lose `:ID:`s, `CLOSED:` stamps,
/// `:LOGBOOK:` drawers and `CLOCK:` lines (so clocked time isn't counted
/// again), and done keywords go back to the first todo keyword.
pub fn clone_shift(text: &str, line: usize, n: u32, step: &str, kw: &Kw) -> Result<String, String> {
    let c = STEP.captures(step.trim()).ok_or_else(|| format!("can't read shift \"{step}\" (try +1w, +2d, +1m)"))?;
    let (by, unit): (u32, char) = (c[1].parse().unwrap(), c[2].chars().next().unwrap());
    if by == 0 || !(1..=52).contains(&n) {
        return Err("need 1–52 copies and a shift of at least 1".into());
    }
    let mut l = to_lines(text);
    let sub = copy_subtree(&l, line)?;
    let end = subtree_range(&l, headline_at(&l, line).unwrap()).1;
    let (mut base, mut i) = (vec![], 0);
    while i < sub.len() {
        let s = &sub[i];
        if s.trim().eq_ignore_ascii_case(":LOGBOOK:") {
            if let Some(e) = drawer_end(&sub, i) {
                i = e + 1;
                continue;
            }
        }
        i += 1;
        if s.trim_start().starts_with("CLOCK:") {
            continue;
        }
        if let Some(lvl) = heading_level(s) {
            let t = s[lvl..].trim_start();
            let w = t.split(' ').next().unwrap_or("");
            match kw.todo.first().filter(|_| kw.is_done(w)) {
                Some(todo) => base.push(format!("{} {todo}{}", &s[..lvl], &t[w.len()..])),
                None => base.push(s.clone()),
            }
        } else if is_planning(s) && CLOSED.is_match(s) {
            let s = CLOSED.replace(s, "");
            if !s.trim().is_empty() {
                base.push(s.trim_end().to_string());
            }
        } else {
            base.push(s.clone());
        }
    }
    let shifted = |s: &str, k: u32| {
        TS.replace_all(s, |c: &regex::Captures| {
            let m = &c[0];
            match NaiveDate::parse_from_str(&c[1], "%Y-%m-%d") {
                Ok(d) => TS_HEAD.replace(m, format!("<{}", add_interval(d, k.saturating_mul(by), unit).format("%Y-%m-%d %a"))).into_owned(),
                Err(_) => m.to_string(),
            }
        })
        .into_owned()
    };
    let mut copies = vec![];
    for k in 1..=n {
        copies.extend(base.iter().map(|s| shifted(s.as_str(), k)));
    }
    l.splice(end..end, copies);
    Ok(join(l, text))
}

static COOKIE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\[\d*(?:/\d*|%)\]\s*").unwrap());

/// Extract the subtree at LINE into a new note (org-roam-extract-subtree).
/// MAKE gets the title (no keyword, priority, tags or `[n/m]` cookie) and the
/// body (the heading's own text and its children, relevelled so they start at
/// level 1) and returns the new note's ID. The source keeps the heading, its
/// planning line and drawers (so an `:ID:` still resolves), then a link.
pub fn extract_subtree(text: &str, line: usize, kw: &Kw, make: impl FnOnce(&str, &str) -> Result<String, String>) -> Result<String, String> {
    let mut l = to_lines(text);
    let hl = headline_at(&l, line).ok_or("not on a heading")?;
    let (_, _, _, title, _) = split_headline(&l[hl], kw).ok_or("not on a heading")?;
    let title = COOKIE.replace_all(&title, " ").trim().to_string();
    if title.is_empty() {
        return Err("the heading has no title".into());
    }
    let (_, mut e) = subtree_range(&l, hl);
    while e > hl + 1 && l[e - 1].trim().is_empty() {
        e -= 1; // trailing blank lines stay in the source
    }
    let mut s = hl + 1;
    if l.get(s).is_some_and(|x| is_planning(x)) {
        s += 1;
    }
    while s < e && l[s].trim().starts_with(':') && l[s].trim().ends_with(':') && l[s].trim().len() > 1 {
        let Some(j) = drawer_end(&l, s) else { break };
        s = j + 1;
    }
    let s = s.min(e);
    let mut body: Vec<String> = l[s..e].to_vec();
    relevel(&mut body, 1);
    while body.first().is_some_and(|x| x.trim().is_empty()) {
        body.remove(0);
    }
    let id = make(&title, &body.join("\n"))?;
    l.splice(s..e, [format!("[[id:{id}][{}]]", title.replace(']', ")"))]);
    Ok(join(l, text))
}

/// Sort the children of the heading at or above LINE (top-level headings for
/// None or a line above the first heading) by KEY: title | priority | status
/// | scheduled | deadline. Stable; headings without the key go last either
/// way. Blank lines between siblings stay where they were.
pub fn sort_children(text: &str, line: Option<usize>, kw: &Kw, key: &str, desc: bool) -> Result<String, String> {
    let mut l = to_lines(text);
    let (s, e) = match line.and_then(|n| headline_at(&l, n)) {
        Some(hl) => (hl + 1, subtree_range(&l, hl).1),
        None => (0, l.len()),
    };
    let heads: Vec<usize> = (s..e).filter(|&i| heading_level(&l[i]).is_some()).collect();
    let Some(lvl) = heads.iter().filter_map(|&i| heading_level(&l[i])).min() else { return Err("No headings to sort here.".into()) };
    let starts: Vec<usize> = heads.into_iter().filter(|&i| heading_level(&l[i]).unwrap() <= lvl).collect();
    if starts.len() < 2 {
        return Err("Only one heading here; nothing to sort.".into());
    }
    let kws: Vec<&String> = kw.todo.iter().chain(&kw.done).collect();
    let key_of = |sub: &[String]| -> Option<String> {
        let (_, k, p, title, _) = split_headline(&sub[0], kw)?;
        match key {
            "title" => Some(title.to_lowercase()),
            "priority" => p,
            "status" => k.and_then(|k| kws.iter().position(|w| **w == k)).map(|i| format!("{i:04}")),
            "scheduled" | "deadline" => {
                let p = sub.get(1).filter(|p| is_planning(p))?;
                let ts = TS.captures(&p[p.find(&format!("{}:", key.to_uppercase()))?..]).and_then(|c| parse_ts(&c))?;
                Some(format!("{} {}", ts.date, ts.time.unwrap_or_default()))
            }
            _ => None,
        }
    };
    if !["title", "priority", "status", "scheduled", "deadline"].contains(&key) {
        return Err(format!("unknown sort key {key}"));
    }
    let tail: Vec<String> = l.drain(starts[0]..e).collect();
    let mut subs: Vec<Vec<String>> = vec![];
    let mut blanks = vec![];
    for (j, &st) in starts.iter().enumerate() {
        let mut sub = tail[st - starts[0]..starts.get(j + 1).unwrap_or(&e) - starts[0]].to_vec();
        let n = sub.iter().rev().take_while(|x| x.trim().is_empty()).count();
        blanks.push(sub.split_off(sub.len() - n));
        subs.push(sub);
    }
    let mut keyed: Vec<(Option<String>, Vec<String>)> = subs.into_iter().map(|s| (key_of(&s), s)).collect();
    keyed.sort_by(|(a, _), (b, _)| match (a, b) {
        (Some(a), Some(b)) if desc => b.cmp(a),
        (Some(a), Some(b)) => a.cmp(b),
        (a, b) => b.is_some().cmp(&a.is_some()),
    });
    let sorted = keyed.into_iter().zip(blanks).flat_map(|((_, s), b)| s.into_iter().chain(b));
    l.splice(starts[0]..starts[0], sorted);
    Ok(join(l, text))
}

/// Add KEY to the property drawer of SUB's heading, creating the drawer.
fn set_property(sub: &mut Vec<String>, key: &str, val: &str) {
    let i = if sub.len() > 1 && is_planning(&sub[1]) { 2 } else { 1 };
    let entry = format!(":{key}: {val}");
    if sub.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
        let end = (i + 1..sub.len()).find(|&j| sub[j].trim().eq_ignore_ascii_case(":END:")).unwrap_or(sub.len());
        sub.insert(end, entry);
    } else {
        sub.splice(i..i, [":PROPERTIES:".to_string(), entry, ":END:".to_string()]);
    }
}

/// TEXT with an `:ID:` on the heading at or above LINE (reusing one in its drawer),
/// that ID, and the heading's plain title. Before the first heading the file-level ID.
pub fn ensure_heading_id(text: &str, line: usize, kw: &Kw) -> (String, String, String) {
    let mut lines = to_lines(text);
    let Some(hl) = headline_at(&lines, line) else {
        let (t, id) = crate::notes::ensure_id(text);
        let title = text.lines().find_map(|l| l.strip_prefix("#+title:")).unwrap_or("").trim().to_string();
        return (t, id, title);
    };
    let title = Parts::parse(&lines[hl], kw).map(|p| p.title).unwrap_or_default();
    let end = (hl + 1..lines.len()).find(|&i| heading_level(&lines[i]).is_some()).unwrap_or(lines.len());
    let i = if end > hl + 1 && is_planning(&lines[hl + 1]) { hl + 2 } else { hl + 1 };
    if lines.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
        for l in lines[i + 1..end].iter().take_while(|l| !l.trim().eq_ignore_ascii_case(":END:")) {
            if let Some(id) = l.trim().strip_prefix(":ID:").filter(|v| !v.trim().is_empty()) {
                return (text.to_string(), id.trim().to_string(), title);
            }
        }
    }
    let id = crate::notes::gen_id();
    let mut sub: Vec<String> = lines[hl..end].to_vec();
    set_property(&mut sub, "ID", &id);
    lines.splice(hl..end, sub);
    (join(lines, text), id, title)
}

/// Move the subtree at LINE of SRC to the end of the archive file text DST, org style.
pub fn archive(src: &str, line: usize, dst: &str, src_path: &str, now: chrono::NaiveDateTime) -> Result<(String, String), String> {
    let mut s = to_lines(src);
    let sub = take_subtree(&mut s, line)?;
    Ok((join(s, src), append_archived(dst, src_path, now, vec![sub])))
}

/// `archive` for several subtrees of SRC (not nested), appended in source order.
pub fn archive_many(src: &str, lines: &[usize], dst: &str, src_path: &str, now: chrono::NaiveDateTime) -> Result<(String, String), String> {
    let mut s = to_lines(src);
    let subs = take_many(&mut s, lines)?;
    Ok((join(s, src), append_archived(dst, src_path, now, subs)))
}

/// Archive every top-most done subtree of SRC (not repeaters or `:ARCHIVE:` subtrees),
/// in source order; also returns how many. Nothing done: both texts unchanged.
pub fn archive_done(src: &str, dst: &str, src_path: &str, now: chrono::NaiveDateTime, kw: &Kw) -> (String, String, usize) {
    let f = parse(Path::new(src_path), src, kw);
    let (mut picked, mut under): (Vec<usize>, Option<usize>) = (vec![], None);
    for h in &f.headlines {
        if under.is_some_and(|l| h.level > l) {
            continue;
        }
        under = None;
        let rep = [&h.scheduled, &h.deadline].into_iter().flatten().any(|t| t.repeater.is_some());
        if h.keyword.as_deref().is_some_and(|k| kw.is_done(k)) && !h.archived() && !rep {
            picked.push(h.line);
            under = Some(h.level);
        }
    }
    if picked.is_empty() {
        return (src.into(), dst.into(), 0);
    }
    let mut s = to_lines(src);
    // Cut bottom-up so earlier line numbers stay valid, then append in source order.
    let mut subs: Vec<Vec<String>> = picked.iter().rev().map(|&l| {
        let (a, b) = subtree_range(&s, l);
        s.drain(a..b).collect()
    }).collect();
    subs.reverse();
    (join(s, src), append_archived(dst, src_path, now, subs), picked.len())
}

/// DST (an archive file's text; org's header when empty) with SUBS appended at top level.
fn append_archived(dst: &str, src_path: &str, now: chrono::NaiveDateTime, subs: Vec<Vec<String>>) -> String {
    let mut d = to_lines(dst);
    if d.is_empty() {
        d = vec!["#    -*- mode: org -*-".into(), String::new(), String::new(), format!("Archived entries from file {src_path}"), String::new()];
    }
    for mut sub in subs {
        set_property(&mut sub, "ARCHIVE_TIME", &now.format("%Y-%m-%d %a %H:%M").to_string());
        set_property(&mut sub, "ARCHIVE_FILE", src_path);
        insert_subtree(&mut d, None, sub);
    }
    join_nl(d)
}

/// Insert a captured ENTRY into DST: as last child of the first heading titled
/// HEADING (created at the end if missing), or at the end of the file.
pub fn capture_insert(dst: &str, heading: Option<&str>, entry: &str, kw: &Kw) -> String {
    capture_dated(dst, heading, None, entry, kw)
}

/// capture_insert, with DATETREE under that day's heading of an org datetree (see datetree_day).
fn capture_dated(dst: &str, heading: Option<&str>, datetree: Option<chrono::NaiveDate>, entry: &str, kw: &Kw) -> String {
    let mut d = to_lines(dst);
    let mut target = heading.filter(|h| !h.is_empty()).map(|h| match d.iter().position(|l| split_headline(l, kw).is_some_and(|p| p.3 == h)) {
        Some(i) => i,
        None => {
            d.push(format!("* {h}"));
            d.len() - 1
        }
    });
    if let Some(day) = datetree {
        target = Some(datetree_day(&mut d, target, day));
    }
    insert_subtree(&mut d, target, to_lines(entry.trim_end()));
    join_nl(d)
}

/// Index of DAY's heading in an org datetree under the heading at PARENT (else at top level):
/// `YYYY` > `YYYY-MM Month` > `YYYY-MM-DD Weekday`, one level apart. Existing levels are found by
/// their leading date (so trees made by Emacs or with other text are reused) and never moved; a
/// missing one goes before its first later dated sibling, else at the end of its parent.
fn datetree_day(d: &mut Vec<String>, parent: Option<usize>, day: chrono::NaiveDate) -> usize {
    let mut at = parent;
    for (key, title) in [("%Y", "%Y"), ("%Y-%m", "%Y-%m %B"), ("%Y-%m-%d", "%Y-%m-%d %A")] {
        let (key, title) = (day.format(key).to_string(), day.format(title).to_string());
        let (lvl, start, end) = match at {
            Some(p) => (heading_level(&d[p]).unwrap_or(0) + 1, p + 1, subtree_range(d, p).1),
            None => (1, 0, d.len()),
        };
        let dated = |l: &str| l[lvl..].split_whitespace().next().filter(|t| t.len() == key.len() && t.bytes().all(|b| b.is_ascii_digit() || b == b'-')).map(String::from);
        let kids: Vec<(usize, String)> = (start..end).filter(|&i| heading_level(&d[i]) == Some(lvl)).filter_map(|i| dated(&d[i]).map(|t| (i, t))).collect();
        let i = match kids.iter().find(|(_, t)| *t >= key) {
            Some((i, t)) if *t == key => *i,
            found => {
                let i = found.map_or(end, |k| k.0);
                d.insert(i, format!("{} {title}", "*".repeat(lvl)));
                i
            }
        };
        at = Some(i);
    }
    at.unwrap_or_default()
}

/// Stands in for %? between expanding a template and filing it.
const CURSOR: char = '\u{1}';

/// Expand capture-template BODY: %t %T active date/timestamp, %u %U inactive ones, %^{Prompt}
/// via ASK, %i the selection SEL (continuation lines indented like the line it's on), %? the
/// cursor, %a the link HERE.0 to where the capture started and %f that note's file name HERE.1
/// (both empty without one), %% a literal %. %^t / %^T ask ASK("^t") / ("^T") for a date
/// (read_date input relative to NOW, so empty is today; %^t drops its time; unreadable inserts
/// nothing) and %^g ASK("^g") for tags (`:a:b:`, nothing when empty). %{Name} / %{Name+3d} /
/// %{Name-1w} read ASK("Name") as a date (like %^t) and insert it shifted by N d/w/m/y; an
/// unreadable answer leaves the reference literal.
pub fn expand_template(body: &str, now: chrono::NaiveDateTime, sel: &str, here: (&str, &str), mut ask: impl FnMut(&str) -> String) -> String {
    let (d, t) = (now.date(), now.format("%H:%M").to_string());
    let inactive = |s: String| format!("[{}]", &s[1..s.len() - 1]);
    let (mut out, mut rest) = (String::new(), body);
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let prompt = rest.strip_prefix("^{").and_then(|r| r.find('}').map(|e| &r[..e]));
        let date = rest.strip_prefix('{').and_then(|r| r.find('}').map(|e| &r[..e])).filter(|r| !r.is_empty()).and_then(|r| {
            let (name, off) = date_ref(r);
            let (base, ..) = read_date(&ask(name), d)?;
            let at = match off { Some((true, n, u)) => sub_interval(base, n, u), Some((_, n, u)) => add_interval(base, n, u), None => base };
            Some((ts_string(at, None, None, None), r.len() + 2))
        });
        let (s, n) = match (rest.chars().next(), prompt) {
            (Some('t'), _) => (ts_string(d, None, None, None), 1),
            (Some('T'), _) => (ts_string(d, Some(&t), None, None), 1),
            (Some('u'), _) => (inactive(ts_string(d, None, None, None)), 1),
            (Some('U'), _) => (inactive(ts_string(d, Some(&t), None, None)), 1),
            (Some('i'), _) => {
                let ind: String = out[out.rfind('\n').map_or(0, |j| j + 1)..].chars().take_while(|c| c.is_whitespace()).collect();
                (sel.split('\n').enumerate().map(|(k, l)| if k == 0 || l.is_empty() { l.into() } else { format!("{ind}{l}") }).collect::<Vec<_>>().join("\n"), 1)
            }
            (Some('?'), _) => (CURSOR.to_string(), 1),
            (Some('a'), _) => (here.0.into(), 1),
            (Some('f'), _) => (here.1.into(), 1),
            (Some('%'), _) => ("%".into(), 1),
            (Some('^'), Some(p)) => (ask(p), p.len() + 3),
            (Some('^'), _) if rest[1..].starts_with(['t', 'T']) => {
                let full = rest[1..].starts_with('T');
                let when = read_date(&ask(if full { "^T" } else { "^t" }), d);
                (when.map_or(String::new(), |(d, t, r, w)| ts_string(d, t.as_deref().filter(|_| full), r.as_deref(), w.as_deref())), 2)
            }
            (Some('^'), _) if rest[1..].starts_with('g') => {
                let a = ask("^g");
                let tags: Vec<&str> = a.split([':', ' ', ',']).filter(|t| !t.is_empty()).collect();
                (if tags.is_empty() { String::new() } else { format!(":{}:", tags.join(":")) }, 2)
            }
            (Some('{'), _) if date.is_some() => date.unwrap(),
            _ => ("%".into(), 0),
        };
        out.push_str(&s);
        rest = &rest[n..];
    }
    out + rest
}

/// Split a template date reference `Launch`, `Launch+3d` or `Go-live-1w` into its name and
/// (minus, N, unit) offset.
fn date_ref(s: &str) -> (&str, Option<(bool, u32, char)>) {
    static OFF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+?)([+-])(\d{1,4})([dwmy])$").unwrap());
    OFF.captures(s).and_then(|c| Some((c.get(1)?.as_str(), Some((&c[2] == "-", c[3].parse().ok()?, c[4].chars().next()?))))).unwrap_or((s, None))
}

/// A template prompt: NAME is its `answers` key, KIND how the UI asks it: "text" (%^{Name}),
/// "date" (%^t, or a name used in %{Name±N…}), "datetime" (%^T) or "tags" (%^g).
#[derive(Serialize, Debug, PartialEq)]
pub struct Prompt {
    pub name: String,
    pub kind: &'static str,
}

/// The distinct prompts in BODY, in order, for the UI to ask before expanding.
pub fn template_prompts(body: &str) -> Vec<Prompt> {
    static REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%(?:%|\{([^}]+)\})").unwrap());
    let dates: Vec<&str> = REF.captures_iter(body).filter_map(|c| c.get(1)).map(|m| date_ref(m.as_str()).0).collect();
    let mut v: Vec<Prompt> = vec![];
    expand_template(body, chrono::NaiveDateTime::default(), "", ("", ""), |p| {
        if !v.iter().any(|x| x.name == p) {
            let kind = match p { "^t" => "date", "^T" => "datetime", "^g" => "tags", _ if dates.contains(&p) => "date", _ => "text" };
            v.push(Prompt { name: p.into(), kind });
        }
        String::new()
    });
    v
}

/// capture_insert an expanded template ENTRY; returns the new text and the (line, UTF-16 column)
/// of its %? cursor, or of the entry's end if it has none. A %? alone on the last line joins the
/// line before, so it leaves no blank line. With DATETREE it's filed under that day (datetree_day).
pub fn capture_template(dst: &str, heading: Option<&str>, datetree: Option<chrono::NaiveDate>, entry: &str, kw: &Kw) -> (String, usize, usize) {
    let e = entry.trim_end();
    let entry = match e.strip_suffix(CURSOR) {
        Some(p) => format!("{}{CURSOR}", p.trim_end_matches('\n')),
        None if e.contains(CURSOR) => entry.to_string(),
        None => format!("{e}{CURSOR}"),
    };
    let text = capture_dated(dst, heading, datetree, &entry, kw);
    let i = text.find(CURSOR).unwrap_or(text.len());
    let bol = text[..i].rfind('\n').map_or(0, |j| j + 1);
    (text.replacen(CURSOR, "", 1), text[..i].matches('\n').count(), text[bol..i].encode_utf16().count())
}

/// A new task heading with optional planning line.
pub fn task_entry(title: &str, keyword: Option<&str>, priority: Option<&str>, tags: Vec<String>, scheduled: Option<When>, deadline: Option<When>) -> String {
    let p = Parts { level: 1, keyword: keyword.map(String::from), priority: priority.map(String::from), title: title.trim().into(), tags };
    let planning: Vec<String> = [("SCHEDULED", scheduled), ("DEADLINE", deadline)]
        .into_iter()
        .filter_map(|(k, d)| d.map(|(d, t, r, w)| format!("{k}: {}", ts_string(d, t.as_deref(), r.as_deref(), w.as_deref()))))
        .collect();
    if planning.is_empty() { p.line() + "\n" } else { format!("{}\n{}\n", p.line(), planning.join(" ")) }
}

/// strftime that reports bad format strings instead of panicking.
pub fn fmt_time(t: chrono::NaiveDateTime, f: &str) -> Option<String> {
    use std::fmt::Write;
    let mut s = String::new();
    write!(s, "{}", t.format(f)).ok()?;
    Some(s)
}

#[derive(Serialize, Clone, Debug)]
pub struct Target {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub label: String,
    /// Bare headline title (the note's title for a file entry).
    pub title: String,
}

/// Refile/capture targets: every file (top level) and every heading, labelled by outline path.
pub fn targets(files: &[Arc<OrgFile>], root: &Path) -> Vec<Target> {
    let mut out = vec![];
    for f in files {
        let rel = f.path.strip_prefix(root).unwrap_or(&f.path).display().to_string();
        out.push(Target { path: f.path.clone(), line: None, label: rel.clone(), title: f.title.clone() });
        let mut stack: Vec<(usize, &str)> = vec![];
        for h in &f.headlines {
            while stack.last().is_some_and(|(l, _)| *l >= h.level) {
                stack.pop();
            }
            stack.push((h.level, &h.title));
            let olp: Vec<&str> = stack.iter().map(|(_, t)| *t).collect();
            out.push(Target { path: f.path.clone(), line: Some(h.line), label: format!("{rel} / {}", olp.join(" / ")), title: h.title.clone() });
        }
    }
    out
}

pub fn all_tags(files: &[Arc<OrgFile>]) -> Vec<String> {
    let mut t: Vec<String> = files.iter().flat_map(|f| f.headlines.iter().flat_map(|h| h.tags.iter().chain(&h.inherited).cloned())).collect();
    t.sort();
    t.dedup();
    t
}

/// A flashcard: a heading tagged `:drill:`, its title the question and its own text the answer.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Card {
    pub path: PathBuf,
    pub line: usize,
    pub title: String,
    pub body: String,
    /// Own and inherited tags (`#+filetags`, parents) but `drill`: the decks it belongs to.
    pub tags: Vec<String>,
    /// `:DRILL_DUE:`, `:DRILL_INTERVAL:` (days), `:DRILL_EASE:`; None on a new card.
    pub due: Option<NaiveDate>,
    pub interval: Option<u32>,
    pub ease: Option<f64>,
}

/// Headings with their own `:drill:` tag, outside ARCHIVE, whose text below the
/// planning line and drawers isn't empty (subheadings aren't part of the answer).
pub fn drill_cards(files: &[Arc<OrgFile>]) -> Vec<Card> {
    let mut out = vec![];
    for f in files {
        let is_drill = |h: &&Headline| h.tags.iter().any(|t| t == "drill");
        if !f.headlines.iter().any(|h| is_drill(&h)) {
            continue;
        }
        let lines = to_lines(&f.text);
        for h in f.headlines.iter().filter(|h| is_drill(h) && !h.archived()) {
            let end = heading_end(&lines, h.line);
            let mut i = h.line + 1;
            if lines.get(i).is_some_and(|l| is_planning(l)) {
                i += 1;
            }
            let mut props = HashMap::new();
            while i < end && lines[i].trim().starts_with(':') && lines[i].trim().ends_with(':') {
                let Some(e) = drawer_end(&lines, i) else { break };
                if lines[i].trim().eq_ignore_ascii_case(":PROPERTIES:") {
                    props.extend((i + 1..e).filter_map(|j| PROP.captures(&lines[j]).map(|c| (c[1].to_uppercase(), c[2].to_string()))));
                }
                i = e + 1;
            }
            let body = lines[i.min(end)..end].join("\n").trim().to_string();
            if body.is_empty() {
                continue;
            }
            let p = |k: &str| props.get(k).map(String::as_str);
            out.push(Card {
                path: f.path.clone(), line: h.line, title: h.title.clone(), body,
                tags: h.tags.iter().chain(&h.inherited).filter(|t| *t != "drill").cloned().collect(),
                due: p("DRILL_DUE").and_then(|s| s.parse().ok()),
                interval: p("DRILL_INTERVAL").and_then(|s| s.parse().ok()),
                ease: p("DRILL_EASE").and_then(|s| s.parse().ok()).filter(|e: &f64| e.is_finite()),
            });
        }
    }
    out
}

fn join_nl(lines: Vec<String>) -> String {
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

fn join(lines: Vec<String>, original: &str) -> String {
    let mut s = lines.join("\n");
    if original.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// Sentinel repeater for `set_planning`: write no repeater, drop the old one.
pub const NO_REPEAT: &str = "norepeat";

/// The KIND (SCHEDULED/DEADLINE) timestamp of the headline at LINE, if any.
pub fn planning_ts(text: &str, line: usize, kind: &str) -> Option<Ts> {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let hl = headline_at(&lines, line)?;
    let p = lines.get(hl + 1).filter(|p| is_planning(p))?;
    TS.captures(&p[p.find(&format!("{kind}:"))?..]).and_then(|c| parse_ts(&c))
}

/// Set (or with DATE None, remove) SCHEDULED/DEADLINE on the headline at LINE.
pub fn set_planning(text: &str, line: usize, kind: &str, date: Option<When>) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let Some(hl) = headline_at(&lines, line) else { return text.to_string() };
    let re = Regex::new(&format!(r"\s*{kind}:\s*<[^>]*>")).unwrap();
    // A new date keeps the old timestamp's repeater and warning cookie unless it brings its own.
    let old = planning_ts(text, line, kind);
    let new = date.map(|(d, t, r, w)| {
        let stop = r.as_deref() == Some(NO_REPEAT);
        let r = r.filter(|_| !stop);
        let mut s = ts_string(d, t.as_deref(), r.as_deref(), None);
        s.pop();
        if let Some(Ts { repeater, max, .. }) = old.as_ref().filter(|_| !stop) {
            if let (None, Some((k, n, u))) = (&r, repeater) {
                s += &format!(" {k}{n}{u}");
                if let Some((n, u)) = max {
                    s += &format!("/{n}{u}");
                }
            }
        }
        match (w, old.as_ref().and_then(|o| o.warn)) {
            (Some(w), _) => s += &format!(" {w}"),
            (None, Some((n, u))) => s += &format!(" -{n}{u}"),
            _ => {}
        }
        format!("{kind}: {s}>")
    });
    if hl + 1 < lines.len() && is_planning(&lines[hl + 1]) {
        let p = &lines[hl + 1];
        let mut updated = match (&new, re.is_match(p)) {
            (Some(n), true) => re.replace(p, format!(" {n}")).trim_start().to_string(),
            (Some(n), false) => format!("{} {n}", p.trim_end()),
            (None, _) => re.replace(p, "").to_string(),
        };
        updated = updated.trim().to_string();
        if updated.is_empty() {
            lines.remove(hl + 1);
        } else {
            lines[hl + 1] = updated;
        }
    } else if let Some(n) = new {
        lines.insert(hl + 1, n);
    }
    join(lines, text)
}

/// Move KIND on the headline at LINE to DATE, keeping its time, repeater and warning; no KIND: unchanged.
pub fn move_planning(text: &str, line: usize, kind: &str, date: NaiveDate) -> String {
    match planning_ts(text, line, kind) {
        Some(o) => set_planning(text, line, kind, Some((date, o.span(), None, None))),
        None => text.to_string(),
    }
}

/// AFTER, plus `- Rescheduled from "[old]" on [now]` (org-log-reschedule) at the top of the
/// task's LOGBOOK when its SCHEDULED day differs from BEFORE's; first scheduling, clearing and a
/// time-only change log nothing. A newest entry written today is coalesced instead (keeps its
/// `from`, refreshes `on`; dropped, with an emptied LOGBOOK, when back on the `from` day), so
/// repeated `>` presses count as one postponement. Unlike the repeater log, a missing LOGBOOK is created (below
/// the planning line and PROPERTIES) so the count stays in one place.
pub fn log_reschedule(before: &str, after: &str, line: usize, now: NaiveDateTime) -> String {
    let (Some(old), Some(new)) = (planning_ts(before, line, "SCHEDULED"), planning_ts(after, line, "SCHEDULED")) else { return after.to_string() };
    let mut lines = to_lines(after);
    let Some(hl) = headline_at(&lines, line).filter(|_| old.date != new.date) else { return after.to_string() };
    let mut i = hl + 2; // the planning line exists: NEW was read from it
    if lines.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:")) {
        i = drawer_end(&lines, i).map_or(i, |j| j + 1);
    }
    let was = old.span().map_or(String::new(), |t| format!(" {t}"));
    let entry = format!("- Rescheduled from \"[{}{was}]\" on [{}]", old.date.format("%Y-%m-%d %a"), now.format("%Y-%m-%d %a %H:%M"));
    if lines.get(i).is_some_and(|l| l.trim().eq_ignore_ascii_case(":LOGBOOK:")) {
        let prev = lines.get(i + 1).and_then(|l| RESCHED_PARTS.captures(l)).filter(|c| c[3] == now.format("%Y-%m-%d").to_string());
        if let Some(c) = prev {
            if c[2] == new.date.format("%Y-%m-%d").to_string() {
                let empty = lines.get(i + 2).is_some_and(|l| l.trim().eq_ignore_ascii_case(":END:"));
                lines.drain(i..i + if empty { 3 } else { 2 });
            } else {
                lines[i + 1] = format!("- Rescheduled from \"[{}]\" on [{}]", &c[1], now.format("%Y-%m-%d %a %H:%M"));
            }
            return join(lines, after);
        }
        lines.insert(i + 1, entry);
    } else {
        lines.splice(i..i, [":LOGBOOK:".into(), entry, ":END:".into()]);
    }
    join(lines, after)
}

/// The `week_start` setting (`Weekday` as days from Monday) for "next week"/"eow"; set on config load.
static WEEK_START: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_week_start(ws: Weekday) {
    WEEK_START.store(ws.num_days_from_monday() as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Parse org-read-date style input: "", "today", "tomorrow", "+3d", "-1w",
/// "mon".."sun", "2026-10-02", "10-02", "15" (day of month) or the words in
/// `date_words` ("next fri", "in 3 days", "eom"...), each optionally
/// followed by a time "14:00" or range "9:00-10:30", a repeater "+1w",
/// ".+2d/3d" and/or a warning cookie "-3d"; anything else is rejected.
pub fn read_date(input: &str, today: NaiveDate) -> Option<When> {
    let ws = Weekday::try_from(WEEK_START.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(Weekday::Mon);
    read_date_ws(input, today, ws)
}

/// `read_date` for prompts with a time field: a leading "in N hour(s)|h|minute(s)|min(s)" ("in 2h",
/// "in 30 min"; not "m", that's months) is NOW plus that, to the minute, and may be followed by a
/// repeater or warning cookie. Date-only prompts keep plain `read_date`, which rejects these.
pub fn read_date_at(input: &str, now: NaiveDateTime) -> Option<When> {
    static IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*in\s+(\d+)\s*(hours?|h|minutes?|mins?)(\s.*)?$").unwrap());
    let Some(c) = IN.captures(input) else { return read_date(input, now.date()) };
    let per = if c[2].to_lowercase().starts_with('h') { 60 } else { 1 };
    let at = now.checked_add_signed(Duration::try_minutes(c[1].parse::<i64>().ok()?.checked_mul(per)?)?)?;
    read_date(&format!("{} {}{}", at.date(), at.format("%H:%M"), c.get(3).map_or("", |m| m.as_str())), now.date())
}

/// `read_date` with the week starting on WS.
fn read_date_ws(input: &str, today: NaiveDate, ws: Weekday) -> Option<When> {
    let input = date_words(input, today, ws);
    let mut parts = input.split_whitespace();
    let first = parts.next().unwrap_or("").to_lowercase();
    let mut first = first.as_str();
    let (mut time, mut rep, mut warn) = (None, None, None);
    if first.contains(':') || norm_time(first).is_some() {
        time = Some(norm_time(first)?);
        first = "";
    }
    for p in parts {
        match norm_time(p) {
            Some(t) if time.is_none() => time = Some(t),
            _ if rep.is_none() && REPEATER.is_match(p) => rep = Some(p.to_string()),
            _ if warn.is_none() && WARN.is_match(p) => warn = Some(p.to_string()),
            _ => return None,
        }
    }
    let rel = Regex::new(r"^([+-])(\d+)([dwmy]?)$").unwrap();
    let date = if first.is_empty() || first == "today" || first == "." {
        today
    } else if first == "tomorrow" {
        today + Duration::days(1)
    } else if let Some(c) = rel.captures(first) {
        let n: u32 = c[2].parse().ok()?;
        let back = &c[1] == "-";
        // Checked: a typo like "+99999999d" is no date (chrono would panic past year 262143).
        match c[3].chars().next().unwrap_or('d') {
            u @ ('d' | 'w') => {
                let span = if u == 'd' { Duration::try_days(n as i64) } else { Duration::try_weeks(n as i64) }?;
                if back { today.checked_sub_signed(span) } else { today.checked_add_signed(span) }?
            }
            u => {
                let m = Months::new(if u == 'm' { n } else { n.checked_mul(12)? });
                if back { today.checked_sub_months(m) } else { today.checked_add_months(m) }?
            }
        }
    } else if let Some(c) = Regex::new(r"^([+-])(\d*)([a-z]+)$").unwrap().captures(first).filter(|c| weekday(&c[3]).is_some()) {
        // org's "+2tue" (the 2nd Tuesday from today), "-wed" (the last Wednesday before today)
        let n = if c[2].is_empty() { 1 } else { c[2].parse::<i64>().ok()?.max(1) };
        let (wd, extra) = (weekday(&c[3])?, Duration::try_weeks(n - 1)?);
        if &c[1] == "+" {
            coming(today, wd).checked_add_signed(extra)?
        } else {
            (today - Duration::days((today.weekday().num_days_from_monday() as i64 - wd.num_days_from_monday() as i64 - 1).rem_euclid(7) + 1)).checked_sub_signed(extra)?
        }
    } else if let Some(wd) = weekday(first) {
        coming(today, wd)
    } else if let Ok(d) = first.parse::<NaiveDate>() {
        d
    } else if let Some((m, d)) = first.split_once('-').and_then(|(m, d)| Some((m.parse().ok()?, d.parse().ok()?))) {
        (0..9).find_map(|k| NaiveDate::from_ymd_opt(today.year() + k, m, d).filter(|x| *x >= today))? // next one, leap day included
    } else if let Ok(day) = first.parse::<u32>() {
        (0..14).find_map(|k| {
            let m = today.with_day(1)?.checked_add_months(Months::new(k))?;
            m.with_day(day).filter(|x| *x >= today)
        })?
    } else {
        return None;
    };
    Some((date, time, rep, warn))
}

/// "mon".."sun" (or a word of letters starting with one, as `read_date` always took; "mon+1" is no weekday).
fn weekday(w: &str) -> Option<Weekday> {
    let i = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().position(|d| w.starts_with(d))?;
    if !w.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Weekday::try_from(i as u8).ok()
}

/// The first WD after TODAY (today+1..today+7).
fn coming(today: NaiveDate, wd: Weekday) -> NaiveDate {
    today + Duration::days((wd.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64 + 6).rem_euclid(7) + 1)
}

/// Leading words rewritten to what `read_date` reads, the rest kept: "in N day(s)|week(s)|
/// month(s)|year(s)" -> "+N<unit>"; "next <weekday>" (the coming one + 7 days), "this <weekday>" (the coming one), "next year" (Jan 1), "eoy"/"end of year" (Dec 31), "next week" (its first
/// day), "next month" (the 1st), "eow"/"end of week", "eom"/"end of month", "jun 5"/"5 june 2027"
/// (no year: the next one on or after today) -> an ISO date. "3 pm" is joined to "3pm" anywhere.
fn date_words(input: &str, today: NaiveDate, ws: Weekday) -> String {
    let mut words: Vec<String> = vec![];
    for x in input.split_whitespace() {
        match words.last_mut() {
            Some(p) if ["am", "pm"].contains(&x.to_lowercase().as_str()) && TIME12.is_match(p) => p.push_str(x),
            _ => words.push(x.to_string()),
        }
    }
    let lower: Vec<String> = words.iter().map(|x| x.to_lowercase()).collect();
    let w: Vec<&str> = lower.iter().map(String::as_str).collect();
    let week = today - Duration::days((today.weekday().num_days_from_monday() as i64 - ws.num_days_from_monday() as i64).rem_euclid(7));
    let month = today.with_day(1).unwrap() + Months::new(1);
    let (head, n) = if let Some((m, d, y, n)) = month_day(&w) {
        let date = match y {
            Some(y) => NaiveDate::from_ymd_opt(y, m, d),
            None => (0..2).find_map(|k| NaiveDate::from_ymd_opt(today.year() + k, m, d).filter(|x| *x >= today)),
        };
        match date {
            Some(d) => (d.to_string(), n),
            None => return words.join(" "), // "feb 30": the month word is then rejected
        }
    } else {
        match w.as_slice() {
            ["in", n, unit, ..] if n.bytes().all(|b| b.is_ascii_digit()) => {
                match ["day", "week", "month", "year"].iter().find(|u| *unit == **u || unit.strip_suffix('s') == Some(**u)) {
                    Some(u) => (format!("+{n}{}", &u[..1]), 3),
                    None => return words.join(" "),
                }
            }
            ["next", "year", ..] => (format!("{}-01-01", today.year() + 1), 2),
            ["eoy", ..] => (format!("{}-12-31", today.year()), 1),
            ["end", "of", "year", ..] => (format!("{}-12-31", today.year()), 3),
            ["this", d, ..] if weekday(d).is_some() => (coming(today, weekday(d).unwrap()).to_string(), 2),
            ["next", "week", ..] => ((week + Duration::days(7)).to_string(), 2),
            ["next", "month", ..] => (month.to_string(), 2),
            ["next", d, ..] if weekday(d).is_some() => ((coming(today, weekday(d).unwrap()) + Duration::days(7)).to_string(), 2),
            ["eow", ..] => ((week + Duration::days(6)).to_string(), 1),
            ["end", "of", "week", ..] => ((week + Duration::days(6)).to_string(), 3),
            ["eom", ..] => ((month - Duration::days(1)).to_string(), 1),
            ["end", "of", "month", ..] => ((month - Duration::days(1)).to_string(), 3),
            _ => return words.join(" "),
        }
    };
    std::iter::once(head).chain(words.into_iter().skip(n)).collect::<Vec<_>>().join(" ")
}

/// An hour that takes "am"/"pm": "3", "12", "3:30".
static TIME12: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([1-9]|1[0-2])(:\d{2})?$").unwrap());

/// Leading "jun 5", "5 june", "june 5th, 2027" in lowercase words W (month name of 3+ letters):
/// (month, day, year, words used).
pub(crate) fn month_day(w: &[&str]) -> Option<(u32, u32, Option<i32>, usize)> {
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let month = |s: &str| {
        let s = s.trim_end_matches('.');
        (s.len() >= 3).then(|| MONTHS.iter().position(|m| m.starts_with(s)))?.map(|i| i as u32 + 1)
    };
    let day = |s: &str| {
        let s = s.trim_end_matches(',');
        let s = ["st", "nd", "rd", "th"].iter().find_map(|x| s.strip_suffix(x)).unwrap_or(s);
        ((1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok())?.filter(|d| (1..=31).contains(d))
    };
    let [a, b, ..] = w else { return None };
    let (m, d) = match (month(a), day(b)) {
        (Some(m), Some(d)) => (m, d),
        _ => (month(b)?, day(a)?),
    };
    let y = w.get(2).filter(|y| y.len() == 4).and_then(|y| y.parse::<i32>().ok());
    Some((m, d, y, 2 + y.is_some() as usize))
}

/// `read_date` for past days: a bare weekday name is the latest such day before today
/// (a name equal to today's weekday is 7 days back), a month and day without a year the latest
/// one on or before today (likewise "MM-DD" and a bare day of month), `yesterday` works, and a future date is rejected.
pub fn read_past_date(input: &str, today: NaiveDate) -> Option<When> {
    let first = input.split_whitespace().next().unwrap_or("").to_lowercase();
    if ["next", "this", "in", "eow", "eom", "eoy", "end"].contains(&first.as_str()) {
        return None; // future words
    }
    let lower = input.to_lowercase();
    let md = month_day(&lower.split_whitespace().collect::<Vec<_>>());
    // "MM-DD" / a bare day of month: the latest such date on or before today.
    let num = |s: &str| (1..=2).contains(&s.len()).then(|| s.parse::<u32>().ok()).flatten();
    let target = match first.split_once('-') {
        Some((m, d)) => num(m).zip(num(d)).map(|(m, d)| (Some(m), d)),
        None => num(&first).map(|d| (None, d)),
    }
    .filter(|_| !matches!(lower.split_whitespace().nth(1), Some("am" | "pm"))); // "5 pm" is a time, not the 5th
    if let (Some((m, d)), None) = (target, md) {
        let first_of_month = today.with_day(1)?;
        let date = (0..96u32).find_map(|k| match m {
            Some(m) => NaiveDate::from_ymd_opt(today.year() - k as i32, m, d),
            None => first_of_month.checked_sub_months(Months::new(k))?.with_day(d),
        }.filter(|x| *x <= today))?;
        let rest = input.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
        return read_date(&format!("{date} {rest}"), today);
    }
    if let Some((m, d, None, n)) = md {
        let date = (0..2).find_map(|k| NaiveDate::from_ymd_opt(today.year() - k, m, d).filter(|x| *x <= today))?;
        let rest = input.split_whitespace().skip(n).collect::<Vec<_>>().join(" ");
        let r = read_date(&format!("{date} {rest}"), today)?;
        return (r.0 <= today).then_some(r);
    }
    let input = if first == "yesterday" { input.to_lowercase().replacen("yesterday", "-1d", 1) } else { input.to_string() };
    let mut r = read_date(&input, today)?;
    if first.starts_with(|c: char| c.is_ascii_alphabetic()) && md.is_none() && first != "today" && first != "tomorrow" && first != "yesterday" {
        r.0 -= Duration::days(7); // read_date walked forward to today+1..today+7
        if r.0 >= today {
            r.0 -= Duration::days(7);
        }
    }
    (r.0 <= today).then_some(r)
}

/// A date input as `read_date` reads it: date, time, repeater, warning cookie.
pub type When = (NaiveDate, Option<String>, Option<String>, Option<String>);

/// "9:30" -> "09:30", "9:00-10:30" -> "09:00-10:30", "3pm" -> "15:00", "9am-10:30am", "noon";
/// None unless every part is a valid clock time.
fn norm_time(t: &str) -> Option<String> {
    let t = t.to_lowercase();
    let one = |s: &str| {
        if s == "noon" {
            return Some("12:00".to_string());
        }
        let (s, pm) = match (s.strip_suffix("am"), s.strip_suffix("pm")) {
            (Some(s), _) => (s, Some(false)),
            (_, Some(s)) => (s, Some(true)),
            _ => (s, None),
        };
        if pm.is_some() && !TIME12.is_match(s) {
            return None;
        }
        let (h, m) = s.split_once(':').or(pm.map(|_| (s, "00")))?;
        let ok = |p: &str, max: u32| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok_and(|n| n <= max);
        let h: u32 = (ok(h, 23) && m.len() == 2 && ok(m, 59)).then(|| h.parse().unwrap())?;
        Some(format!("{:02}:{m}", pm.map_or(h, |pm| h % 12 + if pm { 12 } else { 0 })))
    };
    match t.split_once('-') {
        Some((a, b)) => Some(format!("{}-{}", one(a)?, one(b)?)),
        None => one(&t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw() -> Kw {
        Kw { todo: vec!["TODO".into(), "NEXT".into()], done: vec!["DONE".into()] }
    }
    fn at() -> NaiveDateTime {
        d("2026-10-02").and_hms_opt(14, 30, 0).unwrap()
    }
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    const DOC: &str = ":PROPERTIES:\n:ID: file-1\n:END:\n#+title: My Note\n#+category: Work\n\
* TODO [#A] Write report :work:urgent:\nSCHEDULED: <2026-10-01 Thu> DEADLINE: <2026-10-05 Mon 10:00>\n:PROPERTIES:\n:ID: h-1\n:END:\nSee [[id:other][Other]] and [[file:b.org]].\n\
** NEXT Sub\n:PROPERTIES:\n:CATEGORY: Sub\n:END:\n*** DONE Deep\n* Meeting\n<2026-10-03 Sat 14:00>\n* TODO Water plants\nSCHEDULED: <2026-09-28 Mon +1w>\n";

    #[test]
    fn birthday_values_and_leap_day() {
        assert_eq!(parse_birthday("1984-03-12"), Some((Some(1984), 3, 12)));
        assert_eq!(parse_birthday(" --03-12 "), Some((None, 3, 12)));
        assert_eq!(parse_birthday("--02-29"), Some((None, 2, 29)));
        assert_eq!(parse_birthday("1983-02-29"), None);
        for bad in ["", "1984-13-01", "03-12", "--3-x", "soon"] {
            assert_eq!(parse_birthday(bad), None, "{bad}");
        }
        assert_eq!(birthday_on(2027, 2, 29), d("2027-02-28"));
        assert_eq!(birthday_on(2028, 2, 29), d("2028-02-29"));
    }

    #[test]
    fn birthdays_on_the_day_and_ahead() {
        let doc = "* Anna Svensson :@anna:\n:PROPERTIES:\n:BIRTHDAY: 1984-10-05\n:END:\n\
                   * Bob :@bob:friend:\n:PROPERTIES:\n:BIRTHDAY: --10-02\n:END:\n\
                   * Lunch :@anna:@bob:\n:PROPERTIES:\n:BIRTHDAY: 2000-10-03\n:END:\n\
                   * TODO Anna again :@Anna:\n:PROPERTIES:\n:BIRTHDAY: 1984-10-05\n:END:\n\
                   * Leap :@lea:\n:PROPERTIES:\n:BIRTHDAY: 2004-02-29\n:END:\n\
                   * Bad :@x:\n:PROPERTIES:\n:BIRTHDAY: 2004-02-30\n:END:\n\
                   * Old :@old:ARCHIVE:\n:PROPERTIES:\n:BIRTHDAY: --10-02\n:END:\n";
        let note = "#+title: Carl\n#+filetags: :@carl:\n:PROPERTIES:\n:BIRTHDAY: 1990-01-01\n:END:\n";
        let fs = [Arc::new(parse(Path::new("/n/p.org"), doc, &kw())), Arc::new(parse(Path::new("/n/carl.org"), note, &kw()))];
        let show = |v: Vec<Item>| v.iter().map(|i| format!("{} {} {} {}", i.date, i.title, i.label, i.tags.join(","))).collect::<Vec<_>>();
        let today = d("2026-10-02");
        // Day view, default lead: Bob today (no year), Anna's heads-up; the meeting with two people and the archived one don't count.
        assert_eq!(show(birthdays(&fs, today, 1, today, 3)), ["2026-10-02 Anna Svensson Turns 42 in 3d @anna", "2026-10-02 Bob Birthday @bob"]);
        // Lead 0: only on the day.
        assert_eq!(show(birthdays(&fs, today, 1, today, 0)), ["2026-10-02 Bob Birthday @bob"]);
        // The week: Anna on her day too (once, though two headings carry it); not a task.
        let wk = birthdays(&fs, today, 7, today, 3);
        assert_eq!(show(wk.clone())[1..], ["2026-10-02 Bob Birthday @bob", "2026-10-05 Anna Svensson Turns 42 @anna"]);
        assert!(wk.iter().all(|i| i.kind == "birthday" && i.keyword.is_none() && i.priority.is_none() && i.effort.is_none()));
        // A heads-up across New Year, from a note's FILETAGS; and only when today is in range.
        let nye = d("2026-12-30");
        assert_eq!(show(birthdays(&fs, nye, 1, nye, 3)), ["2026-12-30 Carl Turns 37 in 2d @carl"]);
        assert!(birthdays(&fs, d("2027-01-02"), 1, nye, 3).is_empty());
        // Feb 29 on Feb 28 in a non-leap year.
        let feb = d("2027-02-28");
        assert_eq!(show(birthdays(&fs, feb, 1, feb, 0)), ["2027-02-28 Leap Turns 23 @lea"]);
    }

    #[test]
    fn anniversaries_next_to_birthdays() {
        let doc = "* Anna :@anna:\n:PROPERTIES:\n:BIRTHDAY: 1984-10-05\n:ANNIVERSARY: 2021-10-05\n:END:\n\
                   * Bob :@bob:\n:PROPERTIES:\n:ANNIVERSARY: --10-03\n:END:\n\
                   * Anna and Ed :@anna:@ed:\n:PROPERTIES:\n:ANNIVERSARY: 2000-10-03\n:END:\n\
                   * Lea :@lea:\n:PROPERTIES:\n:ANNIVERSARY: 2024-02-29\n:END:\n\
                   * Fresh :@fresh:\n:PROPERTIES:\n:ANNIVERSARY: 2026-10-04\n:END:\n";
        let note = "#+title: Carl\n#+filetags: :@carl:\n:PROPERTIES:\n:anniversary: 2025-10-02\n:END:\n";
        let fs = [Arc::new(parse(Path::new("/n/p.org"), doc, &kw())), Arc::new(parse(Path::new("/n/carl.org"), note, &kw()))];
        let show = |v: Vec<Item>| v.iter().map(|i| format!("{} {} {}", i.date, i.title, i.label)).collect::<Vec<_>>();
        let today = d("2026-10-02");
        // Both on Anna's day (the same date doesn't dedupe them); year-less Bob; a two-person heading doesn't count; no "0 years".
        let wk = birthdays(&fs, today, 7, today, 0);
        assert_eq!(show(wk.clone()), ["2026-10-02 Carl Anniversary: 1 year", "2026-10-03 Bob Anniversary", "2026-10-04 Fresh Anniversary",
            "2026-10-05 Anna Turns 42", "2026-10-05 Anna Anniversary: 5 years"]);
        assert!(wk.iter().all(|i| i.kind == "birthday"));
        // The heads-up uses the same lead days.
        assert_eq!(show(birthdays(&fs, today, 1, today, 1)), ["2026-10-02 Bob Anniversary in 1d", "2026-10-02 Carl Anniversary: 1 year"]);
        // Feb 29 on Feb 28 in a non-leap year.
        let feb = d("2027-02-28");
        assert_eq!(show(birthdays(&fs, feb, 1, feb, 0)), ["2027-02-28 Lea Anniversary: 3 years"]);
    }

    #[test]
    fn scan_records_mtime() {
        let dir = std::env::temp_dir().join(format!("margin-scan-mtime-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.org");
        std::fs::write(&p, "* a\n").unwrap();
        let cache = Cache::default();
        let m1 = std::fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(scan(&dir, &kw(), &cache)[0].mtime, Some(m1));
        let m2 = m1 + std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(m2).unwrap();
        assert_eq!(scan(&dir, &kw(), &cache)[0].mtime, Some(m2));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn scan_shares_concurrent_and_sees_writes() {
        let dir = std::env::temp_dir().join(format!("margin-scan-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.org");
        std::fs::write(&p, "* TODO a\n").unwrap();
        let cache = Cache::default();
        let k = kw();
        let titles = |v: Vec<Arc<OrgFile>>| v.iter().flat_map(|f| f.headlines.iter().map(|h| h.title.clone())).collect::<Vec<_>>();
        std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| titles(scan(&dir, &k, &cache)))).collect();
            for h in hs {
                assert_eq!(h.join().unwrap(), ["a"]);
            }
        });
        // A write between scans is seen, even with a different size and the same-second mtime.
        std::fs::write(&p, "* TODO a\n* TODO b\n").unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(titles(scan(&dir, &k, &cache)), ["a", "b"]);
        // A different dir never reuses the last result.
        let other = dir.join("sub");
        std::fs::create_dir_all(&other).unwrap();
        assert!(scan(&other, &k, &cache).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn goals_progress() {
        let doc = "* Launch :GOAL:\n:PROPERTIES:\n:TARGET: 2026-11-01\n:END:\n** DONE a\n** DONE b\n** TODO c\n\
                   ** Sub :GOAL:\n*** DONE d\n*** CANCELLED e\n*** plain\n* Late :GOAL:\nDEADLINE: <2026-10-01 Thu>\n** TODO x\n\
                   * Empty :GOAL:\n* Bad :GOAL:\n:PROPERTIES:\n:TARGET: someday\n:END:\n** DONE y\n\
                   * Old :GOAL:ARCHIVE:\n** TODO z\n* Other\n** TODO w\n";
        let kw = Kw { done: vec!["DONE".into(), "CANCELLED".into()], ..kw() };
        let f = Arc::new(parse(Path::new("/n/g.org"), doc, &kw));
        let g: Vec<_> = goals(&[f], &kw, d("2026-10-24"), &|_, t| (t == "a" || t == "d").then_some(30)).into_iter().map(|g| (g.title, g.done, g.total, g.percent, g.days_left, g.bad_target, g.spent)).collect();
        let want = [("Late", 0, 1, Some(0), Some(-23), false, 0), ("Launch", 3, 4, Some(75), Some(8), false, 60), ("Sub", 1, 1, Some(100), None, false, 30),
                    ("Empty", 0, 0, None, None, false, 0), ("Bad", 1, 1, Some(100), None, true, 0)];
        assert_eq!(g, want.map(|(t, d, n, p, l, b, s)| (t.to_string(), d, n, p, l, b, s)));
    }

    #[test]
    fn goals_date_forms() {
        let doc = "* A :GOAL:\n:PROPERTIES:\n:TARGET: <2026-11-01 Sun>\n:START: [2026-10-01 Thu 09:00]\n:END:\n** TODO t\n\
                   * B :GOAL:\n:PROPERTIES:\n:TARGET: [2026-11-01]\n:END:\n* C :GOAL:\n:PROPERTIES:\n:TARGET: 2026-11-01x\n:END:\n* D :GOAL:\n:PROPERTIES:\n:TARGET: <someday>\n:END:\n";
        let kw = kw();
        let f = Arc::new(parse(Path::new("/n/g.org"), doc, &kw));
        let g: Vec<_> = goals(&[f], &kw, d("2026-10-24"), &|_, _| None).into_iter().map(|g| (g.title, g.days_left, g.bad_target, g.status.is_some())).collect();
        let t = |s: &str, l, b, st| (s.to_string(), l, b, st);
        assert_eq!(g, [t("A", Some(8), false, true), t("B", Some(8), false, false), t("C", None, true, false), t("D", None, true, false)]);
    }

    #[test]
    fn goals_linked_tasks() {
        let a = "* Launch :GOAL:\n:PROPERTIES:\n:ID: g1\n:END:\n** DONE in [[id:g1][me]]\n* Other :GOAL:\n:PROPERTIES:\n:ID: g2\n:END:\n** TODO own\n";
        let b = "* DONE linked in title [[id:g1]]\n* TODO body link\nsee [[id:g1]] and again [[id:g1]]\n* TODO to other\nsee [[id:g2]]\n\
                 * CANCELLED dropped [[id:g1]]\n* TODO parent\n** plain child [[id:g1]]\n* TODO archived :ARCHIVE:\n[[id:g1]]\n* Note [[id:g1]]\n";
        let kw = Kw { done: vec!["DONE".into(), "CANCELLED".into()], ..kw() };
        let fs = [Arc::new(parse(Path::new("/n/a.org"), a, &kw)), Arc::new(parse(Path::new("/n/b.org"), b, &kw))];
        let g: Vec<_> = goals(&fs, &kw, d("2026-10-24"), &|_, _| None).into_iter().map(|g| (g.title, g.done, g.total)).collect();
        assert_eq!(g, [("Launch".to_string(), 2, 3), ("Other".to_string(), 0, 2)]);
    }

    #[test]
    fn waiting_lists_wait_tasks_by_who_then_oldest() {
        let kw = Kw { todo: vec!["TODO".into(), "WAITING".into()], ..kw() };
        assert_eq!(wait_kw(&kw), Some("WAITING"));
        assert_eq!(wait_kw(&self::kw()), None);
        let p = |who: &str, since: &str| format!(":PROPERTIES:\n:WAITING_ON: {who}\n:WAITING_SINCE: {since}\n:END:\n");
        let a = format!("* WAITING new\n{}* WAITING old\n{}* WAITING bare\n* TODO other\n{}* WAITING bob\n{}* DONE gone\n{}",
            p("@anna", "[2026-10-20 Tue]"), p("@Anna", "[2026-10-01 Thu]"), p("@anna", "[2026-01-01]"), p("Bob", "junk"), p("@anna", "[2026-01-01]"));
        let fs = [Arc::new(parse(Path::new("/n/a.org"), &a, &kw))];
        let w: Vec<_> = waiting(&fs, &kw, d("2026-10-27")).into_iter().map(|w| (w.item.title, w.who, w.since)).collect();
        let s = |x: &str| Some(x.to_string());
        assert_eq!(w, [("old".into(), s("@Anna"), Some(d("2026-10-01"))), ("new".into(), s("@anna"), Some(d("2026-10-20"))), ("bob".into(), s("Bob"), None), ("bare".into(), None, None)]);
        assert!(waiting(&fs, &self::kw(), d("2026-10-27")).is_empty());
    }

    #[test]
    fn goal_status_table() {
        use GoalStatus::*;
        let (s, t) = (Some(d("2026-10-01")), Some(d("2026-10-31")));
        // (start, target, today, done, total)
        let rows = [
            (s, t, "2026-10-16", 1, 2, Some(OnTrack)),  // half way, half done
            (s, t, "2026-10-16", 0, 2, Some(AtRisk)),
            (s, t, "2026-10-16", 4, 10, Some(OnTrack)), // 10 points behind is still fine
            (s, t, "2026-10-25", 1, 2, Some(AtRisk)),
            (s, t, "2026-09-01", 0, 2, Some(OnTrack)),  // not started yet
            (s, t, "2026-11-30", 1, 2, Some(AtRisk)),   // past the target
            (s, t, "2026-11-30", 2, 2, Some(OnTrack)),
            (s, t, "2026-10-16", 0, 0, None),
            (None, t, "2026-10-16", 0, 2, None),
            (s, None, "2026-10-16", 0, 2, None),
            (t, s, "2026-10-16", 0, 2, None),           // start after target
            (s, s, "2026-10-16", 0, 2, None),
        ];
        for (st, tg, today, done, total, want) in rows {
            assert_eq!(goal_status(st, tg, d(today), done, total), want, "{st:?} {tg:?} {today} {done}/{total}");
        }
        let doc = "* A :GOAL:\n:PROPERTIES:\n:START: 2026-10-01\n:TARGET: 2026-10-31\n:END:\n** TODO x\n* B :GOAL:\n:PROPERTIES:\n:START: nope\n:TARGET: 2026-10-31\n:END:\n** TODO x\n";
        let f = Arc::new(parse(Path::new("/n/s.org"), doc, &kw()));
        let g: Vec<_> = goals(&[f], &kw(), d("2026-10-25"), &|_, _| None).into_iter().map(|g| (g.title, g.status)).collect();
        assert_eq!(g, [("A".to_string(), Some(AtRisk)), ("B".to_string(), None)]);
    }

    #[test]
    fn someday_own_inherited_and_filetags() {
        let f = parse(Path::new("/n/s.org"), "* TODO Park :SomeDay:\n* TODO Proj :someday:\n** TODO child\n* TODO Live\n", &kw());
        assert_eq!(f.headlines.iter().map(Headline::someday).collect::<Vec<_>>(), [true, true, true, false]);
        let g = parse(Path::new("/n/p.org"), "#+filetags: :someday:\n* TODO Whole file\n", &kw());
        assert!(g.headlines[0].someday());
        // agenda() keeps them (reminders); only the view commands filter.
        let h = Arc::new(parse(Path::new("/n/d.org"), "* TODO Due :someday:\nDEADLINE: <2026-10-05 Mon>\n", &kw()));
        assert_eq!(agenda(&[h], &kw(), d("2026-10-05"), 1, d("2026-10-05")).len(), 1);
    }

    #[test]
    fn stuck_projects() {
        let doc = "* TODO Stuck\n** TODO a\n** DONE b\n\
* TODO Scheduled\n** TODO a\nSCHEDULED: <2026-10-05 Mon>\n\
* TODO Due\n** TODO a\nDEADLINE: <2026-10-05 Mon>\n\
* TODO Next\n** TODO a\n*** NEXT b\n\
* TODO Finished\n** DONE a\n\
* DONE Closed\n** TODO a\n\
* Inbox\n** TODO a\n\
* TODO Outer\n** TODO Inner\n*** TODO a\n** TODO b\n\
* TODO Moving\n** TODO Inner2\n*** TODO a\n** TODO b\nSCHEDULED: <2026-10-05 Mon>\n\
* TODO Old :ARCHIVE:\n** TODO a\n\
* TODO Parked :someday:\n** TODO a\n\
* TODO Idea\n** TODO a :someday:\n\
* TODO Leaf\n";
        let f = Arc::new(parse(Path::new("/n/x.org"), doc, &kw()));
        let got: Vec<_> = stuck(&[f], &kw(), &["NEXT".into()]).into_iter().map(|s| (s.title, s.open)).collect();
        let want: Vec<(String, usize)> = [("Stuck", 1), ("Inner", 1), ("Inner2", 1)].iter().map(|(t, n)| (t.to_string(), *n)).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn blocked_tasks() {
        let p = |s: &str| ":PROPERTIES:\n".to_string() + s + "\n:END:\n";
        let a = format!(
            "* Move flat\n{}** DONE Find flat\n** TODO Book van\n** Notes\n** TODO Pack\n*** TODO Wrap plates\n** TODO Hand over keys\n\
* Nested\n{}** TODO Phase 1\n{}*** TODO Step a\n*** TODO Step b\n** TODO Phase 2\n*** TODO Step c\n\
* TODO Waiting\n{}* TODO Free\n{}* TODO Cyc A\n{}* TODO Cyc B\n{}",
            p(":ORDERED: t"), p(":ORDERED: t"), p(":ORDERED: t"), p(":BLOCKER: [[id:dep][the dep]] missing-id"), p(":BLOCKER: done-id nope"),
            p(":ID: ca\n:BLOCKER: cb"), p(":ID: cb\n:BLOCKER: ca"),
        );
        let b = format!("* TODO Dep\n{}* DONE Done one\n{}", p(":ID: dep"), p(":ID: done-id"));
        let files = [Arc::new(parse(Path::new("/n/a.org"), &a, &kw())), Arc::new(parse(Path::new("/n/b.org"), &b, &kw()))];
        let h = &files[0].headlines;
        assert_eq!((h[0].ordered, h[1].ordered, &h[13].blockers), (true, false, &vec!["dep".to_string(), "missing-id".into()]));
        let h_at = |files: &[Arc<OrgFile>], t: &str| files.iter().flat_map(|f| f.headlines.iter().map(move |h| (f, h))).find(|(_, h)| h.title == t).map(|(f, h)| (f.path.clone(), h.line)).unwrap();
        let t = d("2026-10-02");
        let titles = |q: &str| {
            let bl = blocked(&files, &kw());
            let (f, _) = query(q, t, &kw(), |_| None, move |o, h| bl.contains_key(&(o.path.clone(), h.line))).unwrap();
            let mut v: Vec<_> = todos(&files, &kw(), false, f, t).into_iter().map(|i| (i.title, i.blocked)).collect();
            v.sort();
            v
        };
        let names = |v: Vec<(String, bool)>| v.into_iter().map(|(t, _)| t).collect::<Vec<_>>().join(", ");
        // Ordered siblings (non-tasks and DONE ones don't count), nested orderings, a blocker in another file.
        assert_eq!(names(titles("blocked:yes")), "Hand over keys, Pack, Phase 2, Step b, Step c, Waiting, Wrap plates");
        // A DONE or unknown blocker, and a cycle, block nothing.
        assert_eq!(names(titles("blocked:no")), "Book van, Cyc A, Cyc B, Dep, Free, Phase 1, Step a");
        assert!(titles("").iter().all(|(t, b)| *b == names(titles("blocked:yes")).split(", ").any(|x| x == t)), "Item.blocked disagrees");
        // The task each waits on: first open earlier sibling, inherited from the waiting ancestor, or the id target (any file).
        let by = |t: &str| {
            let (p, l) = h_at(&files, t);
            blocked(&files, &kw()).remove(&(p, l)).map(|b| (b.title, b.path.to_string_lossy().into_owned()))
        };
        assert_eq!(by("Hand over keys"), Some(("Book van".into(), "/n/a.org".into())));
        assert_eq!(by("Wrap plates"), Some(("Book van".into(), "/n/a.org".into()))); // via Pack
        assert_eq!(by("Step b"), Some(("Step a".into(), "/n/a.org".into())));
        assert_eq!(by("Step c"), Some(("Phase 1".into(), "/n/a.org".into()))); // Phase 2 waits on Phase 1
        assert_eq!(by("Waiting"), Some(("Dep".into(), "/n/b.org".into())));
        assert!(query("blocked:maybe", t, &kw(), |_| None, |_, _| false).is_err());
    }

    #[test]
    fn duplicate_body_drops_ids_and_title() {
        let b = duplicate_body(DOC);
        assert!(!b.contains(":ID:") && !b.to_lowercase().contains("#+title") && !b.contains("file-1"));
        assert!(b.starts_with("#+category: Work\n* TODO [#A] Write report"), "{b}");
        assert!(b.contains("[[id:other][Other]]") && b.contains(":CATEGORY: Sub"));
        let b = duplicate_body(":PROPERTIES:\n:ID: x\n:ROAM_ALIASES: a\n:END:\n#+TITLE: T\n#+filetags: :a:\ntext\n");
        assert_eq!(b, "#+filetags: :a:\ntext\n");
    }

    #[test]
    fn effort_parses_org_durations() {
        for (s, m) in [("1:30", Some(90)), ("0:30", Some(30)), ("2h", Some(120)), ("45min", Some(45)), ("45m", Some(45)), ("1h 30min", Some(90)), ("20", Some(20)), (" 2H ", Some(120))] {
            assert_eq!(parse_effort(s), m, "{s}");
        }
        for s in ["", "soon", "1:3", "h", "1.5h"] {
            assert_eq!(parse_effort(s), None, "{s}");
        }
        let f = parse(Path::new("/n/x.org"), "* TODO A\n:PROPERTIES:\n:Effort: 0:30\n:END:\n* TODO B\n:PROPERTIES:\n:EFFORT: later\n:END:\n", &kw());
        assert_eq!(f.headlines.iter().map(|h| h.effort).collect::<Vec<_>>(), [Some(30), None]);
    }

    #[test]
    fn set_file_prop_writes_the_top_drawer() {
        let t = ":PROPERTIES:\n:ID:       x\n:END:\n#+title: D\n\n* 09:00 hi\n:PROPERTIES:\n:MOOD: 1\n:END:\n";
        let a = set_file_prop(t, "mood", "4").unwrap();
        assert_eq!(a, t.replacen(":END:", ":MOOD: 4\n:END:", 1));
        let b = set_file_prop(&a, " Mood ", " 5 ").unwrap();
        assert_eq!(b, a.replace(":MOOD: 4", ":MOOD: 5"));
        assert_eq!(b.matches(":MOOD:").count(), 2); // the entry's own drawer is untouched
        assert_eq!(set_file_prop("#+title: D\n", "sleep time", "7").unwrap(), ":PROPERTIES:\n:SLEEP_TIME: 7\n:END:\n#+title: D\n");
        assert!(set_file_prop(t, "a:b", "1").is_err() && set_file_prop(t, " ", "1").is_err());
    }

    #[test]
    fn set_effort_edits_the_drawer() {
        let sched = "* TODO A\nSCHEDULED: <2026-10-02 Fri>\nbody\n";
        let set = set_effort(sched, 0, Some(90));
        assert_eq!(set, "* TODO A\nSCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:EFFORT: 1:30\n:END:\nbody\n");
        assert_eq!(parse(Path::new("/x.org"), &set, &kw()).headlines[0].effort, Some(90)); // round-trip
        assert_eq!(set_effort(&set, 2, Some(30)), set.replace("1:30", "0:30"));
        // Removing the last property drops the drawer.
        assert_eq!(set_effort(&set, 0, None), sched);
        // An existing drawer: added at its end; removal keeps :ID:.
        let id = "* A\n:PROPERTIES:\n:ID: x\n:END:\n* B\n";
        let with = set_effort(id, 0, Some(240));
        assert_eq!(with, "* A\n:PROPERTIES:\n:ID: x\n:EFFORT: 4:00\n:END:\n* B\n");
        assert_eq!(set_effort(&with, 0, None), id);
        assert_eq!(set_effort("* A\n", 0, None), "* A\n");
        // An empty drawer stays; an unclosed one is left alone.
        assert_eq!(set_effort("* A\n:PROPERTIES:\n:END:\n", 0, None), "* A\n:PROPERTIES:\n:END:\n");
        assert_eq!(set_effort("* A\n:PROPERTIES:\n* B\n", 0, Some(15)), "* A\n:PROPERTIES:\n* B\n");
    }

    #[test]
    fn set_file_prop_edge_cases() {
        assert!(set_file_prop(":PROPERTIES:\n:A: 1\n* H\n", "b", "2").is_err());
        assert_eq!(set_file_prop("#+title: D\n* H\n", "k", "v").unwrap(), ":PROPERTIES:\n:K: v\n:END:\n#+title: D\n* H\n");
    }

    #[test]
    fn file_props_reads_back_what_set_file_prop_wrote() {
        let mut t = "#+title: 2026-10-23\n\n* 09:00 hi\n:PROPERTIES:\n:MOOD: 1\n:END:\n".to_string();
        assert_eq!(file_props(&t), []); // a heading's drawer is not the file's
        for (k, v) in [("mood", "4"), ("Sleep time", " 7,5 "), ("mood", "5")] {
            t = set_file_prop(&t, k, v).unwrap();
        }
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(file_props(&t), [s("MOOD", "5"), s("SLEEP_TIME", "7,5")]);
        assert_eq!(file_props(":properties:\n:id: x\n:Mood: 3\n:end:\n"), [s("ID", "x"), s("MOOD", "3")]);
        assert_eq!(file_props(":PROPERTIES:\n:MOOD: 3\n* H\n"), []); // unclosed
    }

    #[test]
    fn metric_trend_summarises_and_splits_by_expected_hours() {
        let day = |date: &str, props: &[(&str, &str)], hours: f64, expected: f64| MetricDay {
            date: d(date), props: props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), hours, expected,
        };
        let days = [
            day("2026-10-17", &[("MOOD", "2"), ("SLEEP_TIME", "6,5")], 3.0, 0.0), // Saturday: in neither half
            day("2026-10-19", &[("MOOD", "3")], 9.0, 8.0),                         // long day
            day("2026-10-20", &[("MOOD", "meh")], 9.0, 8.0),                       // not a number
            day("2026-10-21", &[], 5.0, 8.0),                                      // hours, no journal
            day("2026-10-22", &[("MOOD", "5"), ("SLEEP_TIME", "8")], 6.0, 8.0),    // short day
        ];
        let t = metric_trend(&days, &["mood".into(), "sleep time".into(), "energy".into()]);
        assert_eq!(t.days.iter().map(|r| r.values.clone()).collect::<Vec<_>>(), [
            vec![Some(2.0), Some(6.5), None], vec![Some(3.0), None, None], vec![None; 3], vec![None; 3], vec![Some(5.0), Some(8.0), None],
        ]);
        assert_eq!((t.days[3].date.as_str(), t.days[3].hours), ("2026-10-21", 5.0));
        let mood = &t.stats[0];
        assert_eq!((mood.name.as_str(), mood.n, mood.min, mood.max, mood.latest), ("mood", 3, Some(2.0), Some(5.0), Some(5.0)));
        assert!((mood.mean.unwrap() - 10.0 / 3.0).abs() < 1e-9);
        assert_eq!((mood.long, mood.rest), (Some(3.0), Some(5.0)));
        assert_eq!((t.stats[1].n, t.stats[1].long, t.stats[1].rest), (2, None, Some(8.0)));
        assert_eq!(t.stats[2], MetricStat { name: "energy".into(), n: 0, min: None, max: None, mean: None, latest: None, long: None, rest: None });
        assert_eq!(metric_trend(&[], &["mood".into()]).stats[0].n, 0);
    }

    #[test]
    fn set_prop_adds_updates_and_removes_keys() {
        let a = set_prop("* Q :drill:\nanswer\n", 1, "DRILL_DUE", Some("2026-10-24"));
        assert_eq!(a, "* Q :drill:\n:PROPERTIES:\n:DRILL_DUE: 2026-10-24\n:END:\nanswer\n");
        let b = set_prop(&set_effort(&a, 0, Some(30)), 0, "drill_due", Some("2026-11-01"));
        assert_eq!(b, "* Q :drill:\n:PROPERTIES:\n:drill_due: 2026-11-01\n:EFFORT: 0:30\n:END:\nanswer\n");
        let c = set_prop(&b, 0, "DRILL_DUE", None);
        assert_eq!(c, "* Q :drill:\n:PROPERTIES:\n:EFFORT: 0:30\n:END:\nanswer\n");
        assert_eq!(parse(Path::new("/x.org"), &c, &kw()).headlines[0].effort, Some(30));
        assert_eq!(set_prop("no heading\n", 0, "K", Some("v")), "no heading\n");
    }

    #[test]
    fn add_blocker_appends_dedupes_and_refuses_self() {
        let a = "* TODO Ship\nSCHEDULED: <2026-10-24 Sat>\nbody\n* TODO Dep A\n:PROPERTIES:\n:ID: a\n:END:\n* TODO Dep B\n:PROPERTIES:\n:ID: b\n:END:\n";
        let one = add_blocker(a, 2, "a", "Dep [A]").unwrap();
        assert!(one.starts_with("* TODO Ship\nSCHEDULED: <2026-10-24 Sat>\n:PROPERTIES:\n:BLOCKER: [[id:a][Dep [A)]]\n:END:\nbody\n"));
        let two = add_blocker(&one, 0, "b", "Dep B").unwrap();
        assert!(two.contains(":BLOCKER: [[id:a][Dep [A)]] [[id:b][Dep B]]\n"));
        assert_eq!(add_blocker(&two, 0, "a", "again").unwrap(), two);
        assert!(add_blocker(&two, 6, "a", "Dep A").is_err());
        assert!(add_blocker("intro\n* H\n", 0, "a", "A").is_err());
        let f = parse(Path::new("/n/a.org"), &two, &kw());
        assert_eq!(f.headlines[0].blockers, ["a", "b"]);
        let bl = blocked(&[Arc::new(f)], &kw());
        assert!(bl.contains_key(&(PathBuf::from("/n/a.org"), 0)));
        let done = two.replace("* TODO Dep A", "* DONE Dep A");
        assert!(blocked(&[Arc::new(parse(Path::new("/n/a.org"), &done, &kw()))], &kw()).contains_key(&(PathBuf::from("/n/a.org"), 0)));
        let both = done.replace("* TODO Dep B", "* DONE Dep B");
        assert!(blocked(&[Arc::new(parse(Path::new("/n/a.org"), &both, &kw()))], &kw()).is_empty());
    }

    #[test]
    fn remove_blocker_keeps_the_rest() {
        let a = "* TODO Ship\nSCHEDULED: <2026-10-24 Sat>\n:PROPERTIES:\n:ID: me\n:BLOCKER: [[id:a][Dep [A)]] bare [[id:b]]\n:END:\nbody\n";
        assert_eq!(remove_blocker(a, 6, "a"), a.replace("[[id:a][Dep [A)]] ", ""));
        assert_eq!(remove_blocker(a, 0, "bare"), a.replace(" bare", ""));
        assert_eq!(remove_blocker(a, 0, "nope"), a);
        let none = ["a", "bare", "b"].iter().fold(a.to_string(), |t, id| remove_blocker(&t, 0, id));
        assert_eq!(none, "* TODO Ship\nSCHEDULED: <2026-10-24 Sat>\n:PROPERTIES:\n:ID: me\n:END:\nbody\n");
        // The only property: the drawer goes too.
        assert_eq!(remove_blocker("* T\n:PROPERTIES:\n:BLOCKER: x x\n:END:\n", 0, "x"), "* T\n");
    }

    #[test]
    fn heading_blockers_resolve_titles() {
        let a = "* TODO Ship\n:PROPERTIES:\n:BLOCKER: [[id:a][old name]] [[id:gone][Gone task]] bare [[id:a]] [[id:b]]\n:END:\n* TODO Dep A\n:PROPERTIES:\n:ID: a\n:END:\n";
        let files = [Arc::new(parse(Path::new("/n/a.org"), a, &kw()))];
        let d = heading_blockers(a, 1, &files);
        let t: Vec<_> = d.iter().map(|d| (d.id.as_str(), d.title.as_str(), d.at.is_some())).collect();
        assert_eq!(t, [("a", "Dep A", true), ("gone", "Gone task", false), ("bare", "bare", false), ("b", "b", false)]);
        assert_eq!(d[0].at, Some((PathBuf::from("/n/a.org"), 4)));
        assert!(heading_blockers(a, 4, &files).is_empty());
    }

    #[test]
    fn blocked_at_resolves_heading() {
        let t = "* Project\n:PROPERTIES:\n:ORDERED: t\n:END:\n** TODO a\nbody\n** TODO b\nmore\n";
        let p = Path::new("/n/a.org");
        let files = [Arc::new(parse(p, t, &kw()))];
        assert_eq!(blocked_at(t, 7, &files, &kw(), p).map(|b| b.title), Some("a".into()));
        assert!(blocked_at(t, 5, &files, &kw(), p).is_none());
    }

    #[test]
    fn toggle_ordered_sets_and_removes() {
        let on = toggle_ordered("* Project\n** TODO a\n", 0).unwrap();
        assert_eq!(on, "* Project\n:PROPERTIES:\n:ORDERED: t\n:END:\n** TODO a\n");
        assert_eq!(toggle_ordered(&on, 2).unwrap(), "* Project\n** TODO a\n");
        assert!(toggle_ordered("preamble\n* H\n", 0).is_err());
        assert_eq!(toggle_ordered("* P\n:PROPERTIES:\n:ORDERED: nil\n:END:\n", 0).unwrap(), "* P\n:PROPERTIES:\n:ORDERED: t\n:END:\n");
    }

    #[test]
    fn drill_cards_reads_tagged_headings() {
        let text = "#+filetags: :math:\n* What is 2+2? :drill:\nSCHEDULED: <2026-10-01 Thu>\n:PROPERTIES:\n:DRILL_DUE: 2026-10-20\n:DRILL_INTERVAL: 6\n:DRILL_EASE: 2.36\n:END:\n:LOGBOOK:\nx\n:END:\n4\n\n** sub\nnot the answer\n\
                    * New :drill:lang:\nfresh\n* Empty :drill:\n:PROPERTIES:\n:DRILL_EASE: nan\n:END:\n* Plain\nno\n* Old :ARCHIVE:\n** Gone :drill:\nx\n";
        let files = [Arc::new(parse(Path::new("/n/d.org"), text, &kw()))];
        let c = drill_cards(&files);
        assert_eq!(c.iter().map(|c| (c.title.as_str(), c.body.as_str(), c.line)).collect::<Vec<_>>(), [("What is 2+2?", "4", 1), ("New", "fresh", 15)]);
        assert_eq!((c[0].due, c[0].interval, c[0].ease), ("2026-10-20".parse().ok(), Some(6), Some(2.36)));
        assert_eq!((c[1].due, c[1].interval, c[1].ease), (None, None, None));
        assert_eq!((c[0].tags.clone(), c[1].tags.clone()), (vec!["math".to_string()], vec!["lang".to_string(), "math".to_string()]));
        let plain = Arc::new(parse(Path::new("/n/p.org"), "* Plain\nbody\n", &kw()));
        let both = [plain, files[0].clone()];
        assert_eq!(drill_cards(&both).len(), 2);
    }

    #[test]
    fn targets_carry_bare_titles() {
        let f = Arc::new(parse(Path::new("/n/x.org"), DOC, &kw()));
        let t: Vec<_> = targets(&[f], Path::new("/n")).into_iter().map(|t| (t.line, t.label, t.title)).collect();
        assert_eq!(t[0], (None, "x.org".into(), "My Note".into()));
        assert_eq!(t[2], (Some(11), "x.org / Write report / Sub".into(), "Sub".into()));
    }

    #[test]
    fn parses_headlines() {
        let f = parse(Path::new("/n/x.org"), DOC, &kw());
        assert_eq!((f.title.as_str(), f.id.as_deref()), ("My Note", Some("file-1")));
        let h = &f.headlines[0];
        assert_eq!((h.keyword.as_deref(), h.priority.as_deref(), h.title.as_str()), (Some("TODO"), Some("A"), "Write report"));
        assert_eq!(h.tags, vec!["work", "urgent"]);
        assert_eq!(h.scheduled.as_ref().unwrap().date, d("2026-10-01"));
        assert_eq!(h.deadline.as_ref().unwrap().time.as_deref(), Some("10:00"));
        assert_eq!((h.id.as_deref(), h.category.as_str()), (Some("h-1"), "Work"));
        assert_eq!(f.headlines[1].category, "Sub");
        assert_eq!(f.headlines[2].category, "Sub"); // inherited
        assert_eq!(f.headlines[3].timestamps[0].time.as_deref(), Some("14:00"));
        assert_eq!((f.links[0].target.as_str(), f.links[0].file), ("other", false));
        assert_eq!((f.links[1].target.as_str(), f.links[1].file), ("b.org", true));
    }

    #[test]
    fn agenda_week() {
        let f = Arc::new(parse(Path::new("/n/x.org"), DOC, &kw()));
        let items = agenda(&[f], &kw(), d("2026-09-28"), 7, d("2026-10-02"));
        let got: Vec<(String, &str, &str)> = items.iter().map(|i| (i.date.to_string(), i.kind, i.title.as_str())).collect();
        assert!(got.contains(&("2026-10-02".into(), "scheduled", "Write report")), "{got:?}"); // overdue, on today
        assert!(got.contains(&("2026-10-02".into(), "warning", "Write report")));
        assert!(got.contains(&("2026-10-03".into(), "timestamp", "Meeting")));
        assert!(got.contains(&("2026-09-28".into(), "scheduled", "Water plants")));
        assert!(!got.iter().any(|g| g.0 == "2026-10-04")); // nothing on Sunday
    }

    #[test]
    fn scheduled_delay_cookie() {
        let sched = |ts: &str, today: &str| {
            let f = Arc::new(parse(Path::new("/n/x.org"), &format!("* TODO A\nSCHEDULED: <{ts}>\n"), &kw()));
            let t = d(today);
            agenda(&[f], &kw(), t, 1, t).iter().filter(|i| i.kind == "scheduled").map(|i| i.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(sched("2026-10-02 Fri -3d", "2026-10-02"), Vec::<String>::new()); // on its date: hidden
        assert_eq!(sched("2026-10-02 Fri -3d", "2026-10-04"), Vec::<String>::new());
        assert_eq!(sched("2026-10-02 Fri -3d", "2026-10-05"), vec!["Scheduled 3d ago"]);
        assert_eq!(sched("2026-10-02 Fri", "2026-10-02"), vec![""]); // no cookie
        assert_eq!(sched("2026-10-02 Fri -0d", "2026-10-02"), vec![""]);
        // Only the first occurrence of a repeater is delayed.
        assert_eq!(sched("2026-10-02 Fri +1w -3d", "2026-10-09"), vec!["Scheduled 7d ago"]);
    }

    #[test]
    fn scheduled_delay_future_range() {
        let days = |ts: &str, start: &str, n: i64, today: &str| {
            let f = Arc::new(parse(Path::new("/n/x.org"), &format!("* TODO A\nSCHEDULED: <{ts}>\n"), &kw()));
            agenda(&[f], &kw(), d(start), n, d(today)).iter().filter(|i| i.kind == "scheduled").map(|i| (i.date.to_string(), i.label.clone())).collect::<Vec<_>>()
        };
        let p = |a: &str, l: &str| (a.to_string(), l.to_string());
        // Week not containing today: shown on date+N, not on date.
        assert_eq!(days("2026-10-12 Mon -3d", "2026-10-12", 7, "2026-10-01"), vec![p("2026-10-15", "")]);
        // Date+N still ahead of today inside a range with today.
        assert_eq!(days("2026-10-02 Fri -3d", "2026-10-02", 7, "2026-10-02"), vec![p("2026-10-05", "")]);
        // Today == date+N: exactly one (overdue label) item.
        assert_eq!(days("2026-10-02 Fri -3d", "2026-10-02", 7, "2026-10-05"), vec![p("2026-10-05", "Scheduled 3d ago")]);
        // Repeater: first on date+3, then date+7, date+14.
        let r = days("2026-10-02 Fri +1w -3d", "2026-10-01", 21, "2026-09-01");
        assert_eq!(r, vec![p("2026-10-05", ""), p("2026-10-09", ""), p("2026-10-16", "")]);
        // Moved date coinciding with a repeat occurrence is not doubled.
        assert_eq!(days("2026-10-02 Fri +1d -1d", "2026-10-02", 3, "2026-09-01"), vec![p("2026-10-03", ""), p("2026-10-04", "")]);
    }

    #[test]
    fn deadline_warning_cookie() {
        let t = d("2026-10-02");
        let warns = |dl: &str| {
            let f = Arc::new(parse(Path::new("/n/x.org"), &format!("* TODO A\nDEADLINE: <{dl}>\n"), &kw()));
            agenda(&[f], &kw(), t, 1, t).iter().find(|i| i.kind == "warning").map(|i| i.label.clone())
        };
        assert_eq!(warns("2026-10-05 Mon -3d"), Some("Due in 3d".into()));
        assert_eq!(warns("2026-10-06 Tue -3d"), None);
        assert_eq!(warns("2026-10-16 Fri"), Some("Due in 14d".into()));
        assert_eq!(warns("2026-10-17 Sat"), None);
        assert_eq!(warns("2026-10-03 Sat -0d"), None);
        assert_eq!(warns("2026-10-16 Fri --2w"), Some("Due in 14d".into()));
        assert_eq!(warns("2026-10-06 Tue 09:00 +1w -2d"), None);
        assert_eq!(warns("2026-10-04 Sun 09:00 +1w -2d"), Some("Due in 2d".into()));
        let h = &parse(Path::new("x.org"), "* TODO A\nDEADLINE: <2026-10-05 Mon +1w -2d>\n", &kw()).headlines[0];
        let dl = h.deadline.as_ref().unwrap();
        assert_eq!((dl.repeater.clone(), dl.warn), (Some(("+".into(), 1, 'w')), Some((2, 'd'))));
        // Shifting or setting a new date keeps the cookie.
        let s = "* TODO A\nDEADLINE: <2026-10-05 Mon -3d>\n";
        assert_eq!(shift_date(s, 0, "DEADLINE", 1), "* TODO A\nDEADLINE: <2026-10-06 Tue -3d>\n");
        assert_eq!(set_planning(s, 0, "DEADLINE", Some((d("2026-10-09"), Some("10:00".into()), None, None))), "* TODO A\nDEADLINE: <2026-10-09 Fri 10:00 -3d>\n");
        assert_eq!(set_planning(s, 0, "SCHEDULED", Some((d("2026-10-01"), None, None, None))), "* TODO A\nDEADLINE: <2026-10-05 Mon -3d> SCHEDULED: <2026-10-01 Thu>\n");
        // An explicit repeater replaces the old one (and its max), keeping the warning cookie (#449).
        let s = "* TODO A\nDEADLINE: <2026-10-05 Mon .+1w/2w -3d>\n";
        assert_eq!(set_planning(s, 0, "DEADLINE", Some((d("2026-10-09"), None, Some("+1m".into()), None))), "* TODO A\nDEADLINE: <2026-10-09 Fri +1m -3d>\n");
        assert_eq!(set_planning(s, 0, "DEADLINE", Some((d("2026-10-09"), None, None, None))), "* TODO A\nDEADLINE: <2026-10-09 Fri .+1w/2w -3d>\n");
    }

    #[test]
    fn timestamp_without_day_name() {
        let h = &parse(Path::new("x.org"), "* TODO A\nDEADLINE: <2026-10-30 -3d> SCHEDULED: <2026-10-28 .+1w/2w>\n", &kw()).headlines[0];
        assert_eq!(h.deadline.as_ref().unwrap().warn, Some((3, 'd')));
        let s = h.scheduled.as_ref().unwrap();
        assert_eq!((s.repeater.clone(), s.max), (Some((".+".into(), 1, 'w')), Some((2, 'w'))));
        let h = &parse(Path::new("x.org"), "* A\n<2026-10-30 lun. 10:00 +1d>\n", &kw()).headlines[0];
        assert_eq!((h.timestamps[0].time.as_deref(), h.timestamps[0].repeater.is_some()), (Some("10:00"), true));
        let t = "* TODO A\nDEADLINE: <2026-10-30 -3d>\n";
        assert_eq!(shift_date(t, 0, "DEADLINE", 1), "* TODO A\nDEADLINE: <2026-10-31 Sat -3d>\n");
    }

    #[test]
    fn time_and_date_ranges() {
        let doc = "* Talk\n<2026-10-16 Fri 10:00-11:00>\n* TODO Call\nSCHEDULED: <2026-10-16 Fri 09:00-09:30 +1w>\n\
                   * Trip\n<2026-10-18 Sun 08:00>--<2026-10-20 Tue 18:00>\n* Lunch\n<2026-10-17 Sat 12:00>--<2026-10-17 Sat 13:00>\n\
                   * Two\n<2026-10-10 Sat> and <2026-10-20 Tue>\n";
        let f = Arc::new(parse(Path::new("/n/x.org"), doc, &kw()));
        let trip = &f.headlines[2].timestamps;
        assert_eq!((trip.len(), trip[0].end, trip[0].end_time.as_deref()), (1, Some(d("2026-10-20")), Some("18:00")));
        assert_eq!(f.headlines[3].timestamps[0].span().as_deref(), Some("12:00-13:00"));
        assert_eq!(f.headlines[4].timestamps.len(), 2, "not a range without --");
        // The window ends mid-range: days 1 and 2 of 3 show, the time on the first only.
        let got: Vec<_> = agenda(std::slice::from_ref(&f), &kw(), d("2026-10-16"), 4, d("2026-10-16"))
            .into_iter().map(|i| format!("{} {} {} {}", i.date, i.title, i.time.unwrap_or_default(), i.label)).collect();
        assert_eq!(got, ["2026-10-16 Call 09:00-09:30 ", "2026-10-16 Talk 10:00-11:00 ", "2026-10-17 Lunch 12:00-13:00 ",
            "2026-10-18 Trip 08:00 (1/3)", "2026-10-19 Trip  (2/3)"]);
        let mid: Vec<_> = agenda(&[f], &kw(), d("2026-10-20"), 1, d("2026-10-16")).into_iter().map(|i| (i.title, i.label)).collect();
        assert_eq!(mid, [("Trip".to_string(), "(3/3)".to_string()), ("Two".into(), String::new())]);
    }

    #[test]
    fn overdue_and_move() {
        let t = "* TODO Old\nSCHEDULED: <2026-10-15 Thu 09:00-10:00 +1w -2d>\n* DONE Finished\nSCHEDULED: <2026-10-01 Thu>\n\
* TODO Habit\nSCHEDULED: <2026-10-01 Thu .+1d>\n:PROPERTIES:\n:STYLE: habit\n:END:\n* TODO Due only\nDEADLINE: <2026-10-01 Thu>\n\
* TODO Today\nSCHEDULED: <2026-10-20 Tue>\n* TODO Later\nSCHEDULED: <2026-10-25 Sun>\n* Plain\nSCHEDULED: <2026-10-01 Thu>\n\
* TODO Stale :ARCHIVE:\nSCHEDULED: <2026-10-01 Thu>\n* TODO Delayed\nSCHEDULED: <2026-10-18 Sun -5d>\n* NEXT Two\nDEADLINE: <2026-10-30 Fri> SCHEDULED: <2026-10-19 Mon>\n";
        let f = Arc::new(parse(Path::new("/n/a.org"), t, &kw()));
        let got: Vec<_> = overdue_scheduled(&[f], &kw(), d("2026-10-20")).into_iter().map(|(_, l)| t.lines().nth(l).unwrap().to_string()).collect();
        assert_eq!(got, ["* TODO Old", "* NEXT Two"]);
        // The absolute date replaces the old one; time range, repeater and warning stay, DEADLINE is untouched.
        assert_eq!(move_planning("* TODO A\nSCHEDULED: <2026-10-15 Thu 09:00-10:00 +1w -2d>\n", 0, "SCHEDULED", d("2026-10-20")),
            "* TODO A\nSCHEDULED: <2026-10-20 Tue 09:00-10:00 +1w -2d>\n");
        assert_eq!(move_planning("* NEXT Two\nDEADLINE: <2026-10-30 Fri> SCHEDULED: <2026-10-19 Mon .+2d/3d>\n", 0, "SCHEDULED", d("2026-10-21")),
            "* NEXT Two\nDEADLINE: <2026-10-30 Fri> SCHEDULED: <2026-10-21 Wed .+2d/3d>\n");
        assert_eq!(move_planning("* TODO B\nDEADLINE: <2026-10-30 Fri>\n", 0, "SCHEDULED", d("2026-10-21")), "* TODO B\nDEADLINE: <2026-10-30 Fri>\n");
    }

    #[test]
    fn set_planning_keeps_repeater() {
        let s = "* TODO A\nSCHEDULED: <2026-10-05 Mon .+2d/3d> DEADLINE: <2026-10-09 Fri +1w -2d>\n";
        let s = set_planning(s, 0, "SCHEDULED", Some((d("2026-10-06"), Some("09:00".into()), None, None)));
        let s = set_planning(&s, 0, "DEADLINE", Some((d("2026-10-16"), None, None, None)));
        assert_eq!(s, "* TODO A\nSCHEDULED: <2026-10-06 Tue 09:00 .+2d/3d> DEADLINE: <2026-10-16 Fri +1w -2d>\n");
        // An explicit warning cookie replaces the old one (#461).
        let s = set_planning(&s, 0, "DEADLINE", Some((d("2026-10-23"), None, None, Some("-1w".into()))));
        assert_eq!(s, "* TODO A\nSCHEDULED: <2026-10-06 Tue 09:00 .+2d/3d> DEADLINE: <2026-10-23 Fri +1w -1w>\n");
        assert_eq!(set_planning("* TODO B\n", 0, "DEADLINE", Some((d("2026-10-23"), None, Some("+1m".into()), Some("-3d".into())))), "* TODO B\nDEADLINE: <2026-10-23 Fri +1m -3d>\n");
    }

    #[test]
    fn repeat_resets_checkboxes() {
        let t = "* TODO Pack [2/3]\nSCHEDULED: <2026-09-28 Mon +1w>\n:PROPERTIES:\n:RESET_CHECK_BOXES: t\n:END:\n- [X] a\n- [-] b\n  1. [x] c\n- [ ] d\n** TODO Child\n- [X] keep\n";
        let r = set_keyword(t, 0, &kw(), Some("DONE"), at(), true);
        assert!(r.contains("- [ ] a\n- [ ] b\n  1. [ ] c\n- [ ] d\n** TODO Child\n- [X] keep\n"), "{r}");
        assert!(r.starts_with("* TODO Pack [2/3]\n"), "{r}");
        for rep in [".+1d", "++1d"] {
            let t = t.replace("+1w", rep);
            assert!(set_keyword(&t, 0, &kw(), Some("DONE"), at(), true).contains("- [ ] a\n"));
        }
        // No property, or a non-repeating task: boxes stay.
        let no = t.replace(":RESET_CHECK_BOXES: t", ":X: t");
        assert!(set_keyword(&no, 0, &kw(), Some("DONE"), at(), true).contains("- [X] a"));
        let once = t.replace(" +1w", "");
        assert!(set_keyword(&once, 0, &kw(), Some("DONE"), at(), true).contains("- [X] a"));
    }

    #[test]
    fn repeat_resets_subtasks() {
        let t = "* TODO Pack\nSCHEDULED: <2026-09-28 Mon +1w>\n:PROPERTIES:\n:RESET_SUBTASKS: t\n:END:\n** DONE a\nCLOSED: [2026-09-27 Sun 10:00]\n*** DONE a1\nCLOSED: [2026-09-27 Sun 10:00] SCHEDULED: <2026-09-20 Sun>\n** DONE r\nCLOSED: [2026-09-27 Sun 10:00] SCHEDULED: <2026-09-20 Sun +1d>\n** NEXT n\n** DONE b\n* DONE sib\n";
        let r = set_keyword(t, 0, &kw(), Some("DONE"), at(), true);
        assert!(r.contains("** TODO a\n*** TODO a1\nSCHEDULED: <2026-09-20 Sun>\n"), "{r}");
        assert!(r.contains("** DONE r\nCLOSED"), "{r}");
        assert!(r.contains("** NEXT n\n** TODO b\n* DONE sib\n"), "{r}");
        let both = t.replace(":RESET_SUBTASKS: t", ":RESET_SUBTASKS: t\n:RESET_CHECK_BOXES: t");
        assert!(set_keyword(&both, 0, &kw(), Some("DONE"), at(), true).contains("** TODO a\n"));
        let no = t.replace(":RESET_SUBTASKS: t", ":X: t");
        assert!(set_keyword(&no, 0, &kw(), Some("DONE"), at(), true).contains("** DONE a\n"));
    }

    #[test]
    fn cycle_and_repeat() {
        let log = |from: &str| format!(":PROPERTIES:\n:LAST_REPEAT: [2026-10-02 Fri 14:30]\n:END:\n- State \"DONE\"       from \"{from}\"       [2026-10-02 Fri 14:30]");
        let t = "* TODO Water plants\nSCHEDULED: <2026-09-28 Mon +1w>\n";
        let next = cycle_todo(t, 0, &kw(), 1, at(), true);
        assert_eq!(next, "* NEXT Water plants\nSCHEDULED: <2026-09-28 Mon +1w>\n");
        let done = cycle_todo(&next, 1, &kw(), 1, at(), true);
        assert_eq!(done, format!("* NEXT Water plants\nSCHEDULED: <2026-10-05 Mon +1w>\n{}\n", log("NEXT")));
        let catchup = cycle_todo("* NEXT X\nDEADLINE: <2026-09-01 Tue ++1w>", 0, &kw(), 1, at(), true);
        assert_eq!(catchup, format!("* NEXT X\nDEADLINE: <2026-10-06 Tue ++1w>\n{}", log("NEXT")));
        // LAST_REPEAT goes into an existing drawer (replacing an old one); log after it, inside a LOGBOOK.
        let t = "* TODO H\nSCHEDULED: <2026-10-01 Thu .+1d/3d>\n:PROPERTIES:\n:STYLE: habit\n:LAST_REPEAT: [2026-09-30 Wed 08:00]\n:END:\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-09-30 Wed]\n:END:\n";
        let done = set_keyword(t, 0, &kw(), Some("DONE"), at(), true);
        assert_eq!(done, "* TODO H\nSCHEDULED: <2026-10-03 Sat .+1d/3d>\n:PROPERTIES:\n:STYLE: habit\n:LAST_REPEAT: [2026-10-02 Fri 14:30]\n:END:\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-10-02 Fri 14:30]\n- State \"DONE\"       from \"TODO\"       [2026-09-30 Wed]\n:END:\n");
        // Both timed and date-only entries are read.
        let h = &parse(Path::new("h.org"), &done, &kw()).headlines[0];
        assert_eq!(h.done_log, vec![d("2026-10-02"), d("2026-09-30")]);
        assert_eq!(h.scheduled.as_ref().unwrap().max, Some((3, 'd')));
        let t = "* TODO H\nSCHEDULED: <2026-10-01 Thu .+1d>\n:PROPERTIES:\n:STYLE: habit\n:END:\n";
        assert!(set_keyword(t, 0, &kw(), Some("DONE"), at(), true).contains(":STYLE: habit\n:LAST_REPEAT: [2026-10-02 Fri 14:30]\n:END:\n- State"));
    }

    #[test]
    fn closed_stamp() {
        let done = |t: &str| set_keyword(t, 0, &kw(), Some("DONE"), at(), true);
        let c = "CLOSED: [2026-10-02 Fri 14:30]";
        assert_eq!(done("* TODO A\nbody\n"), format!("* DONE A\n{c}\nbody\n"));
        assert_eq!(done("* A"), format!("* DONE A\n{c}"));
        assert_eq!(done("* TODO A\n  SCHEDULED: <2026-10-01 Thu>\n"), format!("* DONE A\n  {c} SCHEDULED: <2026-10-01 Thu>\n"));
        // A stale stamp is replaced; done -> done leaves it alone.
        assert_eq!(done("* TODO A\nSCHEDULED: <2026-10-01 Thu> CLOSED: [2026-01-01 Thu 09:00]\n"), format!("* DONE A\n{c} SCHEDULED: <2026-10-01 Thu>\n"));
        let old = "* CANCELLED A\nCLOSED: [2026-01-01 Thu 09:00]\n";
        let kw2 = Kw { done: vec!["DONE".into(), "CANCELLED".into()], ..kw() };
        assert_eq!(set_keyword(old, 0, &kw2, Some("DONE"), at(), true), "* DONE A\nCLOSED: [2026-01-01 Thu 09:00]\n");
        // Reopening removes it (even with logging off), dropping an emptied planning line.
        let dl = done("* TODO A\nDEADLINE: <2026-10-09 Fri>\n");
        assert_eq!(dl, format!("* DONE A\n{c} DEADLINE: <2026-10-09 Fri>\n"));
        assert_eq!(set_keyword(&dl, 0, &kw(), Some("TODO"), at(), false), "* TODO A\nDEADLINE: <2026-10-09 Fri>\n");
        assert_eq!(cycle_todo(&done("* TODO A\nbody\n"), 0, &kw(), 1, at(), true), "* A\nbody\n");
        // Off: no stamp.
        assert_eq!(set_keyword("* TODO A\n", 0, &kw(), Some("DONE"), at(), false), "* DONE A\n");
        // Parsed, with or without a time; only on the planning line.
        let f = parse(Path::new("x.org"), &format!("{}* DONE B\nCLOSED: [2026-09-30 Wed]\n* DONE C\nbody CLOSED: [2026-09-30 Wed]\n", done("* TODO A\n")), &kw());
        let cl: Vec<_> = f.headlines.iter().map(|h| h.closed).collect();
        assert_eq!(cl, vec![Some(at()), Some(d("2026-09-30").and_hms_opt(0, 0, 0).unwrap()), None]);
    }

    #[test]
    fn huge_and_zero_repeaters_do_not_panic_or_hang() {
        for rep in ["+99999999d", "++99999999d", "++0d", "+0d", ".+0d", "+4294967295y", "++4294967295y", "+4294967295w", "++4294967295m"] {
            let t = format!("* TODO H\nSCHEDULED: <2026-01-01 Thu {rep}>\n:PROPERTIES:\n:STYLE: habit\n:END:\n");
            let r = set_keyword(&t, 0, &kw(), Some("DONE"), at(), true);
            assert!(r.contains("SCHEDULED: <"), "{rep}: {r}");
            let hl = &parse(Path::new("h.org"), &r, &kw()).headlines[0];
            assert!(habit(hl, d("2026-10-02")).is_some(), "{rep}");
        }
        let t = "* TODO H\nSCHEDULED: <2026-01-01 Thu ++0d>\n";
        assert!(set_keyword(t, 0, &kw(), Some("DONE"), at(), true).contains("<2026-01-01 Thu ++0d>"));
        // Unchanged for normal repeaters; sub_interval falls back to the date on overflow.
        assert_eq!(add_interval(d("2026-01-31"), 1, 'm'), d("2026-02-28"));
        assert_eq!(sub_interval(d("2026-01-01"), u32::MAX, 'd'), d("2026-01-01"));
        assert_eq!(sub_interval(d("2026-01-01"), u32::MAX, 'y'), d("2026-01-01"));
    }

    #[test]
    fn habits() {
        let log = |ds: &[&str]| ds.iter().map(|s| format!("- State \"DONE\"       from \"TODO\"       [{s} Mon 08:00]\n")).collect::<String>();
        let doc = |sched: &str, ds: &[&str]| format!("* TODO Run\nSCHEDULED: <{sched}>\n:PROPERTIES:\n:STYLE: habit\n:END:\n{}", log(ds));
        let hab = |sched: &str, ds: &[&str], today: &str| habit(&parse(Path::new("h.org"), &doc(sched, ds), &kw()).headlines[0], d(today)).unwrap();
        // Daily, done the last 3 days; the 18 days before are unknown history.
        let h = hab("2026-10-03 Sat .+1d", &["2026-09-30", "2026-10-01", "2026-10-02"], "2026-10-02");
        assert_eq!((h.bar.as_str(), h.streak), (format!("{}xxx", ".".repeat(18)).as_str(), 3));
        // A missed day breaks the streak; due-but-open today keeps it.
        let h = hab("2026-10-02 Fri .+1d", &["2026-09-28", "2026-09-30", "2026-10-01"], "2026-10-02");
        assert_eq!((&h.bar[16..], h.streak), ("x!xx!", 2));
        // Overdue now: streak 0, open days marked due.
        let h = hab("2026-09-30 Wed .+2d", &["2026-09-28"], "2026-10-02");
        assert_eq!((&h.bar[16..], h.streak), ("x.!!!", 0));
        // Weekly: only days past the due date count as due.
        let h = hab("2026-10-05 Mon ++1w", &["2026-09-21", "2026-09-28"], "2026-10-02");
        assert_eq!((&h.bar[9..], h.streak), ("x......x....", 2));
        // `+`: due dates step back one interval per completion from SCHEDULED.
        let h = hab("2026-10-05 Mon +1w", &["2026-09-23", "2026-09-30"], "2026-10-02");
        assert_eq!((&h.bar[9..], h.streak), ("!!x....!!x..", 1));
        // `++`: due on the first grid day after the previous completion.
        let h = hab("2026-10-05 Mon ++1w", &["2026-09-16", "2026-09-30"], "2026-10-02");
        assert_eq!((&h.bar[4..], h.streak), ("x....!!!!!!!!!x..", 1));
        // `.+2d/4d`: '-' from due until the max, then '!'.
        let h = hab("2026-10-02 Fri .+2d/4d", &["2026-09-26", "2026-09-30"], "2026-10-03");
        assert_eq!((&h.bar[13..], h.streak), ("x.--x.--", 2));
        let h = hab("2026-10-02 Fri .+2d/4d", &["2026-09-30"], "2026-10-05");
        assert_eq!((&h.bar[15..], h.streak), ("x.---!", 0));
        // Not a habit without STYLE.
        assert!(habit(&parse(Path::new("h.org"), "* TODO X\nSCHEDULED: <2026-10-01 Thu .+1d>\n", &kw()).headlines[0], d("2026-10-02")).is_none());
        // Agenda carries it on today's entry only.
        let fs = [Arc::new(parse(Path::new("h.org"), &doc("2026-10-02 Fri .+1d", &[]), &kw()))];
        let items = agenda(&fs, &kw(), d("2026-10-02"), 2, d("2026-10-02"));
        assert_eq!(items.iter().map(|i| i.habit.as_ref().map(|h| &h.bar[19..])).collect::<Vec<_>>(), vec![Some(".!"), None]);
        assert!(todos(&fs, &kw(), false, |_, _| true, d("2026-10-02"))[0].habit.is_some());
        // Overview stats (#802): a late completion starts a new run; PCT per due occurrence in the window.
        let h30 = |ds: &[&str], today: &str| habit_n(&parse(Path::new("h.org"), &doc("2026-10-03 Sat .+1d", ds), &kw()).headlines[0], d(today), 30).unwrap();
        let ds = ["2026-08-20", "2026-08-21", "2026-08-22", "2026-08-23", "2026-09-28", "2026-09-29", "2026-10-01", "2026-10-02"];
        let h = h30(&ds, "2026-10-02");
        // In 30 days: 4 completions, 09-28 and 10-01 late.
        assert_eq!((h.bar.len(), h.streak, h.best, h.pct), (30, 2, 4, 50));
        let h = habit_n(&parse(Path::new("h.org"), &doc("2026-10-03 Sat .+1d", &ds), &kw()).headlines[0], d("2026-10-02"), 90).unwrap();
        assert_eq!((h.bar.len(), h.pct), (90, 75)); // 8 completions, 2 late
        // Overdue now counts as a missed occurrence.
        assert_eq!(h30(&ds, "2026-10-05").pct, 40);
        // No completions: all zero.
        let h = h30(&[], "2026-10-02");
        assert_eq!((h.streak, h.best, h.pct), (0, 0, 0));
        let fs = [Arc::new(parse(Path::new("h.org"), &format!("{}* TODO Plain\n{}", doc("2026-10-03 Sat .+1d", &ds), doc("2026-10-01 Thu .+1d", &[]).replace("Run", "Never")), &kw()))];
        assert_eq!(super::habits(&fs, &kw(), d("2026-10-02"), 30).iter().map(|i| (i.title.as_str(), i.habit.as_ref().unwrap().pct)).collect::<Vec<_>>(), vec![("Never", 0), ("Run", 50)]);
        assert_eq!(cycle_todo("* X :t:", 0, &kw(), 1, at(), false), "* TODO X :t:");
        assert_eq!(cycle_todo("* DONE X", 0, &kw(), 1, at(), false), "* X");
    }

    #[test]
    fn headline_edits() {
        let t = "* TODO [#B] Task :a:\nbody\n";
        assert_eq!(cycle_priority(t, 1, &kw(), 1), "* TODO [#A] Task :a:\nbody\n");
        assert_eq!(cycle_priority("* X", 0, &kw(), 1), "* [#C] X");
        assert_eq!(cycle_priority("* [#A] X", 0, &kw(), 1), "* X");
        assert_eq!(set_priority(t, 0, &kw(), None), "* TODO Task :a:\nbody\n");
        assert_eq!(set_tags(t, 0, &kw(), vec!["x".into(), "y".into()]), "* TODO [#B] Task :x:y:\nbody\n");
        assert_eq!(set_title(t, 0, &kw(), " New name "), "* TODO [#B] New name :a:\nbody\n");
        assert_eq!(set_title(t, 0, &kw(), "  "), t);
        assert_eq!(set_keyword(t, 0, &kw(), None, at(), false), "* [#B] Task :a:\nbody\n");
        assert_eq!(heading(t, 1, &kw()).unwrap().title, "Task");
        let s = "* TODO A\nSCHEDULED: <2026-10-02 Fri> DEADLINE: <2026-10-09 Fri +1w>\n";
        assert_eq!(shift_date(s, 0, "SCHEDULED", 1), "* TODO A\nSCHEDULED: <2026-10-03 Sat> DEADLINE: <2026-10-09 Fri +1w>\n");
        assert_eq!(shift_date(s, 0, "DEADLINE", -7), "* TODO A\nSCHEDULED: <2026-10-02 Fri> DEADLINE: <2026-10-02 Fri +1w>\n");
    }

    #[test]
    fn notes() {
        let n = "- Note taken on [2026-10-02 Fri 14:30] \\\\\n";
        assert_eq!(add_note("* A\nbody\n* B\n", 0, " Called Bob ", at()), format!("* A\n{n}  Called Bob\nbody\n* B\n"));
        // Below the planning line and both drawers; from a body line too.
        let t = "* TODO A\nSCHEDULED: <2026-10-02 Fri +1d>\n:PROPERTIES:\n:ID: x\n:END:\n:LOGBOOK:\n- State \"DONE\" from \"TODO\" [2026-10-01 Thu]\n:END:\nbody\n";
        assert_eq!(add_note(t, 8, "x", at()), t.replace(":END:\nbody", &format!(":END:\n{n}  x\nbody")));
        // Last heading, with and without a trailing newline; multi-line text.
        assert_eq!(add_note("* A\n** B\n", 1, "one\n\ntwo", at()), format!("* A\n** B\n{n}  one\n\n  two\n"));
        assert_eq!(add_note("* A", 0, "x", at()), format!("* A\n{n}  x"));
        // Newest first.
        let once = add_note("* A\n", 0, "old", at());
        let later = d("2026-10-03").and_hms_opt(9, 0, 0).unwrap();
        assert_eq!(add_note(&once, 0, "new", later), format!("* A\n- Note taken on [2026-10-03 Sat 09:00] \\\\\n  new\n{n}  old\n"));
        assert_eq!(add_note("no heading\n", 0, "x", at()), "no heading\n");
    }

    #[test]
    fn pushed_counts_own_reschedules() {
        let n = |t: &str| parse(Path::new("p.org"), t, &kw()).headlines.iter().map(|h| h.pushed).collect::<Vec<_>>();
        let e = "- Rescheduled from \"[2026-10-01 Thu]\" on [2026-10-02 Fri 14:30]\n";
        assert_eq!(n("* TODO A\n"), [0]);
        assert_eq!(n(&format!("* TODO A\n:LOGBOOK:\n{e}{e}:END:\n")), [2]);
        assert_eq!(n(&format!("* TODO A\n:LOGBOOK:\n{}:END:\n", e.repeat(5))), [5]);
        assert_eq!(n(&format!("* TODO A\n{e}** TODO B\n{e}{e}")), [1, 2], "children stay separate");
    }

    #[test]
    fn reschedule_is_logged() {
        let lg = |b: &str, a: &str| log_reschedule(b, a, 0, at());
        let e = "- Rescheduled from \"[2026-10-01 Thu]\" on [2026-10-02 Fri 14:30]";
        let t = "* TODO A\nSCHEDULED: <2026-10-01 Thu>\nbody\n";
        // Later (shift_date): a LOGBOOK is created under the planning line.
        let s = shift_date(t, 0, "SCHEDULED", 1);
        assert_eq!(lg(t, &s), format!("* TODO A\nSCHEDULED: <2026-10-02 Fri>\n:LOGBOOK:\n{e}\n:END:\nbody\n"));
        // Into an existing LOGBOOK after PROPERTIES, newest first; the old time is kept.
        let t = "* TODO A\nSCHEDULED: <2026-10-01 Thu 09:00> DEADLINE: <2026-10-09 Fri>\n:PROPERTIES:\n:ID: x\n:END:\n:LOGBOOK:\nCLOCK: x\n:END:\n* B\n";
        let s = move_planning(t, 0, "SCHEDULED", d("2026-10-05"));
        let e9 = e.replace("Thu]", "Thu 09:00]");
        assert_eq!(lg(t, &s), format!("* TODO A\nSCHEDULED: <2026-10-05 Mon 09:00> DEADLINE: <2026-10-09 Fri>\n:PROPERTIES:\n:ID: x\n:END:\n:LOGBOOK:\n{e9}\nCLOCK: x\n:END:\n* B\n"));
        // PROPERTIES but no LOGBOOK: created after the drawer; from a body line too.
        let t = "* TODO A\nSCHEDULED: <2026-10-01 Thu>\n:PROPERTIES:\n:ID: x\n:END:\nbody";
        let s = shift_date(t, 0, "SCHEDULED", -1);
        assert_eq!(log_reschedule(t, &s, 5, at()), format!("* TODO A\nSCHEDULED: <2026-09-30 Wed>\n:PROPERTIES:\n:ID: x\n:END:\n:LOGBOOK:\n{e}\n:END:\nbody"));
        // Same-day repeats coalesce; back on the original day drops the entry and its drawer.
        let t = "* TODO A\nSCHEDULED: <2026-10-01 Thu>\nbody\n";
        let mut s = t.to_string();
        let mut cur = t.to_string();
        for _ in 0..3 {
            s = shift_date(&cur, 0, "SCHEDULED", 1);
            s = lg(&cur, &s);
            cur = s.clone();
        }
        assert_eq!(s, "* TODO A\nSCHEDULED: <2026-10-04 Sun>\n:LOGBOOK:\n- Rescheduled from \"[2026-10-01 Thu]\" on [2026-10-02 Fri 14:30]\n:END:\nbody\n");
        for _ in 0..3 {
            let n = shift_date(&cur, 0, "SCHEDULED", -1);
            cur = lg(&cur, &n);
        }
        assert_eq!(cur, t);
        // A later day adds a second entry.
        let s2 = shift_date(&s, 0, "SCHEDULED", 1);
        let later = NaiveDate::from_ymd_opt(2026, 10, 3).unwrap().and_hms_opt(9, 0, 0).unwrap();
        assert_eq!(log_reschedule(&s, &s2, 0, later).matches("- Rescheduled").count(), 2);
        // First schedule, clearing, a time-only change and a deadline move log nothing.
        let u = "* TODO A\n";
        let s = set_planning(u, 0, "SCHEDULED", Some((d("2026-10-01"), None, None, None)));
        assert_eq!(lg(u, &s), s);
        let t = "* TODO A\nSCHEDULED: <2026-10-01 Thu> DEADLINE: <2026-10-09 Fri>\n";
        for s in [set_planning(t, 0, "SCHEDULED", None), set_planning(t, 0, "SCHEDULED", Some((d("2026-10-01"), Some("10:00".into()), None, None))), shift_date(t, 0, "DEADLINE", 1)] {
            assert_eq!(lg(t, &s), s);
        }
    }

    #[test]
    fn add_child_is_last_child() {
        let k = kw();
        assert_eq!(add_child("* A\nbody\n* B\n", 0, &k, " x "), "* A\nbody\n** TODO x\n* B\n");
        assert_eq!(add_child("* A\n** TODO c1\nnote\n*** g\n* B\n", 0, &k, "n"), "* A\n** TODO c1\nnote\n*** g\n** TODO n\n* B\n");
        assert_eq!(add_child("** A\nSCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: 1\n:END:\n", 0, &k, "n"), "** A\nSCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: 1\n:END:\n*** TODO n\n");
        assert_eq!(add_child("* A", 0, &k, "n"), "* A\n** TODO n");
        assert_eq!(add_child("no heading\n", 0, &k, "n"), "no heading\n");
    }

    #[test]
    fn unclosed_drawer_stays_in_its_heading() {
        let n = "- Note taken on [2026-10-02 Fri 14:30] \\\\\n";
        assert_eq!(add_note("* A\n:LOGBOOK:\n- x\n* B\nbody\n", 0, "hi", at()), format!("* A\n{n}  hi\n:LOGBOOK:\n- x\n* B\nbody\n"));
        assert_eq!(add_note("* A\n:LOGBOOK:\n- x\n", 0, "hi", at()), format!("* A\n{n}  hi\n:LOGBOOK:\n- x\n"));
        // An :END: belonging to a later heading is not this drawer's.
        let t = "* A\n:PROPERTIES:\n* B\n:PROPERTIES:\n:END:\n";
        assert_eq!(add_note(t, 0, "hi", at()), format!("* A\n{n}  hi\n:PROPERTIES:\n* B\n:PROPERTIES:\n:END:\n"));
    }

    #[test]
    fn repeat_with_unclosed_properties_stays_put() {
        let t = "* TODO A\nSCHEDULED: <2026-10-02 Fri +1d>\n:PROPERTIES:\n:ID: x\n* B\n:END:\n";
        let r = set_keyword(t, 0, &kw(), Some("DONE"), at(), false);
        assert!(r.contains(":LAST_REPEAT:") && r.find(":LAST_REPEAT:") < r.find("* B"), "{r}");
    }

    #[test]
    fn sort_children_keys() {
        let s = |t: &str, line, key, desc| sort_children(t, line, &kw(), key, desc).unwrap();
        // Nested children travel with their parent; the body before the first child stays; text after the subtree stays.
        let src = "* P\nbody\n** b\n*** deep\n** C\n** a\n* Q\n";
        assert_eq!(s(src, Some(1), "title", false), "* P\nbody\n** a\n** b\n*** deep\n** C\n* Q\n");
        assert_eq!(s(src, Some(0), "title", true), "* P\nbody\n** C\n** b\n*** deep\n** a\n* Q\n");
        // Top level: no line, or a cursor above the first heading; the preamble stays.
        let top = "#+title: T\n* b\n* a";
        assert_eq!(s(top, None, "title", false), "#+title: T\n* a\n* b");
        assert_eq!(s(top, Some(0), "title", false), "#+title: T\n* a\n* b");
        // Missing keys go last, both directions; ties keep their order.
        let pri = "* x\n* [#B] b1\n* [#A] a\n* [#B] b2\n";
        assert_eq!(s(pri, None, "priority", false), "* [#A] a\n* [#B] b1\n* [#B] b2\n* x\n");
        assert_eq!(s(pri, None, "priority", true), "* [#B] b1\n* [#B] b2\n* [#A] a\n* x\n");
        assert_eq!(s("* DONE d\n* plain\n* NEXT n\n* TODO t\n", None, "status", false), "* TODO t\n* NEXT n\n* DONE d\n* plain\n");
        let dates = "* none\n* late\nSCHEDULED: <2026-10-05 Mon> DEADLINE: <2026-10-01 Thu>\n* early\nSCHEDULED: <2026-10-02 Fri 10:00>\n";
        assert_eq!(s(dates, None, "scheduled", false), "* early\nSCHEDULED: <2026-10-02 Fri 10:00>\n* late\nSCHEDULED: <2026-10-05 Mon> DEADLINE: <2026-10-01 Thu>\n* none\n");
        assert_eq!(s(dates, None, "deadline", false), "* late\nSCHEDULED: <2026-10-05 Mon> DEADLINE: <2026-10-01 Thu>\n* none\n* early\nSCHEDULED: <2026-10-02 Fri 10:00>\n");
        // Blank separators stay positional, so the last child doesn't glue onto the next.
        assert_eq!(s("* P\n** b\n\n** a\n* Q\n", Some(0), "title", false), "* P\n** a\n\n** b\n* Q\n");
        assert!(sort_children("* P\n** only\n", Some(0), &kw(), "title", false).is_err());
        // A deeper first child doesn't hide its shallower siblings.
        assert!(sort_children("* P\n*** x\n** y\n*** z\n", Some(0), &kw(), "title", true).is_err());
        assert_eq!(s("* P\n*** x\n** b\n*** z\n** a\n", Some(0), "title", false), "* P\n*** x\n** a\n** b\n*** z\n");
        assert!(sort_children("no headings\n", None, &kw(), "title", false).is_err());
        assert!(sort_children(src, Some(0), &kw(), "size", false).is_err());
    }

    #[test]
    fn extracts_subtree_into_note() {
        // (new source, title, body) for an extract at LINE.
        let ex = |text: &str, line| {
            let mut got = (String::new(), String::new());
            extract_subtree(text, line, &kw(), |t, b| {
                got = (t.into(), b.into());
                Ok("N1".into())
            })
            .map(|s| (s, got.0, got.1))
        };
        let src = "* Top\n** TODO [#A] Plan [1/2] :work:\nSCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: old\n:END:\n\nintro\n*** Child\nc\n**** Deep\n\n** Next\n";
        let kept = "* Top\n** TODO [#A] Plan [1/2] :work:\nSCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: old\n:END:\n[[id:N1][Plan]]\n\n** Next\n";
        assert_eq!(ex(src, 7).unwrap(), (kept.into(), "Plan".into(), "intro\n* Child\nc\n** Deep".into()));
        // Last heading, no trailing newline, no body.
        assert_eq!(ex("* A\n* B [50%]", 1).unwrap(), ("* A\n* B [50%]\n[[id:N1][B]]".into(), "B".into(), String::new()));
        assert_eq!(ex("text\n", 0).unwrap_err(), "not on a heading");
        assert_eq!(ex("* TODO :tag:\n", 0).unwrap_err(), "the heading has no title");
        assert_eq!(extract_subtree("* A\n", 0, &kw(), |_, _| Err("boom".into())).unwrap_err(), "boom");
    }

    #[test]
    fn archive_done_moves_top_most_done_subtrees_in_order() {
        let kw = Kw { todo: vec!["TODO".into()], done: vec!["DONE".into(), "CANCELLED".into()] };
        let now = chrono::NaiveDateTime::parse_from_str("2026-10-02 14:30", "%Y-%m-%d %H:%M").unwrap();
        let src = "#+title: x\n* DONE A\n** TODO A1\n* TODO B\n** DONE B1\nnote\n*** DONE B1a\n** TODO B2\n* DONE C :ARCHIVE:\n* Old :ARCHIVE:\n** DONE D\n* DONE R\nSCHEDULED: <2026-10-01 Thu +1w>\n* CANCELLED E\n";
        let (s, a, n) = archive_done(src, "* earlier\n", "/n/x.org", now, &kw);
        assert_eq!(n, 3);
        assert_eq!(s, "#+title: x\n* TODO B\n** TODO B2\n* DONE C :ARCHIVE:\n* Old :ARCHIVE:\n** DONE D\n* DONE R\nSCHEDULED: <2026-10-01 Thu +1w>\n");
        let p = ":PROPERTIES:\n:ARCHIVE_TIME: 2026-10-02 Fri 14:30\n:ARCHIVE_FILE: /n/x.org\n:END:\n";
        assert_eq!(a, format!("* earlier\n* DONE A\n{p}** TODO A1\n* DONE B1\n{p}note\n** DONE B1a\n* CANCELLED E\n{p}"));
        assert_eq!(archive_done("* TODO a\n", "", "/n/x.org", now, &kw), ("* TODO a\n".into(), "".into(), 0));
        assert!(archive_done("* DONE a\n", "", "/n/x.org", now, &kw).1.starts_with("#    -*- mode: org -*-\n\n\nArchived entries from file /n/x.org\n\n* DONE a\n"));
    }

    #[test]
    fn many_keep_source_order() {
        let now = chrono::NaiveDateTime::parse_from_str("2026-10-02 14:30", "%Y-%m-%d %H:%M").unwrap();
        let src = "* A
* X
* B
** B1
* C
";
        let (s, d) = refile_many(src, &[4, 0, 2], "* T
", Some(0)).unwrap();
        assert_eq!((s.as_str(), d.as_str()), ("* X
", "* T
** A
** B
*** B1
** C
"));
        let (s, a) = archive_many(src, &[4, 0, 2], "", "/n/x.org", now).unwrap();
        assert_eq!(s, "* X
");
        let heads: Vec<&str> = a.lines().filter(|l| l.starts_with('*')).collect();
        assert_eq!(heads, ["* A", "* B", "** B1", "* C"]);
        assert!(refile_many("text\n", &[0], "", None).is_err());
    }

    #[test]
    fn same_many_shifts_target() {
        let src = "* A\n* T\n* B\n** B1\n* U\n* C\n";
        // target between marks: A cut above it, so T moves up one
        assert_eq!(refile_same_many(src, &[5, 0, 2], Some(1)).unwrap(), ("* T\n** A\n** B\n*** B1\n** C\n* U\n".into(), Some(0)));
        // target below all marks but C
        assert_eq!(refile_same_many(src, &[0, 2], Some(4)).unwrap(), ("* T\n* U\n** A\n** B\n*** B1\n* C\n".into(), Some(1)));
        // target above the marks
        assert_eq!(refile_same_many(src, &[2, 5], Some(0)).unwrap(), ("* A\n** B\n*** B1\n** C\n* T\n* U\n".into(), Some(0)));
        // top level: to the end
        assert_eq!(refile_same_many(src, &[0], None).unwrap(), ("* T\n* B\n** B1\n* U\n* C\n* A\n".into(), None));
        assert_eq!(refile_same_many(src, &[2], Some(3)).unwrap_err(), "can't refile a subtree under itself");
        assert_eq!(refile_same_many("* A\ntext\n", &[0], Some(1)).unwrap_err(), "refile target is not a heading");
        assert!(refile_same_many("text\n* A\n", &[0], Some(1)).is_err());
    }

    #[test]
    fn clone_with_time_shift() {
        let k = kw();
        // Weekly ×3: planning (time, repeater, warning kept, weekday recomputed), body and range stamps move; inactive ones don't.
        let t = "* A\n** TODO Check-in\nSCHEDULED: <2026-10-05 Mon 09:00 +1w> DEADLINE: <2026-10-06 Tue -1d>\n<2026-10-07 Wed>--<2026-10-08 Thu> [2026-10-01 Thu]\n* B\n";
        let r = clone_shift(t, 2, 3, "+1w", &k).unwrap();
        let want = |a: &str, b: &str, c: &str, d: &str| format!("** TODO Check-in\nSCHEDULED: <{a} 09:00 +1w> DEADLINE: <{b} -1d>\n<{c}>--<{d}> [2026-10-01 Thu]\n");
        assert_eq!(
            r,
            format!(
                "* A\n{}{}{}{}* B\n",
                want("2026-10-05 Mon", "2026-10-06 Tue", "2026-10-07 Wed", "2026-10-08 Thu"),
                want("2026-10-12 Mon", "2026-10-13 Tue", "2026-10-14 Wed", "2026-10-15 Thu"),
                want("2026-10-19 Mon", "2026-10-20 Tue", "2026-10-21 Wed", "2026-10-22 Thu"),
                want("2026-10-26 Mon", "2026-10-27 Tue", "2026-10-28 Wed", "2026-10-29 Thu"),
            )
        );
        // Monthly from the original date: Jan 31 → Feb 29 (leap year) → Mar 31, not clamped drift.
        let r = clone_shift("* TODO Pay\nDEADLINE: <2024-01-31 Wed>\n", 0, 2, "1m", &k).unwrap();
        assert_eq!(r, "* TODO Pay\nDEADLINE: <2024-01-31 Wed>\n* TODO Pay\nDEADLINE: <2024-02-29 Thu>\n* TODO Pay\nDEADLINE: <2024-03-31 Sun>\n");
        assert!(clone_shift("* TODO Pay\nDEADLINE: <2025-01-31 Fri>\n", 0, 1, "+1m", &k).unwrap().ends_with("DEADLINE: <2025-02-28 Fri>\n"));
        // Done → first todo keyword (children too); CLOSED, LOGBOOK, stray CLOCK lines and :ID: dropped from the copy only.
        let t = "* DONE [#A] Meet :work:\nCLOSED: [2026-10-02 Fri 10:00] SCHEDULED: <2026-10-02 Fri>\n:PROPERTIES:\n:ID: x\n:END:\n:LOGBOOK:\nCLOCK: [2026-10-02 Fri 09:00]--[2026-10-02 Fri 10:00] =>  1:00\n:END:\nCLOCK: [2026-10-01 Thu 09:00]--[2026-10-01 Thu 10:00] =>  1:00\nnotes\n** DONE Sub\nCLOSED: [2026-10-02 Fri 10:00]\n";
        let r = clone_shift(t, 9, 1, "1d", &k).unwrap();
        assert_eq!(r, format!("{t}* TODO [#A] Meet :work:\nSCHEDULED: <2026-10-03 Sat>\nnotes\n** TODO Sub\n"));
        // A task without stamps is copied as is; no trailing newline kept.
        assert_eq!(clone_shift("* x", 0, 2, "1d", &k).unwrap(), "* x\n* x\n* x");
        for (n, s) in [(1, "1h"), (1, "0d"), (1, "-1d"), (0, "1d"), (53, "1d"), (1, "w")] {
            assert!(clone_shift("* x\n", 0, n, s, &k).is_err(), "{n} {s}");
        }
        assert_eq!(clone_shift("text\n", 0, 1, "1d", &k).unwrap_err(), "not on a heading");
    }

    #[test]
    fn refile_archive_capture() {
        let src = "* Inbox\n** TODO Buy milk\nnote\n*** sub\n* Other\n";
        let (s, dst) = refile(src, 2, "#+title: P\n* Projects\n** Home\n* Later\n", Some(2)).unwrap();
        assert_eq!(s, "* Inbox\n* Other\n");
        assert_eq!(dst, "#+title: P\n* Projects\n** Home\n*** TODO Buy milk\nnote\n**** sub\n* Later\n");
        assert_eq!(refile_same(src, 1, Some(4)).unwrap(), "* Inbox\n* Other\n** TODO Buy milk\nnote\n*** sub\n");
        assert_eq!(refile_same(src, 1, None).unwrap(), "* Inbox\n* Other\n* TODO Buy milk\nnote\n** sub\n");
        assert!(refile_same(src, 1, Some(3)).is_err());
        // Copy: source untouched, :ID:s dropped (nested too), a drawer emptied by that goes, others stay.
        let src = "* Inbox\n** TODO Buy milk\n:PROPERTIES:\n:ID: a\n:END:\nnote\n*** sub\n:PROPERTIES:\n:id: b\n:EFFORT: 1h\n:END:\n* Other\n";
        let dst = "#+title: P\n* Projects\n** Home\n* Later\n";
        assert_eq!(refile_copy(src, 2, dst, Some(2)).unwrap(), "#+title: P\n* Projects\n** Home\n*** TODO Buy milk\nnote\n**** sub\n:PROPERTIES:\n:EFFORT: 1h\n:END:\n* Later\n");
        assert_eq!(refile_copy("* A\n:PROPERTIES:\n:END:\n", 0, "", None).unwrap(), "* A\n:PROPERTIES:\n:END:\n");
        assert_eq!(refile_copy("** A\n*** B\n", 0, "* X", None).unwrap(), "* X\n* A\n** B\n");
        assert_eq!(refile_copy("* A\n", 0, "x\n", Some(0)).unwrap_err(), "refile target is not a heading");
        assert_eq!(refile_copy("text\n", 0, "", None).unwrap_err(), "not on a heading");
        let t = "* A\n:PROPERTIES:\n:ID: a\n:END:\n** B\n* C\n";
        assert_eq!(refile_copy_same(t, 0, Some(5)).unwrap(), "* A\n:PROPERTIES:\n:ID: a\n:END:\n** B\n* C\n** A\n*** B\n");
        assert_eq!(refile_copy_same(t, 0, Some(0)).unwrap(), "* A\n:PROPERTIES:\n:ID: a\n:END:\n** B\n** A\n*** B\n* C\n");
        assert_eq!(refile_copy_same(t, 4, None).unwrap(), "* A\n:PROPERTIES:\n:ID: a\n:END:\n** B\n* C\n* B\n");
        let now = chrono::NaiveDateTime::parse_from_str("2026-10-02 14:30", "%Y-%m-%d %H:%M").unwrap();
        let (s, a) = archive("* DONE A\nSCHEDULED: <2026-10-01 Thu>\n* B\n", 0, "", "/n/x.org", now).unwrap();
        assert_eq!(s, "* B\n");
        assert!(a.ends_with("* DONE A\nSCHEDULED: <2026-10-01 Thu>\n:PROPERTIES:\n:ARCHIVE_TIME: 2026-10-02 Fri 14:30\n:ARCHIVE_FILE: /n/x.org\n:END:\n"), "{a}");
        assert_eq!(capture_insert("#+title: Inbox\n", Some("Tasks"), "* TODO new\n", &kw()), "#+title: Inbox\n* Tasks\n** TODO new\n");
        assert_eq!(capture_insert("* Tasks\n** old\n* Z\n", Some("Tasks"), "* TODO new", &kw()), "* Tasks\n** old\n** TODO new\n* Z\n");
        assert_eq!(capture_insert("", None, "* TODO x\n[2026-10-02 Fri]\n\n", &kw()), "* TODO x\n[2026-10-02 Fri]\n");
        assert_eq!(fmt_time(now, "daily/%Y-%m-%d.org").unwrap(), "daily/2026-10-02.org");
        assert_eq!(fmt_time(now, "%Q"), None);
        assert_eq!(task_entry("Call", Some("TODO"), Some("A"), vec!["home".into()], Some((d("2026-10-02"), None, None, None)), Some((d("2026-10-05"), Some("09:00".into()), None, None))),
            "* TODO [#A] Call :home:\nSCHEDULED: <2026-10-02 Fri> DEADLINE: <2026-10-05 Mon 09:00>\n");
        assert_eq!(task_entry("x", Some("TODO"), None, vec![], None, None), "* TODO x\n");
        assert_eq!(task_entry("x", Some("TODO"), None, vec![], Some((d("2026-10-02"), Some("09:00".into()), Some(".+2d/3d".into()), None)), None), "* TODO x\nSCHEDULED: <2026-10-02 Fri 09:00 .+2d/3d>\n");
    }

    #[test]
    fn templates() {
        let now = chrono::NaiveDateTime::parse_from_str("2026-10-02 14:30", "%Y-%m-%d %H:%M").unwrap();
        let body = "* %^{Title} %t\n%U %T %u 100%% %x %^{Who} %^{Title}\n%i%?";
        let names = |b: &str| template_prompts(b).into_iter().map(|p| format!("{}={}", p.name, p.kind)).collect::<Vec<_>>();
        assert_eq!(names(body), ["Title=text", "Who=text"]);
        // %^t / %^T / %^g: typed prompts, asked once each; dates read relative to now, tags as :a:b:.
        let typed = "* %^{X} %^g\nSCHEDULED: %^t %^T %^t\n";
        assert_eq!(names(typed), ["X=text", "^g=tags", "^t=date", "^T=datetime"]);
        let ans2 = |a: [&'static str; 2]| move |p: &str| match p { "^t" | "^T" => a[0].into(), "^g" => a[1].into(), _ => "x".into() };
        assert_eq!(expand_template(typed, now, "", ("", ""), ans2(["mon 9:00 +1w", "a b:c"])), "* x :a:b:c:\nSCHEDULED: <2026-10-05 Mon +1w> <2026-10-05 Mon 09:00 +1w> <2026-10-05 Mon +1w>\n");
        assert_eq!(expand_template(typed, now, "", ("", ""), ans2(["+1d", ""])), "* x \nSCHEDULED: <2026-10-03 Sat> <2026-10-03 Sat> <2026-10-03 Sat>\n");
        assert_eq!(expand_template("%^t|%^g|%^x", now, "", ("", ""), ans2(["junk", " : "])), "||%^x");
        let ans = |p: &str| if p == "Title" { "Sync".into() } else { "Ann".into() };
        let e = expand_template(body, now, "sel", ("", ""), ans);
        assert_eq!(e, "* Sync <2026-10-02 Fri>\n[2026-10-02 Fri 14:30] <2026-10-02 Fri 14:30> [2026-10-02 Fri] 100% %x Ann Sync\nsel\u{1}");
        assert_eq!(expand_template("%^{open %", now, "", ("", ""), ans), "%^{open %");
        // %a / %f: the link back and file name, inserted literally; empty with no note open.
        let here = ("[[file:a.org::*50%% off][50%% off]]", "a.org");
        assert_eq!(expand_template("* x\nFrom %a in %f\n", now, "", here, ans), "* x\nFrom [[file:a.org::*50%% off][50%% off]] in a.org\n");
        assert_eq!(expand_template("* x %a%f.\n", now, "", ("", ""), ans), "* x .\n");
        let (t, l, c) = capture_template("* Meetings\n* Z\n", Some("Meetings"), None, &e, &kw());
        assert_eq!(t, "* Meetings\n** Sync <2026-10-02 Fri>\n[2026-10-02 Fri 14:30] <2026-10-02 Fri 14:30> [2026-10-02 Fri] 100% %x Ann Sync\nsel\n* Z\n");
        assert_eq!((l, c), (3, 3));
        assert_eq!(capture_template("", None, None, "* Ä\n", &kw()), ("* Ä\n".into(), 0, 3));
        // %? ending the body leaves no blank line; one mid-body stays put.
        let e = expand_template("* N\n%U\n%i%?\n", now, "", ("", ""), ans);
        assert_eq!(capture_template("", None, None, &e, &kw()), ("* N\n[2026-10-02 Fri 14:30]\n".into(), 1, 22));
        assert_eq!(capture_template("", None, None, "* N\n\u{1}\nx\n", &kw()), ("* N\n\nx\n".into(), 1, 0));
        // Multi-line %i lines up with the line it's inserted on.
        assert_eq!(expand_template("* N\n  - %i\n%i", now, "a\n\nb", ("", ""), ans), "* N\n  - a\n\n  b\na\n\nb");
    }

    #[test]
    fn template_date_offsets() {
        let now = chrono::NaiveDateTime::parse_from_str("2026-10-02 14:30", "%Y-%m-%d %H:%M").unwrap();
        let names = |b: &str| template_prompts(b).into_iter().map(|p| format!("{}={}", p.name, p.kind)).collect::<Vec<_>>();
        // An anchor used in %{…} is a date prompt, asked once, whether it first appears as %^{…} or %{…}.
        let body = "* %^{Launch} %^{Who}\n** TODO Prep\nDEADLINE: %{Launch-2w}\n** TODO Ship\nSCHEDULED: %{Launch}\n** Retro %{Go-live+3d}\n";
        assert_eq!(names(body), ["Launch=date", "Who=text", "Go-live=date"]);
        assert_eq!(names("%{X+1d} %^{X} %%{Y}"), ["X=date"]);
        let ans = |a: &'static str| move |p: &str| if p == "Who" { "Ann".to_string() } else { a.into() };
        // A plain %^{Launch} inserts the raw answer; %{…} the (shifted) date.
        assert_eq!(expand_template(body, now, "", ("", ""), ans("2026-11-20")),
            "* 2026-11-20 Ann\n** TODO Prep\nDEADLINE: <2026-11-06 Fri>\n** TODO Ship\nSCHEDULED: <2026-11-20 Fri>\n** Retro <2026-11-23 Mon>\n");
        let x = |t: &str, a: &'static str| expand_template(t, now, "", ("", ""), ans(a));
        assert_eq!(x("%{L+1d}|%{L+1w}|%{L+1m}|%{L+1y}", "2026-01-31"), "<2026-02-01 Sun>|<2026-02-07 Sat>|<2026-02-28 Sat>|<2027-01-31 Sun>");
        assert_eq!(x("%{L+1m}|%{L-1y}|%{L-1m}", "2028-01-31"), "<2028-02-29 Tue>|<2027-01-31 Sun>|<2027-12-31 Fri>");
        assert_eq!(x("%{L-3d}", "+1w"), "<2026-10-06 Tue>");
        // Unreadable answer, missing brace, empty name and %% stay literal.
        assert_eq!(x("%{L+1d} %{L %{} %%{L}", "junk"), "%{L+1d} %{L %{} %{L}");
    }

    #[test]
    fn datetree() {
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let cap = |dst: &str, h: Option<&str>, d: &str| capture_template(dst, h, Some(day(d)), "* E\n** sub\n", &kw()).0;
        // Creates every level, then reuses them for a second entry that day.
        let t = cap("#+title: Log\n", None, "2026-11-11");
        assert_eq!(t, "#+title: Log\n* 2026\n** 2026-11 November\n*** 2026-11-11 Wednesday\n**** E\n***** sub\n");
        assert_eq!(cap(&t, None, "2026-11-11"), "#+title: Log\n* 2026\n** 2026-11 November\n*** 2026-11-11 Wednesday\n**** E\n***** sub\n**** E\n***** sub\n");
        // A new month goes between the existing ones; Emacs-made days with other text are reused.
        let t = "* 2026\n** 2026-10 Oct\n*** 2026-10-02 fre\n**** a\n** 2026-12 December\n* Notes\n";
        assert_eq!(cap(t, None, "2026-11-11"), "* 2026\n** 2026-10 Oct\n*** 2026-10-02 fre\n**** a\n** 2026-11 November\n*** 2026-11-11 Wednesday\n**** E\n***** sub\n** 2026-12 December\n* Notes\n");
        assert_eq!(cap(t, None, "2026-10-02"), "* 2026\n** 2026-10 Oct\n*** 2026-10-02 fre\n**** a\n**** E\n***** sub\n** 2026-12 December\n* Notes\n");
        // Under a heading (created if missing), looking only below it: the top-level 2026 isn't reused.
        assert_eq!(cap("* 2026\n* Log\n** old\n* Z\n", Some("Log"), "2026-01-05"), "* 2026\n* Log\n** old\n** 2026\n*** 2026-01 January\n**** 2026-01-05 Monday\n***** E\n****** sub\n* Z\n");
        assert_eq!(cap("", Some("Log"), "2026-01-05"), "* Log\n** 2026\n*** 2026-01 January\n**** 2026-01-05 Monday\n***** E\n****** sub\n");
        // Never reorders: out-of-order existing headings stay exactly as they were, the new year goes before the first later one.
        let before = "* 2027\n** 2027-01 January\n* 2025\n* Ideas\n* 2024\n";
        assert_eq!(cap(before, None, "2026-03-01"), "* 2026\n** 2026-03 March\n*** 2026-03-01 Sunday\n**** E\n***** sub\n* 2027\n** 2027-01 January\n* 2025\n* Ideas\n* 2024\n");
    }

    #[test]
    fn planning() {
        let t = "* TODO A\nbody\n";
        let s = set_planning(t, 1, "SCHEDULED", Some((d("2026-10-02"), None, None, None)));
        assert_eq!(s, "* TODO A\nSCHEDULED: <2026-10-02 Fri>\nbody\n");
        let s = set_planning(&s, 0, "DEADLINE", Some((d("2026-10-09"), Some("09:00".into()), None, None)));
        assert_eq!(s, "* TODO A\nSCHEDULED: <2026-10-02 Fri> DEADLINE: <2026-10-09 Fri 09:00>\nbody\n");
        let s = set_planning(&s, 0, "SCHEDULED", None);
        assert_eq!(s, "* TODO A\nDEADLINE: <2026-10-09 Fri 09:00>\nbody\n");
        assert_eq!(set_planning(&s, 0, "DEADLINE", None), t);
    }

    #[test]
    fn queries() {
        let t = d("2026-10-02");
        let doc = "* NEXT [#A] Write report :work:\nDEADLINE: <2026-10-05 Mon>\n* TODO Call mum :home:\nSCHEDULED: <2026-10-02 Fri>\n\
* TODO [#B] Plan trip :home:work:\nSCHEDULED: <2026-10-20 Tue> DEADLINE: <2026-11-01 Sun>\n* DONE Old report :work:\n";
        let files = [Arc::new(parse(Path::new("/n/inbox.org"), doc, &kw())), Arc::new(parse(Path::new("/n/projects.org"), "* TODO Report draft\n", &kw()))];
        let q = |s: &str| {
            let (f, done) = query(s, t, &kw(), |_| None, |_, _| false).unwrap();
            todos(&files, &kw(), done, f, t).into_iter().map(|i| i.title).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(q(""), "Write report, Plan trip, Call mum, Report draft");
        assert_eq!(q("todo:next"), "Write report");
        assert_eq!(q("tag:work"), "Write report, Plan trip");
        assert_eq!(q("-tag:home"), "Write report, Report draft");
        // Inherited tags: #+FILETAGS and ancestors, popped on a sibling.
        let inh = [Arc::new(parse(Path::new("/n/acme.org"), "#+FILETAGS: :client:\n* Acme :work:\n** TODO Invoice :money:\n*** TODO Send\n\
* TODO Lunch\n", &kw()))];
        let h = &inh[0].headlines;
        assert_eq!((h[0].inherited.clone(), h[1].tags.clone(), h[1].inherited.clone()), (vec!["client".into()], vec!["money".into()], vec!["client".into(), "work".into()]));
        assert_eq!((h[2].inherited.clone(), h[3].inherited.clone()), (vec!["client".to_string(), "work".into(), "money".into()], vec!["client".to_string()]));
        let iq = |s: &str| todos(&inh, &kw(), false, query(s, t, &kw(), |_| None, |_, _| false).unwrap().0, t).into_iter().map(|i| i.title).collect::<Vec<_>>().join(", ");
        assert_eq!(iq("tag:work"), "Invoice, Send");
        assert_eq!(iq("-tag:work"), "Lunch");
        assert_eq!(iq("tag:client"), "Invoice, Send, Lunch");
        assert_eq!(all_tags(&inh), vec!["client", "money", "work"]);
        // Subtrees archived in place (:ARCHIVE:) are skipped by todos() and agenda().
        let arc = [Arc::new(parse(Path::new("/n/a.org"), "* Old :ARCHIVE:\n** TODO Stale\nSCHEDULED: <2026-10-02 Fri>\n*** TODO Deeper\n\
* TODO Done here :ARCHIVE:\n* Live\n** TODO Fresh\nSCHEDULED: <2026-10-02 Fri>\n", &kw()))];
        let all = |_: &OrgFile, _: &Headline| true;
        assert_eq!(todos(&arc, &kw(), true, all, t).into_iter().map(|i| i.title).collect::<Vec<_>>(), vec!["Fresh"]);
        assert_eq!(agenda(&arc, &kw(), t, 1, t).into_iter().map(|i| i.title).collect::<Vec<_>>(), vec!["Fresh"]);
        assert_eq!(q("pri:A"), "Write report");
        assert_eq!(q("file:proj"), "Report draft");
        assert_eq!(q("-file:inbox"), "Report draft");
        assert_eq!(q("due:<+7d"), "Write report");
        assert_eq!(q("due:2026-10-05"), "Write report");
        assert_eq!(q("due:>=+1w"), "Plan trip");
        assert_eq!(q("scheduled:today"), "Call mum");
        assert_eq!(q("scheduled:<=today"), "Call mum");
        assert_eq!(q("scheduled:>today"), "Plan trip");
        assert_eq!(q("REPORT"), "Write report, Report draft");
        assert_eq!(q("todo:DONE"), "Old report");
        assert_eq!(q("todo:done report"), "Old report");
        assert_eq!(q("-todo:DONE report"), "Write report, Report draft"); // done ones still left out
        assert_eq!(q("due:none"), "Call mum, Report draft");
        assert_eq!(q("due:any"), "Write report, Plan trip");
        assert_eq!(q("scheduled:none"), "Write report, Report draft");
        assert_eq!(q("-scheduled:any"), "Write report, Report draft");
        assert_eq!(q("scheduled:any due:none"), "Call mum");
        assert_eq!(q("\"write report\""), "Write report");
        assert_eq!(q("\"report\" draft"), "Report draft");
        assert_eq!(q("-\"call mum\" -\"plan trip\""), "Write report, Report draft");
        assert_eq!(q("\"plan  trip\""), ""); // phrase spacing is literal
        assert_eq!(q("\"due:none\""), ""); // quoted means title text, not a term
        assert_eq!(q("\"unclosed phrase"), "");
        // #+TAGS groups: tag:group matches members (own file only), nested, cycle-safe, brace-less lines ignored
        let g = [Arc::new(parse(Path::new("/n/g.org"), "#+TAGS: { @work : @office(o) @Home }\n#+tags: [ @all : @work @all ]\n#+TAGS: foo bar\n* TODO A :@office:\n* TODO B :@home:\n* TODO C :bar:\n", &kw())),
            Arc::new(parse(Path::new("/n/h.org"), "* TODO D :@office:\n", &kw()))];
        let t2 = |s: &str| { let (f, _) = query(s, t, &kw(), |_| None, |_, _| false).unwrap(); todos(&g, &kw(), false, f, t).into_iter().map(|i| i.title).collect::<Vec<_>>() };
        assert_eq!(t2("tag:@work"), ["A", "B"]);
        assert_eq!(t2("tag:@ALL"), ["A", "B"]);
        assert_eq!(t2("-tag:@work"), ["C", "D"]);
        assert_eq!(t2("tag:bar tag:foo"), Vec::<String>::new());
        assert_eq!(q("tag:work -tag:home report"), "Write report");
        assert_eq!(q("tag:\"work\" file:\"inbox\""), "Write report, Plan trip");
        assert_eq!(q("-tag:\"home\" todo:\"next\""), "Write report");
        assert_eq!(q("-file:\"my notes\" -tag:\"x y\" report"), "Write report, Report draft");
        let mine = [Arc::new(parse(Path::new("/n/my notes.org"), "* TODO My idea :idea:\n", &kw()))];
        let (f, _) = query("file:\"MY NOTES\" tag:\"idea\" -tag:\"x y\"", t, &kw(), |_| None, |_, _| false).unwrap();
        assert_eq!(todos(&mine, &kw(), false, f, t).len(), 1);
        // -tag:someday hides own, inherited and #+filetags parked tasks (#856)
        let park = [Arc::new(parse(Path::new("/n/a.org"), "* TODO [#A] Own :someday:\n* TODO Proj :someday:\n** TODO [#A] Kid\n* TODO [#A] Live\n", &kw())),
            Arc::new(parse(Path::new("/n/b.org"), "#+filetags: :someday:\n* TODO [#A] File\n", &kw()))];
        let (f, _) = query("scheduled:none due:none pri:A -tag:someday", t, &kw(), |_| None, |_, _| false).unwrap();
        assert_eq!(todos(&park, &kw(), false, f, t).into_iter().map(|i| i.title).collect::<Vec<_>>(), ["Live"]);
        assert_eq!(q("todo:TODO tag:home scheduled:<+1m"), "Plan trip, Call mum");
        assert_eq!(q("report -pri:a"), "Report draft");
        assert!(query("due:<someday", t, &kw(), |_| None, |_, _| false).is_err());
        // closed: (pre-CLOSED done tasks, like Old report, never match a date)
        let fin = [Arc::new(parse(Path::new("/n/log.org"), "* DONE Shipped :work:\nCLOSED: [2026-09-29 Tue 10:00]\n\
* DONE Ancient\nCLOSED: [2026-08-01 Sat]\n* DONE Today\nCLOSED: [2026-10-02 Fri 08:00]\n* DONE Unstamped\n* TODO Open\n", &kw()))];
        let c = |s: &str| {
            let (f, done) = query(s, t, &kw(), |_| None, |_, _| false).unwrap();
            (todos(&fin, &kw(), done, f, t).into_iter().map(|i| i.title).collect::<Vec<_>>().join(", "), done)
        };
        assert_eq!(c("closed:>=-7d"), ("Shipped, Today".into(), true));
        assert_eq!(c("closed:>=-7d tag:work"), ("Shipped".into(), true));
        assert_eq!(c("closed:today"), ("Today".into(), true));
        assert_eq!(c("closed:<2026-09-01"), ("Ancient".into(), true));
        assert_eq!(c("-closed:any"), ("Open".into(), false));
        assert_eq!(c("closed:none"), ("Open".into(), false));
        assert_eq!(c("closed:none todo:DONE"), ("Unstamped".into(), true));
        // effort: unestimated tasks match only none / -any
        let est = [Arc::new(parse(Path::new("/n/e.org"), "* TODO Quick\n:PROPERTIES:\n:EFFORT: 0:20\n:END:\n* TODO Hour\n:PROPERTIES:\n:EFFORT: 1h\n:END:\n* TODO Long\n:PROPERTIES:\n:EFFORT: 3:00\n:END:\n* TODO Vague\n", &kw()))];
        let e = |s: &str| {
            let (f, done) = query(s, t, &kw(), |_| None, |_, _| false).unwrap();
            assert!(!done);
            todos(&est, &kw(), done, f, t).into_iter().map(|i| i.title).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(e("effort:<=30"), "Quick");
        assert_eq!(e("effort:>1h"), "Long");
        assert_eq!(e("effort:>=60"), "Hour, Long");
        assert_eq!(e("effort:1h"), "Hour");
        assert_eq!(e("effort:<=0:30"), "Quick");
        assert_eq!(e("effort:none"), "Vague");
        assert_eq!(e("-effort:any"), "Vague");
        assert_eq!(e("effort:any -effort:<1h"), "Hour, Long");
        assert!(query("effort:<soon", t, &kw(), |_| None, |_, _| false).is_err());
        // spent: / over: against clocked minutes (Quick 25 of 20, Hour 30 of 60, Vague 10, Long none)
        let sp = |h: &Headline| match h.title.as_str() { "Quick" => Some(25), "Hour" => Some(30), "Vague" => Some(10), _ => None };
        let st = |s: &str| todos(&est, &kw(), false, query(s, t, &kw(), sp, |_, _| false).unwrap().0, t).into_iter().map(|i| i.title).collect::<Vec<_>>().join(", ");
        assert_eq!(st("over:yes"), "Quick");
        assert_eq!(st("over:no"), "Hour, Long, Vague"); // unestimated never runs over
        assert_eq!(st("-over:yes effort:any"), "Hour, Long");
        assert_eq!(st("spent:>=0:25"), "Quick, Hour");
        assert_eq!(st("spent:<30"), "Quick, Vague");
        assert_eq!(st("spent:none"), "Long");
        assert_eq!(st("spent:any effort:none"), "Vague");
        assert!(query("over:maybe", t, &kw(), sp, |_, _| false).is_err());
        assert!(query("spent:>lots", t, &kw(), sp, |_, _| false).is_err());
    }

    #[test]
    fn dates() {
        let t = d("2026-10-02"); // Friday
        assert_eq!(read_date("", t), Some((t, None, None, None)));
        assert_eq!(read_date("+3d", t).unwrap().0, d("2026-10-05"));
        assert_eq!(read_date("+1w 14:00", t), Some((d("2026-10-09"), Some("14:00".into()), None, None)));
        assert_eq!(read_date("mon", t).unwrap().0, d("2026-10-05"));
        assert_eq!(read_date("fri", t).unwrap().0, d("2026-10-09"));
        assert_eq!(read_date("12-24", t).unwrap().0, d("2026-12-24"));
        assert_eq!(read_date("2027-01-01", t).unwrap().0, d("2027-01-01"));
        assert_eq!(read_date("15", t).unwrap().0, d("2026-10-15"));
        assert_eq!(read_date("nonsense", t), None);
        // Only a clock time (or range) may follow the date (#448).
        for bad in ["fri foo", "+1w 14:00 x", "fri 25:00", "fri 9:60", "fri 9:5", "fri 10:00-", "14:00 x"] {
            assert_eq!(read_date(bad, t), None, "{bad}");
        }
        assert_eq!(read_date("fri 9:30", t).unwrap().1.as_deref(), Some("09:30"));
        assert_eq!(read_date("fri 10:00-11:30", t).unwrap().1.as_deref(), Some("10:00-11:30"));
        assert_eq!(read_date("8:15", t), Some((t, Some("08:15".into()), None, None)));
        // One repeater may follow the date and/or time (#449).
        assert_eq!(read_date("fri +1w", t), Some((d("2026-10-09"), None, Some("+1w".into()), None)));
        assert_eq!(read_date("mon 9:00 .+1d", t), Some((d("2026-10-05"), Some("09:00".into()), Some(".+1d".into()), None)));
        assert_eq!(read_date("today ++1m", t), Some((t, None, Some("++1m".into()), None)));
        assert_eq!(read_date("today .+2d/3d", t).unwrap().2.as_deref(), Some(".+2d/3d"));
        for bad in ["fri +1w +1d", "fri +1x", "fri 9:00 9:30"] {
            assert_eq!(read_date(bad, t), None, "{bad}");
        }
        // One warning cookie may follow too (#461); a leading "-3d" stays a date.
        assert_eq!(read_date("fri -3d", t), Some((d("2026-10-09"), None, None, Some("-3d".into()))));
        assert_eq!(read_date("fri 14:00 +1w -2d", t), Some((d("2026-10-09"), Some("14:00".into()), Some("+1w".into()), Some("-2d".into()))));
        assert_eq!(read_date("-3d", t), Some((d("2026-09-29"), None, None, None)));
        for bad in ["fri -3d -1w", "fri -3x", "fri -3", "fri --3d"] {
            assert_eq!(read_date(bad, t), None, "{bad}");
        }
    }

    #[test]
    fn relative_date_words() {
        let t = d("2026-10-02"); // Friday
        let r = |s: &str| read_date_ws(s, t, Weekday::Mon).map(|w| w.0);
        assert_eq!(r("in 3 days"), Some(d("2026-10-05")));
        assert_eq!(r("In 1 Day"), Some(d("2026-10-03")));
        assert_eq!(r("in 2 weeks"), Some(d("2026-10-16")));
        assert_eq!(r("in 1 month"), Some(d("2026-11-02")));
        assert_eq!(r("in 1 year"), Some(d("2027-10-02")));
        assert_eq!(r("in 0 days"), Some(t));
        // "next fri" is the coming one + 7, also when today is Friday; a bare "fri" stays the coming one.
        assert_eq!(r("next fri"), Some(d("2026-10-16")));
        assert_eq!(r("fri"), Some(d("2026-10-09")));
        assert_eq!(r("next monday"), Some(d("2026-10-12")));
        assert_eq!(r("next week"), Some(d("2026-10-05")));
        assert_eq!(r("next month"), Some(d("2026-11-01")));
        assert_eq!(r("eow"), Some(d("2026-10-04")));
        assert_eq!(r("end of week"), Some(d("2026-10-04")));
        assert_eq!(r("eom"), Some(d("2026-10-31")));
        assert_eq!(r("End of Month"), Some(d("2026-10-31")));
        assert_eq!(read_date_ws("eom", d("2026-10-31"), Weekday::Mon).unwrap().0, d("2026-10-31"));
        assert_eq!(read_date_ws("eom", d("2028-02-03"), Weekday::Mon).unwrap().0, d("2028-02-29"));
        assert_eq!(read_date_ws("next month", d("2026-12-15"), Weekday::Mon).unwrap().0, d("2027-01-01"));
        // The week start shifts "next week" and "eow".
        assert_eq!(read_date_ws("next week", t, Weekday::Sun).unwrap().0, d("2026-10-04"));
        assert_eq!(read_date_ws("eow", t, Weekday::Sun).unwrap().0, d("2026-10-03"));
        assert_eq!(read_date_ws("eow", d("2026-10-04"), Weekday::Mon).unwrap().0, d("2026-10-04"));
        // Time, repeater and warning still follow.
        assert_eq!(read_date_ws("next fri 14:00 +1w -2d", t, Weekday::Mon), Some((d("2026-10-16"), Some("14:00".into()), Some("+1w".into()), Some("-2d".into()))));
        assert_eq!(read_date_ws("in 3 days 9:00", t, Weekday::Mon).unwrap().1.as_deref(), Some("09:00"));
        for bad in ["next", "next foo", "in 3", "in three days", "in 3 fortnights", "end of", "eom x", "this", "this foo", "eoy x", "mon+1", "fri-3", "+2foo", "next fri-1", "next fri foo"] {
            assert_eq!(r(bad), None, "{bad}");
        }
        assert_eq!(r("this fri"), Some(d("2026-10-09")));
        assert_eq!(r("this mon 9:00"), Some(d("2026-10-05")));
        assert_eq!(r("next year"), Some(d("2027-01-01")));
        assert_eq!(r("eoy"), Some(d("2026-12-31")));
        assert_eq!(r("End of Year"), Some(d("2026-12-31")));
        // org's "+2tue" / "-wed": the n-th such day from today / the last one before it.
        assert_eq!(r("+tue"), Some(d("2026-10-06")));
        assert_eq!(r("+2tue"), Some(d("2026-10-13")));
        assert_eq!(r("+1fri"), Some(d("2026-10-09")));
        assert_eq!(r("-wed"), Some(d("2026-09-30")));
        assert_eq!(r("-2fri"), Some(d("2026-09-18")));
        assert_eq!(r("-fri"), Some(d("2026-09-25"))); // a week back when today is that day
        assert_eq!(r("+2d"), Some(d("2026-10-04")));
        assert_eq!(r("-1w"), Some(d("2026-09-25")));
        assert_eq!(r("+1y"), Some(d("2027-10-02")));
        // A huge offset is no date rather than a chrono overflow panic (#1636).
        for huge in ["+99999999d", "-99999999d", "-99999999w", "+99999999w", "+99999999tue", "-99999999wed", "+4294967295y", "-4294967295y", "+99999999999999999999tue", "in 99999999 days"] {
            assert_eq!(r(huge), None, "{huge}");
        }
        assert_eq!(read_past_date("-99999999d", t), None);
        assert_eq!(r("friday"), Some(d("2026-10-09")));
        // A bare "month" keeps its old reading (it starts with "mon").
        assert_eq!(r("month"), r("mon"));
        assert_eq!(read_date("next fri", t).unwrap().0, d("2026-10-16"));
    }

    #[test]
    fn month_day_and_bare_day_roll_forward() {
        let t = d("2026-10-02");
        let day = |s: &str, t: NaiveDate| read_date(s, t).map(|w| w.0);
        assert_eq!(day("03-01", t), Some(d("2027-03-01")));
        assert_eq!(day("10-02", t), Some(t));
        assert_eq!(day("12-24", t), Some(d("2026-12-24")));
        assert_eq!(day("02-29", t), Some(d("2028-02-29")));
        assert_eq!(day("2026-03-01", t), Some(d("2026-03-01"))); // explicit years stay
        assert_eq!(day("1", t), Some(d("2026-11-01")));
        assert_eq!(day("2", t), Some(t));
        assert_eq!(day("15", t), Some(d("2026-10-15")));
        assert_eq!(day("31", d("2026-11-05")), Some(d("2026-12-31")));
        assert_eq!(day("30", d("2027-01-31")), Some(d("2027-03-30")));
        assert_eq!(day("03-01 9:00 +1w", t), Some(d("2027-03-01")));
        assert_eq!(day("02-30", t), None);
        assert_eq!(day("32", t), None);
        // The other callers follow (query filters).
        let (f, _) = query("scheduled:>=03-01", t, &kw(), |_| None, |_, _| false).unwrap();
        let h = parse(Path::new("/n/a.org"), "* TODO A\nSCHEDULED: <2027-03-02 Tue>\n* TODO B\nSCHEDULED: <2026-11-02 Mon>\n", &kw());
        let hit: Vec<_> = h.headlines.iter().filter(|x| f(&h, x)).map(|x| x.title.clone()).collect();
        assert_eq!(hit, vec!["A"]);
    }

    #[test]
    fn month_names_and_am_pm() {
        let t = d("2026-10-02"); // Friday
        let r = |s: &str| read_date(s, t);
        let day = |s: &str| r(s).map(|w| w.0);
        let time = |s: &str| r(s).and_then(|w| w.1);
        // No year: the next one on or after today.
        assert_eq!(day("jun 5"), Some(d("2027-06-05")));
        assert_eq!(day("5 June"), Some(d("2027-06-05")));
        assert_eq!(day("oct 2"), Some(t));
        assert_eq!(day("Dec. 24th"), Some(d("2026-12-24")));
        assert_eq!(day("sept 1st"), Some(d("2027-09-01")));
        assert_eq!(day("5 june 2028"), Some(d("2028-06-05")));
        assert_eq!(day("june 5th, 2025"), Some(d("2025-06-05")));
        // Feb 29 without a year: this year, then next, else nothing.
        assert_eq!(day("feb 29"), None);
        assert_eq!(read_date("feb 29", d("2027-03-01")).unwrap().0, d("2028-02-29"));
        for bad in ["feb 30", "jun 32", "jun", "ju 5", "jun 5 x", "5 foo"] {
            assert_eq!(r(bad), None, "{bad}");
        }
        // am/pm and noon, alone, after a date, joined across a space, in ranges.
        assert_eq!(time("3pm"), Some("15:00".into()));
        assert_eq!(day("3pm"), Some(t));
        assert_eq!(time("fri 3:30PM"), Some("15:30".into()));
        assert_eq!(time("fri 3 pm"), Some("15:00".into()));
        assert_eq!(time("12am"), Some("00:00".into()));
        assert_eq!(time("12pm"), Some("12:00".into()));
        assert_eq!(time("tomorrow noon"), Some("12:00".into()));
        assert_eq!(time("fri 9am-10:30am"), Some("09:00-10:30".into()));
        assert_eq!(r("jun 5 3pm +1y"), Some((d("2027-06-05"), Some("15:00".into()), Some("+1y".into()), None)));
        assert_eq!(r("next fri 3pm"), Some((d("2026-10-16"), Some("15:00".into()), None, None)));
        assert_eq!(day("in 3 days"), Some(d("2026-10-05")));
        for bad in ["0pm", "13pm", "fri 13 pm", "fri 3 p", "fri 3:60pm", "pm", "fri 15 am"] {
            assert_eq!(r(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_hours_and_minutes_from_now() {
        let at = |h, m| d("2026-10-05").and_hms_opt(h, m, 42).unwrap(); // seconds are dropped
        let r = |s: &str, now| read_date_at(s, now).map(|w| (w.0.to_string(), w.1.unwrap_or_default(), w.2, w.3));
        let ok = |d: &str, t: &str| Some((d.to_string(), t.to_string(), None, None));
        assert_eq!(r("in 2 hours", at(14, 5)), ok("2026-10-05", "16:05"));
        assert_eq!(r("In 1 Hour", at(14, 5)), ok("2026-10-05", "15:05"));
        assert_eq!(r("in 5 hours", at(22, 0)), ok("2026-10-06", "03:00")); // rolls over midnight
        assert_eq!(r("in 90 minutes", at(9, 45)), ok("2026-10-05", "11:15"));
        assert_eq!(r("in 30 min", at(9, 45)), ok("2026-10-05", "10:15"));
        assert_eq!(r("in 1 minute", at(9, 45)), ok("2026-10-05", "09:46"));
        assert_eq!(r("in 2h", at(9, 0)), ok("2026-10-05", "11:00"));
        assert_eq!(r("in 15mins", at(9, 0)), ok("2026-10-05", "09:15"));
        assert_eq!(r("in 0 hours", at(9, 0)), ok("2026-10-05", "09:00"));
        assert_eq!(r("in 2 hours -1d", at(9, 0)), Some(("2026-10-05".into(), "11:00".into(), None, Some("-1d".into()))));
        assert_eq!(r("in 2 hours 14:00", at(9, 0)), None); // a second time
        assert_eq!(r("in 2m", at(9, 0)), None); // m is months in org, not minutes
        assert_eq!(r("in 99999999999999999999 hours", at(9, 0)), None);
        assert_eq!(r("in 3 days", at(9, 0)), Some(("2026-10-08".into(), String::new(), None, None))); // everything else as read_date
        assert_eq!(r("fri 14:00", at(9, 0)), ok("2026-10-09", "14:00"));
        assert!(read_date("in 2 hours", d("2026-10-05")).is_none()); // date-only prompts
        assert!(read_past_date("in 2 hours", d("2026-10-05")).is_none());
    }

    #[test]
    fn reads_past_dates() {
        let t = d("2026-10-05"); // Monday
        assert_eq!(read_past_date("fri", t).unwrap().0, d("2026-10-02"));
        assert_eq!(read_past_date("mon", t).unwrap().0, d("2026-09-28"));
        assert_eq!(read_past_date("tue 9:00", t).unwrap().0, d("2026-09-29"));
        assert_eq!(read_past_date("yesterday", t).unwrap().0, d("2026-10-04"));
        assert_eq!(read_past_date("today", t).unwrap().0, t);
        assert_eq!(read_past_date("-2d", t).unwrap().0, d("2026-10-03"));
        assert_eq!(read_past_date("2026-10-05", t).unwrap().0, t);
        assert_eq!(read_past_date("2026-10-06", t), None);
        assert_eq!(read_past_date("tomorrow", t), None);
        assert_eq!(read_past_date("-wed", t).unwrap().0, d("2026-09-30"));
        for future in ["next fri", "in 3 days", "eow", "eom", "end of month", "next week", "this fri", "eoy", "next year", "end of year", "+2tue"] {
            assert_eq!(read_past_date(future, t), None, "{future}");
        }
        // "MM-DD" and a bare day of month: the latest one on or before today.
        assert_eq!(read_past_date("03-01", t).unwrap().0, d("2026-03-01"));
        assert_eq!(read_past_date("12-24", t).unwrap().0, d("2025-12-24"));
        assert_eq!(read_past_date("10-05", t).unwrap().0, t);
        assert_eq!(read_past_date("02-29", t).unwrap().0, d("2024-02-29"));
        assert_eq!(read_past_date("20", t).unwrap().0, d("2026-09-20"));
        assert_eq!(read_past_date("5", t).unwrap().0, t);
        assert_eq!(read_past_date("31", t).unwrap().0, d("2026-08-31"));
        assert_eq!(read_past_date("03-01 9:00", t), Some((d("2026-03-01"), Some("09:00".into()), None, None)));
        // A month and day without a year is the latest one on or before today, in both orders.
        assert_eq!(read_past_date("jun 5", t).unwrap().0, d("2026-06-05"));
        assert_eq!(read_past_date("5 jun 3pm", t), Some((d("2026-06-05"), Some("15:00".into()), None, None)));
        // "5 pm" / "11 AM" are today's times, not a day of month (#1637).
        assert_eq!(read_past_date("5 pm", t), Some((t, Some("17:00".into()), None, None)));
        assert_eq!(read_past_date("11 AM", t), Some((t, Some("11:00".into()), None, None)));
        assert_eq!(read_past_date("oct 5", t).unwrap().0, t);
        assert_eq!(read_past_date("dec 24", t).unwrap().0, d("2025-12-24"));
        assert_eq!(read_past_date("24 Dec", t).unwrap().0, d("2025-12-24"));
        assert_eq!(read_past_date("dec 24 2026", t), None);
        assert_eq!(read_past_date("jun 5 2025", t).unwrap().0, d("2025-06-05"));
        assert_eq!(read_past_date("feb 29", t), None);
    }

    #[test]
    fn heading_id() {
        let k = kw();
        let src = "intro
* TODO [#A] Parent :t:
SCHEDULED: <2026-10-02 Fri>
text
** Child
body
";
        // planning line: drawer goes below it, title is clean
        let (t, id, title) = ensure_heading_id(src, 3, &k);
        assert_eq!(title, "Parent");
        assert_eq!(t.lines().nth(3).unwrap(), ":PROPERTIES:");
        assert_eq!(t.lines().nth(4).unwrap(), format!(":ID: {id}"));
        assert!(t.contains("** Child
body") && !t.contains("Child
:PROPERTIES:"));
        // idempotent: existing ID reused, text unchanged
        let (t2, id2, _) = ensure_heading_id(&t, 1, &k);
        assert_eq!((t2.as_str(), id2.as_str()), (t.as_str(), id.as_str()));
        // nested heading gets its own; drawer without ID gets one added
        let (t3, id3, title3) = ensure_heading_id("* A
:PROPERTIES:
:CATEGORY: c
:END:
", 0, &k);
        assert!(t3.contains(&format!(":ID: {id3}")) && t3.matches(":PROPERTIES:").count() == 1);
        assert_eq!(title3, "A");
        // before the first heading: file-level ID
        let (t4, id4, _) = ensure_heading_id("intro
* A
", 0, &k);
        assert!(t4.starts_with(&format!(":PROPERTIES:
:ID:       {id4}")));
    }
}
