//! Org macros (#1617): `#+MACRO: name template` and `{{{name(a, b)}}}` calls, expanded for export.
//! Mirrored by `macroSpans` in links.ts; both run the cases in `src/lib/macro-cases.json`.

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static DEF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*#\+macro:[ \t]+([\w-]+)(?:[ \t]+(.*?))?\s*$").unwrap());
static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\{([A-Za-z][\w-]*)(?:\((.*?)\))?\}\}\}").unwrap());
static SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:^|[\s({'"])(=[^\s=~](?:.*?\S)?=|~[^\s=~](?:.*?\S)?~)"#).unwrap());
static ARG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$([1-9])").unwrap());

/// The `#+MACRO:` definitions of TEXT by lowercase name: first one wins, src/example blocks are code (an unclosed
/// one runs to the end), `(eval …)` templates and the name `results` (babel's inline results) are ignored.
pub fn parse_macros(text: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut code = false;
    for l in text.lines() {
        let t = l.trim_start().to_lowercase();
        if code || t.starts_with("#+begin_src") || t.starts_with("#+begin_example") {
            code = !(code && (t.starts_with("#+end_src") || t.starts_with("#+end_example")));
            continue;
        }
        if let Some(c) = DEF.captures(l) {
            let (name, tpl) = (c[1].to_lowercase(), c.get(2).map_or("", |x| x.as_str()));
            if name != "results" && !tpl.starts_with("(eval") {
                m.entry(name).or_insert_with(|| tpl.to_string());
            }
        }
    }
    m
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

/// Line L with its calls of DEFS expanded, their results again up to depth 3 (deeper calls stay literal). Calls
/// inside a `=verbatim=` / `~code~` span and unknown names stay as written.
fn line(l: &str, defs: &HashMap<String, String>, depth: u8) -> String {
    let spans: Vec<(usize, usize)> = SPAN.captures_iter(l).filter_map(|c| c.get(1)).map(|m| (m.start(), m.end())).collect();
    CALL.replace_all(l, |c: &regex::Captures| {
        let m = c.get(0).unwrap();
        let Some(tpl) = defs.get(&c[1].to_lowercase()).filter(|_| !spans.iter().any(|&(a, b)| a < m.end() && b > m.start() && (a < m.start() || b > m.end()))) else { return m.as_str().to_string() };
        let a = c.get(2).map(|x| args(x.as_str())).unwrap_or_default();
        let r = ARG.replace_all(tpl, |d: &regex::Captures| a.get(d[1].parse::<usize>().unwrap() - 1).cloned().unwrap_or_default()).into_owned();
        if depth < 3 { line(&r, defs, depth + 1) } else { r }
    })
    .into_owned()
}

/// TEXT with its macro calls expanded, skipping what `babel::apply_exports` skips: blocks other than quote
/// (an unclosed one runs to the end) and `#`, `#+…`, `:` lines.
pub fn expand(text: &str) -> String {
    if !text.contains("{{{") {
        return text.to_string();
    }
    let defs = parse_macros(text);
    if defs.is_empty() {
        return text.to_string();
    }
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
        let skip = t == "#" || t.starts_with("#+") || t.starts_with("# ") || t == ":" || t.starts_with(": ") || !ls[i].contains("{{{");
        out.push_str(&if skip { ls[i].to_string() } else { line(ls[i], &defs, 1) });
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_cases() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../src/lib/macro-cases.json")).unwrap();
        for c in cases {
            let (name, text, out) = (c["name"].as_str().unwrap(), c["text"].as_str().unwrap(), c["out"].as_str().unwrap());
            assert_eq!(super::expand(text), out, "{name}");
        }
    }

    #[test]
    fn parse() {
        let d = super::parse_macros("#+MACRO: Hi hello $1\n#+macro: hi other\n#+MACRO: e (eval (+ 1 2))\n#+MACRO: empty\n#+begin_src org\n#+MACRO: in x\n#+end_src\n");
        assert_eq!(d.get("hi").map(String::as_str), Some("hello $1"));
        assert_eq!(d.get("empty").map(String::as_str), Some(""));
        assert!(!d.contains_key("e") && !d.contains_key("in"));
    }
}
