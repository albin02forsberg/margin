//! Org macros (#1617): `#+MACRO: name template` and `{{{name(a, b)}}}` calls, expanded for export.
//! Built-ins (`title`, `date`, `keyword(NAME)`, `property(NAME)`, `input-file` …) are resolved here; `macroSpans` in
//! links.ts mirrors the rest and the keyword ones; both run the cases in `src/lib/macro-cases.json`.

use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static KW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*#\+([\w-]+):(?:[ \t]+(.*?))?\s*$").unwrap());
static DEF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([\w-]+)(?:[ \t]+(.*?))?$").unwrap());
static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\*+)\s").unwrap());
static PROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^:([^\s:]+):(?:\s+(.*?))?$").unwrap());
static STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d{4}-\d\d-\d\d)(?:[^\d>\]]*?(\d\d?:\d\d))?").unwrap());
static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\{([A-Za-z][\w-]*)(?:\((.*?)\))?\}\}\}").unwrap());
static SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:^|[\s({'"])(=[^\s=~](?:.*?\S)?=|~[^\s=~](?:.*?\S)?~)"#).unwrap());
static ARG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$([1-9])").unwrap());

/// The `#+KEY: value` lines of TEXT as (lowercase key, value), src/example blocks skipped (an unclosed one runs to the end).
fn keywords(text: &str) -> Vec<(String, &str)> {
    let (mut out, mut code) = (Vec::new(), false);
    for l in text.lines() {
        let t = l.trim_start().to_lowercase();
        if code || t.starts_with("#+begin_src") || t.starts_with("#+begin_example") {
            code = !(code && (t.starts_with("#+end_src") || t.starts_with("#+end_example")));
            continue;
        }
        if let Some(c) = KW.captures(l) {
            out.push((c[1].to_lowercase(), c.get(2).map_or("", |x| x.as_str())));
        }
    }
    out
}

/// The `#+MACRO:` definitions of TEXT by lowercase name: first one wins, src/example blocks are code (an unclosed
/// one runs to the end), `(eval …)` templates and the name `results` (babel's inline results) are ignored.
pub fn parse_macros(text: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for (_, v) in keywords(text).into_iter().filter(|(k, _)| k == "macro") {
        if let Some(c) = DEF.captures(v) {
            let (name, tpl) = (c[1].to_lowercase(), c.get(2).map_or("", |x| x.as_str()));
            if name != "results" && !tpl.starts_with("(eval") {
                m.entry(name).or_insert_with(|| tpl.to_string());
            }
        }
    }
    m
}

/// What the built-ins read besides the note: its file name, the export time and the file's modification time.
pub struct Env<'a> {
    pub file: &'a str,
    pub now: NaiveDateTime,
    pub mtime: Option<NaiveDateTime>,
}

/// A note's macro context: definitions, keyword values (repeats joined by a space), and `#+PROPERTY:` values then
/// the property drawers of the entries around the current line (outermost first, by heading level).
struct Doc<'a> {
    defs: HashMap<String, String>,
    kw: HashMap<String, String>,
    props: Vec<(usize, HashMap<String, String>)>,
    env: &'a Env<'a>,
}

/// T formatted with the strftime F (empty: `%Y-%m-%d`); None for an invalid F.
fn fmt(t: NaiveDateTime, f: &str) -> Option<String> {
    let items = chrono::format::StrftimeItems::new(if f.is_empty() { "%Y-%m-%d" } else { f }).parse().ok()?;
    Some(t.format_with_items(items.iter()).to_string())
}

/// The first timestamp in V (`<2026-12-22 Tue 10:00>`), midnight without a time.
fn stamp(v: &str) -> Option<NaiveDateTime> {
    let c = STAMP.captures(v)?;
    let day = NaiveDate::parse_from_str(&c[1], "%Y-%m-%d").ok()?;
    match c.get(2).and_then(|h| chrono::NaiveTime::parse_from_str(h.as_str(), "%H:%M").ok()) {
        Some(h) => Some(day.and_time(h)),
        None => day.and_hms_opt(0, 0, 0),
    }
}

/// Built-in NAME with args A; None if there is no such built-in or its format is invalid (the call stays).
fn builtin(name: &str, a: &[String], d: &Doc) -> Option<String> {
    let arg = |i: usize| a.get(i).map_or("", |s| s.trim());
    let kw = |k: &str| d.kw.get(k).cloned();
    match name {
        "title" | "author" | "email" => Some(kw(name).unwrap_or_default()),
        "keyword" => Some(kw(&arg(0).to_lowercase()).unwrap_or_default()),
        "date" => match kw("date") {
            Some(v) if arg(0).is_empty() => Some(v),
            Some(v) => stamp(&v).map_or(Some(v), |t| fmt(t, arg(0))),
            None => fmt(d.env.now, arg(0)),
        },
        "time" => fmt(d.env.now, arg(0)),
        "modification-time" => d.env.mtime.and_then(|t| fmt(t, arg(0))),
        "input-file" => Some(d.env.file.to_string()),
        "property" => {
            let k = arg(0).to_lowercase();
            Some(d.props.iter().rev().find_map(|(_, p)| p.get(&k).cloned()).unwrap_or_default())
        }
        _ => None,
    }
}

/// ARGS of a call: split on commas (`\,` is a literal one), leading blanks trimmed.
fn args(a: &str) -> Vec<String> {
    let (mut out, mut cur, mut it) = (Vec::new(), String::new(), a.chars().peekable());
    while let Some(c) = it.next() {
        match c {
            '\\' if it.peek() == Some(&',') => cur.push(it.next().unwrap()),
            ',' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim_start().to_string()).collect()
}

/// Line L with its calls expanded: definitions of D (their results again up to depth 3, deeper calls stay literal),
/// else built-ins. Calls inside a `=verbatim=` / `~code~` span and unknown names stay as written.
fn line(l: &str, d: &Doc, depth: u8) -> String {
    let spans: Vec<(usize, usize)> = SPAN.captures_iter(l).filter_map(|c| c.get(1)).map(|m| (m.start(), m.end())).collect();
    CALL.replace_all(l, |c: &regex::Captures| {
        let m = c.get(0).unwrap();
        if spans.iter().any(|&(a, b)| a < m.end() && b > m.start() && (a < m.start() || b > m.end())) {
            return m.as_str().to_string();
        }
        let (name, a) = (c[1].to_lowercase(), c.get(2).map(|x| args(x.as_str())).unwrap_or_default());
        let Some(tpl) = d.defs.get(&name) else { return builtin(&name, &a, d).unwrap_or_else(|| m.as_str().to_string()) };
        let r = ARG.replace_all(tpl, |x: &regex::Captures| a.get(x[1].parse::<usize>().unwrap() - 1).cloned().unwrap_or_default()).into_owned();
        if depth < 3 { line(&r, d, depth + 1) } else { r }
    })
    .into_owned()
}

/// The property drawer right below heading line I of LS (planning lines skipped), by lowercase name.
fn drawer(ls: &[&str], i: usize) -> HashMap<String, String> {
    let mut it = ls[i + 1..].iter().map(|l| l.trim()).skip_while(|l| ["SCHEDULED:", "DEADLINE:", "CLOSED:"].iter().any(|p| l.starts_with(p)));
    if !it.next().is_some_and(|l| l.eq_ignore_ascii_case(":properties:")) {
        return HashMap::new();
    }
    it.take_while(|l| !l.eq_ignore_ascii_case(":end:")).filter_map(|l| PROP.captures(l)).map(|c| (c[1].to_lowercase(), c.get(2).map_or("", |x| x.as_str()).to_string())).collect()
}

/// TEXT with its macro calls expanded, skipping what `babel::apply_exports` skips: blocks other than quote
/// (an unclosed one runs to the end) and `#`, `#+…`, `:` lines.
pub fn expand(text: &str, env: &Env) -> String {
    if !text.contains("{{{") {
        return text.to_string();
    }
    let (mut kw, mut file) = (HashMap::<String, String>::new(), HashMap::new());
    for (k, v) in keywords(text) {
        if k == "property" {
            let (n, x) = v.split_once([' ', '\t']).unwrap_or((v, ""));
            file.entry(n.to_lowercase()).or_insert_with(|| x.trim().to_string());
        }
        kw.entry(k).and_modify(|s| *s = format!("{s} {v}")).or_insert_with(|| v.to_string());
    }
    let mut d = Doc { defs: parse_macros(text), kw, props: vec![(0, file)], env };
    let ls: Vec<&str> = text.split_inclusive('\n').collect();
    let low = |k: usize| ls[k].trim().to_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < ls.len() {
        let t = low(i);
        if let Some(kind) = t.strip_prefix("#+begin_").map(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string()) {
            if kind != "quote" {
                let j = (i + 1..ls.len()).find(|&k| low(k) == format!("#+end_{kind}")).unwrap_or(ls.len() - 1);
                out.extend(ls[i..=j].iter().copied());
                i = j + 1;
                continue;
            }
        }
        if let Some(h) = HEAD.captures(ls[i]) {
            let n = h[1].len();
            while d.props.last().is_some_and(|&(l, _)| l >= n) {
                d.props.pop();
            }
            d.props.push((n, drawer(&ls, i)));
        }
        let skip = t == "#" || t.starts_with("#+") || t.starts_with("# ") || t == ":" || t.starts_with(": ") || !ls[i].contains("{{{");
        out.push_str(&if skip { ls[i].to_string() } else { line(ls[i], &d, 1) });
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{expand, Env};
    use chrono::NaiveDate;

    fn env() -> Env<'static> {
        let t = |d: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(9, 5, 0).unwrap();
        Env { file: "notes.org", now: t(22), mtime: Some(t(20)) }
    }

    #[test]
    fn shared_cases() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../src/lib/macro-cases.json")).unwrap();
        for c in cases {
            let (name, text, out) = (c["name"].as_str().unwrap(), c["text"].as_str().unwrap(), c["out"].as_str().unwrap());
            assert_eq!(expand(text, &env()), out, "{name}");
        }
    }

    #[test]
    fn parse() {
        let d = super::parse_macros("#+MACRO: Hi hello $1\n#+macro: hi other\n#+MACRO: e (eval (+ 1 2))\n#+MACRO: empty\n#+begin_src org\n#+MACRO: in x\n#+end_src\n");
        assert_eq!(d.get("hi").map(String::as_str), Some("hello $1"));
        assert_eq!(d.get("empty").map(String::as_str), Some(""));
        assert!(!d.contains_key("e") && !d.contains_key("in"));
    }

    #[test]
    fn builtins() {
        let x = |t: &str| expand(t, &env()).lines().last().unwrap().to_string();
        assert_eq!(x("{{{title}}}|{{{author}}}|{{{keyword(nope)}}}"), "||");
        assert_eq!(x("{{{date}}} {{{date(%d/%m)}}} {{{time(%H:%M)}}} {{{modification-time(%F)}}}"), "2026-12-22 22/12 09:05 2026-12-20");
        assert_eq!(x("#+DATE: <2025-03-04 Tue 14:30>\n{{{date(%Y %H)}}} {{{date}}}"), "2025 14 <2025-03-04 Tue 14:30>");
        assert_eq!(x("#+DATE: spring\n{{{date(%Y)}}}"), "spring");
        assert_eq!(x("{{{input-file}}} {{{time(%Q)}}} {{{n}}}"), "notes.org {{{time(%Q)}}} {{{n}}}");
        assert_eq!(x("#+MACRO: title mine\n#+TITLE: T\n{{{title}}}"), "mine");
        let doc = "#+PROPERTY: team core\n* A\nSCHEDULED: <2026-01-01>\n:PROPERTIES:\n:owner: mia\n:END:\n** B\n:PROPERTIES:\n:OWNER: sam\n:END:\n{{{property(owner)}}}\n** C\n{{{property(Owner)}}} {{{property(team)}}}\n* D\n{{{property(owner)}}}.";
        assert_eq!(expand(doc, &env()).lines().filter(|l| !l.starts_with([':', '*', '#', 'S'])).collect::<Vec<_>>(), ["sam", "mia core", "."]);
    }
}
