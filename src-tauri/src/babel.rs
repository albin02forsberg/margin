//! Run a `#+begin_src sh` block on demand (`Ctrl+Enter` / `Space i r`, like org-babel).
//! Opt-in: only languages listed in `babel_languages` run, in the note's folder, for at most 10 s.

use std::path::Path;
use std::time::Duration;

/// Bytes of output kept.
#[cfg(unix)]
const MAX: usize = 64 * 1024;
/// How long a block may run before it and everything it started is killed.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The interpreter and the flag that takes the code (`-c CODE`, `-e CODE`) for a language name, if it is one we can run.
fn interp(lang: &str) -> Option<(&'static str, &'static str)> {
    match lang {
        "sh" | "shell" => Some(("sh", "-c")),
        "bash" => Some(("bash", "-c")),
        "zsh" => Some(("zsh", "-c")),
        "python" | "python3" => Some(("python3", "-c")),
        "js" | "javascript" | "node" => Some(("node", "-e")),
        "ruby" => Some(("ruby", "-e")),
        "perl" => Some(("perl", "-e")),
        _ => None,
    }
}

/// What a run printed (stdout, then stderr, plus marker lines for a cut, a timeout or a failing exit) and its exit code.
#[derive(serde::Serialize, Debug)]
pub struct Out {
    pub output: String,
    pub exit: Option<i32>,
}

/// Most `:stdin` text a block is fed; more is refused rather than cut, so a block never reads half its input.
const MAX_IN: usize = 1024 * 1024;

/// Run CODE as LANG in CWD, if ALLOWED (the `babel_languages` setting) lists LANG, with STDIN (`:stdin`) as its input, else none.
pub fn run(allowed: &[String], lang: &str, code: &str, cwd: &Path, timeout: Duration, stdin: Option<&str>) -> Result<Out, String> {
    let l = lang.to_ascii_lowercase();
    if !allowed.iter().any(|a| a.trim().eq_ignore_ascii_case(&l)) {
        return Err(format!("{lang} blocks don't run: add {l} to “Run code blocks” (babel_languages) in Settings"));
    }
    let Some((bin, flag)) = interp(&l) else {
        return Err(format!("only sh, bash, zsh, python, node, ruby and perl blocks can run, not {lang}"));
    };
    if stdin.is_some_and(|t| t.len() > MAX_IN) {
        return Err(":stdin input is over 1 MiB; nothing ran".into());
    }
    sh(bin, flag, code, cwd, timeout, stdin)
}

/// The folder a block of NOTE (in NOTES) runs in: the note's folder, or `:dir DIR` under it. DIR must be plain
/// relative parts naming an existing folder that, through symlinks too, stays inside NOTES.
fn run_dir(notes: &Path, note: &Path, dir: &str) -> Result<std::path::PathBuf, String> {
    use std::path::Component;
    let (d, base) = (Path::new(dir.trim()), note.parent().ok_or("the note has no folder")?);
    if !d.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!(":dir {dir} must be relative to the note's folder, without .."));
    }
    let p = base.join(d).canonicalize().map_err(|_| format!(":dir {dir}: that folder doesn't exist"))?;
    let notes = notes.canonicalize().map_err(|e| format!("notes folder: {e}"))?;
    if !p.starts_with(&notes) || !p.is_dir() {
        return Err(format!(":dir {dir} is not a folder inside the notes folder"));
    }
    Ok(p)
}

/// `Ctrl+Enter` / `Space i r`: run a block of NOTE in its folder (or `:dir` under it), STDIN (`:stdin`) as its input. The
/// language is checked here again and so is the folder, whatever the webview sends.
#[tauri::command(async)]
pub fn babel_run(s: tauri::State<crate::App>, note: std::path::PathBuf, dir: Option<String>, lang: String, code: String, stdin: Option<String>) -> Result<Out, String> {
    s.check(&note)?;
    let c = s.cfg();
    let notes = c.notes();
    crate::in_notes(&notes, &note)?;
    run(&c.babel_languages, &lang, &code, &run_dir(&notes, &note, dir.as_deref().unwrap_or(""))?, TIMEOUT, stdin.as_deref())
}

/// One file to tangle (`tangleFiles` in babel.ts): PATH relative to the note's folder, its CONTENT,
/// `0755` if EXEC (`:shebang`), missing folders created if MKDIRP.
#[derive(serde::Deserialize, Debug)]
pub struct Tangle {
    pub path: String,
    pub content: String,
    pub exec: bool,
    pub mkdirp: bool,
}

/// Where REL lands under DIR, if it stays inside NOTES, through symlinks too: only plain relative parts, and the
/// nearest existing ancestor (the file itself if it exists) must resolve inside NOTES.
fn target(notes: &Path, dir: &Path, rel: &str) -> Result<std::path::PathBuf, String> {
    use std::path::Component;
    let r = Path::new(rel);
    if rel.trim().is_empty() || !r.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!("{rel}: the path must be relative to the note's folder, without .."));
    }
    let p = dir.join(r);
    let notes = notes.canonicalize().map_err(|e| format!("notes folder: {e}"))?;
    let mut a = p.as_path();
    while !a.exists() {
        a = a.parent().ok_or_else(|| format!("{rel}: no existing folder"))?;
    }
    if !a.canonicalize().is_ok_and(|a| a.starts_with(&notes)) {
        return Err(format!("{rel} is outside the notes folder"));
    }
    Ok(p)
}

/// Org-babel-tangle FILES of NOTE (in NOTES): every path is checked first, then, if WRITE, each file whose
/// content changes is copied to `<file>.bak` and replaced atomically. Returns the paths whose content changes.
pub fn tangle(notes: &Path, note: &Path, files: &[Tangle], write: bool) -> Result<Vec<String>, String> {
    let dir = note.parent().ok_or("the note has no folder")?;
    let mut plan = Vec::new();
    for f in files {
        if Path::new(&f.path).extension().is_some_and(|e| e.eq_ignore_ascii_case("org")) {
            return Err(format!("{} is a note; tangle to a code file", f.path));
        }
        let p = target(notes, dir, &f.path)?;
        if p.is_dir() {
            return Err(format!("{} is a folder", f.path));
        }
        if !f.mkdirp && !p.parent().is_some_and(Path::is_dir) {
            return Err(format!("{}: its folder doesn't exist (add :mkdirp yes)", f.path));
        }
        let changes = std::fs::read(&p).is_ok_and(|old| old != f.content.as_bytes());
        plan.push((p, f, changes));
    }
    if write {
        for (p, f, changes) in &plan {
            let err = |e: std::io::Error| format!("{}: {e}", f.path);
            if let Some(d) = p.parent().filter(|_| f.mkdirp) {
                std::fs::create_dir_all(d).map_err(err)?;
            }
            if *changes {
                let mut bak = p.clone().into_os_string();
                bak.push(".bak");
                let _ = std::fs::remove_file(&bak); // a link there must not redirect the copy
                std::fs::copy(p, &bak).map_err(err)?;
            }
            crate::config::write_atomic(p, &f.content).map_err(err)?;
            #[cfg(unix)]
            if f.exec {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).map_err(err)?;
            }
        }
    }
    Ok(plan.into_iter().filter(|x| x.2).map(|x| x.1.path.clone()).collect())
}

/// "Notes: tangle code blocks to files": WRITE false only lists the files that would change (for the confirm).
/// NOTE and every target are checked here again, whatever the webview sends.
#[tauri::command(async)]
pub fn babel_tangle(s: tauri::State<crate::App>, note: std::path::PathBuf, files: Vec<Tangle>, write: bool) -> Result<Vec<String>, String> {
    s.check(&note)?;
    let notes = s.cfg().notes();
    crate::in_notes(&notes, &note)?;
    tangle(&notes, &note, &files, write)
}

/// A `:file` result (`:results file`): its absolute path and whether it exists yet.
#[derive(serde::Serialize, Debug)]
pub struct File {
    pub path: String,
    pub exists: bool,
}

/// `:file REL` (relative to the folder of NOTE, in NOTES), checked like a tangle target.
pub fn file(notes: &Path, note: &Path, rel: &str) -> Result<File, String> {
    let p = target(notes, note.parent().ok_or("the note has no folder")?, rel).map_err(|e| format!(":file {e}"))?;
    Ok(File { exists: p.is_file(), path: p.to_string_lossy().into_owned() })
}

/// Before a `:results file` run: the path the code gets as `file`; after it: whether the block made the file.
#[tauri::command(async)]
pub fn babel_file(s: tauri::State<crate::App>, note: std::path::PathBuf, rel: String) -> Result<File, String> {
    s.check(&note)?;
    let notes = s.cfg().notes();
    crate::in_notes(&notes, &note)?;
    file(&notes, &note, &rel)
}

/// `:results output file`: CONTENT (the block's stdout) replaces `:file REL` (relative to the folder of NOTE, in NOTES),
/// checked like a tangle target; missing folders are made (inside NOTES only), and a note is refused.
pub fn write_file(notes: &Path, note: &Path, rel: &str, content: &str) -> Result<(), String> {
    if Path::new(rel).extension().is_some_and(|e| e.eq_ignore_ascii_case("org")) {
        return Err(format!(":file {rel} is a note; write the output to another file"));
    }
    let p = target(notes, note.parent().ok_or("the note has no folder")?, rel).map_err(|e| format!(":file {e}"))?;
    if p.is_dir() {
        return Err(format!(":file {rel} is a folder"));
    }
    let err = |e: std::io::Error| format!(":file {rel}: {e}");
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(err)?;
    }
    crate::config::write_atomic(&p, content).map_err(err)
}

/// After a successful `:results output file` run: writes its output to the block's `:file`.
#[tauri::command(async)]
pub fn babel_write_file(s: tauri::State<crate::App>, note: std::path::PathBuf, rel: String, content: String) -> Result<(), String> {
    s.check(&note)?;
    let notes = s.cfg().notes();
    crate::in_notes(&notes, &note)?;
    write_file(&notes, &note, &rel, &content)
}

/// The last `:exports` value in the header arguments ARGS, lowercased ("" when it has none), if any.
fn exports_arg(args: &str) -> Option<String> {
    let w: Vec<&str> = args.split_whitespace().collect();
    let i = w.iter().rposition(|t| t.eq_ignore_ascii_case(":exports"))?;
    Some(w.get(i + 1).filter(|v| !v.starts_with(':')).map_or(String::new(), |v| v.trim_matches('"').to_lowercase()))
}

/// Index after the result starting at line J, as `resultEnd` in babel.ts: `: ` lines, any begin/end block,
/// a `:RESULTS:` drawer, `|` table lines or one file link. An unclosed block or drawer consumes nothing.
fn result_end(ls: &[&str], mut j: usize) -> usize {
    use regex::Regex;
    use std::sync::LazyLock;
    static BLK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^#\+begin_(\w+)").unwrap());
    static FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\[\[file:[^\]]*\]\]$").unwrap());
    let t = |k: usize| ls.get(k).map_or("", |l| l.trim());
    let fixed = |k: usize| t(k) == ":" || t(k).starts_with(": ");
    let run = |mut j: usize, f: &dyn Fn(usize) -> bool| {
        while j < ls.len() && f(j) {
            j += 1;
        }
        j
    };
    let close = match BLK.captures(t(j)) {
        Some(c) => Some(format!("#+end_{}", c[1].to_lowercase())),
        None => t(j).eq_ignore_ascii_case(":results:").then(|| ":end:".to_string()),
    };
    if let Some(c) = close {
        return (j + 1..ls.len()).find(|&k| t(k).to_lowercase().starts_with(&c)).map_or(j, |k| k + 1);
    }
    if fixed(j) {
        j = run(j, &fixed);
    } else if t(j).starts_with('|') {
        j = run(j, &|k| t(k).starts_with('|'));
    } else if FILE.is_match(t(j)) {
        j += 1;
    }
    j
}

/// TEXT as org export sees it with `:exports` (#1532): `code` drops a src block's `#+RESULTS:`, `results` drops the
/// block (with its `#+NAME:`/`#+HEADER:` lines) and keeps its results, `none` drops both, `both` keeps both. Read
/// from `#+PROPERTY: header-args[:LANG][+]`, then the `:header-args[:LANG]:` properties of the headings above the block
/// (outermost first), then the `#+HEADER:` lines above it, then the begin line (last wins).
/// No `:exports` (or an unknown value) keeps both, as Margin always exported; mermaid diagrams are left alone.
/// Inline forms on text lines go through `inline_exports`, defaulting to `results` as in org.
pub fn apply_exports(text: &str) -> String {
    use regex::Regex;
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static PROP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^[ \t]*#\+property:[ \t]+header-args(?::([^\s+]+))?(\+)?(?:[ \t]+(.*))?$").unwrap());
    static AFFIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*#\+(name|header|caption|attr_[\w-]+|plot)\s*:").unwrap());
    static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*#\+header:(.*)").unwrap());
    static RESULTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*#\+results(\[[^\]]*\])?:").unwrap());
    static PLAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(SCHEDULED|DEADLINE|CLOSED):").unwrap());
    static DRAWER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*:header-args(?::([^\s:+]+))?:(?:\s+(.*))?$").unwrap());
    if !text.to_lowercase().contains(":exports") && !["src_", "call_", "{{{results("].iter().any(|s| text.contains(s)) {
        return text.to_string();
    }
    let ls: Vec<&str> = text.split_inclusive('\n').collect();
    let low = |k: usize| ls[k].trim().to_lowercase();
    // Per language ("" for all), the property lines' `:exports`, as `fileArgs` in babel.ts: `header-args+` appends,
    // and lines inside a closed block (any kind, quote too) are text, not properties. The end line is found as
    // below; kinds without one are remembered so the scan stays linear, and the lines after them still count.
    let mut raw: HashMap<String, String> = HashMap::new();
    let mut open = std::collections::HashSet::new();
    let mut i = 0;
    while i < ls.len() {
        let t = low(i);
        if let Some(kind) = t.strip_prefix("#+begin_").map(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string()) {
            if !open.contains(&kind) {
                if let Some(j) = (i + 1..ls.len()).find(|&k| low(k) == format!("#+end_{kind}")) {
                    i = j + 1;
                    continue;
                }
                open.insert(kind);
            }
        }
        if let Some(c) = PROP.captures(ls[i]) {
            let (k, v) = (c.get(1).map_or("", |m| m.as_str()).to_lowercase(), c.get(3).map_or("", |m| m.as_str()));
            let r = raw.entry(k).or_default();
            *r = if c.get(2).is_some() { format!("{r} {v}") } else { v.to_string() };
        }
        i += 1;
    }
    let file: HashMap<String, Option<String>> = raw.into_iter().map(|(k, v)| (k, exports_arg(&v))).collect();
    let level = |k: usize| Some(ls[k].bytes().take_while(|&b| b == b'*').count()).filter(|&n| n > 0 && ls[k][n..].chars().next().is_none_or(char::is_whitespace));
    // A heading's drawer `:exports` by language, as `headingArgs` in babel.ts: the drawer comes right under the
    // heading or after its planning line, and needs its `:END:` before the next heading.
    let drawer = |mut k: usize| -> HashMap<String, Option<String>> {
        k += usize::from(k < ls.len() && PLAN.is_match(ls[k]));
        let Some(e) = (k < ls.len() && low(k) == ":properties:").then(|| (k + 1..ls.len()).take_while(|&e| level(e).is_none()).find(|&e| low(e) == ":end:")).flatten() else { return HashMap::new() };
        (k + 1..e).filter_map(|e| DRAWER.captures(ls[e].trim_end())).map(|c| (c.get(1).map_or("", |m| m.as_str()).to_lowercase(), c.get(2).and_then(|m| exports_arg(m.as_str())))).collect()
    };
    let mut heads: Vec<(usize, HashMap<String, Option<String>>)> = Vec::new(); // the headings above line I, outermost first
    let mut keep = vec![true; ls.len()];
    let mut rep: HashMap<usize, String> = HashMap::new(); // text lines with inline forms rewritten
    // The `:exports` of language LANG under HEADS: file properties, then the headings' drawers, then OWN (last wins).
    let pick = |heads: &[(usize, HashMap<String, Option<String>>)], lang: &str, own: &mut dyn Iterator<Item = String>| {
        let at = |l: &str| file.get(l).cloned().flatten();
        let sub = heads.iter().flat_map(|(_, d)| [d.get("").cloned().flatten(), d.get(lang).cloned().flatten()]).flatten();
        at("").into_iter().chain(at(lang)).chain(sub).chain(own).last()
    };
    let mut i = 0;
    while i < ls.len() {
        let t = low(i);
        let Some(kind) = t.strip_prefix("#+begin_").map(|r| r.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string()) else {
            if let Some(n) = level(i) {
                heads.retain(|h| h.0 < n);
                heads.push((n, drawer(i + 1)));
            }
            let t = t.trim();
            if !(t == "#" || t.starts_with("#+") || t.starts_with("# ") || t == ":" || t.starts_with(": ")) {
                let mode = |lang: &str, head: &str| pick(&heads, lang, &mut exports_arg(head).into_iter()).unwrap_or_else(|| "results".into());
                if let Some(l) = inline_exports(ls[i], &mode) {
                    rep.insert(i, l);
                }
            }
            i += 1;
            continue;
        };
        // The end line as export.rs finds it; an unclosed block runs to the end, so nothing after it is a block.
        let Some(j) = (i + 1..ls.len()).find(|&k| low(k) == format!("#+end_{kind}")) else { break };
        if kind != "src" {
            i = if kind == "quote" { i + 1 } else { j + 1 };
            continue;
        }
        let after = ls[i].trim().get("#+begin_src".len()..).unwrap_or("");
        let lang = after.split_whitespace().next().unwrap_or("").to_lowercase();
        let a = (0..i).rev().take_while(|&k| AFFIL.is_match(ls[k])).last().unwrap_or(i);
        let mut hs = (a..i).filter_map(|k| HEADER.captures(ls[k]).and_then(|c| exports_arg(&c[1]))).chain(exports_arg(after));
        let mode = pick(&heads, &lang, &mut hs).unwrap_or_default();
        let r = (j + 1..ls.len()).find(|&k| !ls[k].trim().is_empty()).filter(|&k| RESULTS.is_match(ls[k]));
        let res = r.map(|r| (r, result_end(&ls, r + 1)));
        if lang != "mermaid" {
            if matches!(mode.as_str(), "results" | "none") {
                keep[a..=j].fill(false);
            }
            if let Some((r, e)) = res.filter(|_| matches!(mode.as_str(), "code" | "none")) {
                keep[r..e].fill(false);
            }
        }
        i = res.map_or(j + 1, |(_, e)| e);
    }
    ls.iter().enumerate().filter(|x| keep[x.0]).map(|(k, l)| rep.get(&k).map_or(*l, String::as_str)).collect()
}

/// Line L (a text line) with its inline `src_LANG[hdr]{code}` / `call_NAME[hdr](args)[hdr]` forms, as `inlineForms`
/// in babel.ts finds them, and the ` {{{results(X)}}}` after each as export shows them under MODE (of the form's
/// language, "" for a call, and its own header args): `code` gives `~code~` (a call has none), `results` X, `both`
/// both, `none` nothing. A form that never ran (no results) stays as written unless MODE drops or replaces it; a lone
/// results macro becomes X. Forms in `=verbatim=` / `~code~` spans stay. None: nothing changed.
fn inline_exports(l: &str, mode: &dyn Fn(&str, &str) -> String) -> Option<String> {
    use regex::Regex;
    use std::sync::LazyLock;
    static FORM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"src_([^\s\[\]{}]+)(?:\[([^\]]*)\])?\{|call_[^\s()\[\]]+(?:\[([^\]]*)\])?\([^)]*\)(?:\[([^\]]*)\])?").unwrap());
    static SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:^|[\s({'"])(=[^\s=~](?:.*?\S)?=|~[^\s=~](?:.*?\S)?~)"#).unwrap());
    static AFTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t]*\{\{\{results\((.*?)\)\}\}\}").unwrap());
    static MACRO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\{results\((.*?)\)\}\}\}").unwrap());
    if !["src_", "call_", "{{{results("].iter().any(|s| l.contains(s)) {
        return None;
    }
    let spans_of = |l: &str| -> Vec<(usize, usize)> { SPAN.captures_iter(l).filter_map(|c| c.get(1)).map(|m| (m.start(), m.end())).collect() };
    let spans = spans_of(l);
    let (mut out, mut last) = (String::new(), 0);
    for c in FORM.captures_iter(l) {
        let m = c.get(0).unwrap();
        let s = |k: usize| c.get(k).map_or("", |x| x.as_str());
        if m.start() < last || l[..m.start()].chars().next_back().is_some_and(|p| p.is_ascii_alphanumeric() || p == '_' || p == '-') {
            continue;
        }
        let (to, lang, head, code) = if c.get(1).is_none() {
            (m.end(), String::new(), [s(3), s(4)].iter().filter(|h| !h.is_empty()).copied().collect::<Vec<_>>().join(" "), None)
        } else {
            let mut depth = 1;
            let Some(k) = l[m.end()..].char_indices().find(|&(_, ch)| {
                depth += match ch { '{' => 1, '}' => -1, _ => 0 };
                depth == 0
            }) else { continue };
            let to = m.end() + k.0 + 1;
            (to, s(1).to_lowercase(), s(2).to_string(), Some(&l[m.end()..to - 1]))
        };
        if spans.iter().any(|&(a, b)| m.start() < b && to > a) {
            continue;
        }
        let res = AFTER.captures(&l[to..]);
        let end = res.as_ref().map_or(to, |r| to + r[0].len());
        let x = res.map(|r| r[1].replace("\\,", ","));
        let code = code.map(|c| if c.contains('~') { format!("={c}=") } else { format!("~{c}~") });
        let parts = match mode(&lang, &head).as_str() {
            "code" => vec![code],
            "both" => vec![code, x.clone()],
            "none" => vec![],
            _ if x.is_none() => continue, // never ran: left as written
            _ => vec![x],
        };
        out.push_str(&l[last..m.start()]);
        out.push_str(&parts.into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "));
        last = end;
    }
    out.push_str(&l[last..]);
    let sp = spans_of(&out); // a lone macro inside a span stays
    let m = |c: &regex::Captures| { let g = c.get(0).unwrap(); if sp.iter().any(|&(a, b)| a <= g.start() && g.end() <= b) { g.as_str().to_string() } else { c[1].replace("\\,", ",") } };
    let out = MACRO.replace_all(&out, m).into_owned();
    (out != l).then_some(out)
}

#[cfg(not(unix))]
fn sh(_: &str, _: &str, _: &str, _: &Path, _: Duration, _: Option<&str>) -> Result<Out, String> {
    Err("sh not available on this system".into())
}

#[cfg(unix)]
fn sh(bin: &str, flag: &str, code: &str, cwd: &Path, timeout: Duration, stdin: Option<&str>) -> Result<Out, String> {
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Instant;

    type Pipe = Option<(Vec<u8>, bool)>;
    /// Collect the reader threads' results until UNTIL; a pipe still held open (by a background job) stays None.
    fn collect(rx: &Receiver<(usize, Vec<u8>, bool)>, outs: &mut [Pipe; 2], until: Instant) {
        while outs.iter().any(Option::is_none) {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok((i, b, cut)) => outs[i] = Some((b, cut)),
                Err(_) => break,
            }
        }
    }

    // Its own process group, so a timeout kills `sleep 60 | cat` and `cmd &` too, not just sh.
    let mut child = Command::new(bin).arg(flag).arg(code).current_dir(cwd).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0)
        .spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { format!("{bin} not found on PATH") } else { format!("can't run {bin}: {e}") })?;
    // Fed from its own thread, closed after: a child that never reads it blocks only that thread, until the timeout's kill.
    if let (Some(mut w), Some(t)) = (child.stdin.take(), stdin) {
        let t = t.to_owned();
        std::thread::spawn(move || { let _ = w.write_all(t.as_bytes()); });
    }
    let (tx, rx) = channel();
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    for (i, mut p) in pipes.into_iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut p).take(MAX as u64 + 1).read_to_end(&mut buf);
            let cut = buf.len() > MAX;
            if cut {
                let _ = std::io::copy(&mut p, &mut std::io::sink()); // keep draining so the command isn't blocked on a full pipe
            }
            let _ = tx.send((i, buf, cut));
        });
    }
    drop(tx);
    let deadline = Instant::now() + timeout;
    let mut status = None;
    while status.is_none() && Instant::now() < deadline {
        status = child.try_wait().map_err(|e| e.to_string())?;
        if status.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let mut outs: [Pipe; 2] = [None, None];
    collect(&rx, &mut outs, deadline);
    let timed_out = status.is_none() || outs.iter().any(Option::is_none);
    if timed_out {
        // The group id is sh's pid; it can't have been reused while sh is unreaped or a member still holds a pipe.
        let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
        let _ = child.kill();
        status = child.wait().ok();
        collect(&rx, &mut outs, Instant::now() + Duration::from_secs(1));
    }
    let mut cut = false;
    let mut text = String::new();
    for (b, c) in outs.into_iter().flatten() {
        text.push_str(&String::from_utf8_lossy(&b));
        cut |= c;
    }
    if text.len() > MAX {
        let mut n = MAX;
        while !text.is_char_boundary(n) {
            n -= 1;
        }
        text.truncate(n);
        cut = true;
    }
    let exit = status.and_then(|s| s.code());
    let mut mark = |m: String| {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&m);
    };
    if cut {
        mark(format!("[output cut at {} KB]", MAX / 1024));
    }
    if timed_out {
        mark(format!("[stopped after {} s]", timeout.as_secs_f64()));
    } else if exit != Some(0) {
        mark(exit.map_or("[killed by a signal]".into(), |c| format!("[exit {c}]")));
    }
    Ok(Out { output: text, exit })
}

#[cfg(test)]
mod exports_tests {
    use super::apply_exports;

    const BLOCK: &str = "#+NAME: n\n#+begin_src sh{}\necho hi\n#+end_src\n\n#+RESULTS: n\n: hi\n\nafter\n";
    fn with(args: &str) -> String {
        apply_exports(&BLOCK.replace("{}", args))
    }

    #[test]
    fn modes() {
        assert_eq!(with(""), BLOCK.replace("{}", ""), "no :exports keeps both");
        assert_eq!(with(" :exports both"), BLOCK.replace("{}", " :exports both"));
        assert_eq!(with(" :exports junk"), BLOCK.replace("{}", " :exports junk"));
        assert_eq!(with(" :exports code"), "#+NAME: n\n#+begin_src sh :exports code\necho hi\n#+end_src\n\n\nafter\n");
        assert_eq!(with(" :exports results"), "\n#+RESULTS: n\n: hi\n\nafter\n");
        assert_eq!(with(" :EXPORTS none :tangle no"), "\n\nafter\n");
        // Other result shapes, and a block with no results yet.
        let t = "#+begin_src sh :exports code\nx\n#+end_src\n#+RESULTS:\n#+begin_example\na\n#+end_example\n|a|\n";
        assert_eq!(apply_exports(t), "#+begin_src sh :exports code\nx\n#+end_src\n|a|\n");
        let t = "#+begin_src sh :exports code\nx\n#+end_src\n#+RESULTS:\n#+begin_quote\na\n#+end_quote\nz\n";
        assert_eq!(apply_exports(t), "#+begin_src sh :exports code\nx\n#+end_src\nz\n", "a :wrap result is dropped too");
        let t = "#+begin_src python :results table :exports code\nx\n#+end_src\n\n#+RESULTS:\n| n | v |\n|---+---|\n| a | 1 |\nz\n";
        assert_eq!(apply_exports(t), "#+begin_src python :results table :exports code\nx\n#+end_src\n\nz\n", "a :results table result is dropped");
        let t = "#+begin_src sh :exports code\nx\n#+end_src\n#+RESULTS:\n:results:\na\n:end:\nz\n";
        assert_eq!(apply_exports(t), "#+begin_src sh :exports code\nx\n#+end_src\nz\n");
        assert_eq!(apply_exports("#+begin_src sh :exports results\nx\n#+end_src\nz\n"), "z\n");
        // :cache yes results carry a hash (#1571): same as plain ones.
        let t = "#+begin_src sh :cache yes :exports code\nx\n#+end_src\n#+RESULTS[ab12]:\n: a\nz\n";
        assert_eq!(apply_exports(t), "#+begin_src sh :cache yes :exports code\nx\n#+end_src\nz\n");
        let t = "#+begin_src sh :cache yes :exports results\nx\n#+end_src\n#+RESULTS[ab12]:\n: a\nz\n";
        assert_eq!(apply_exports(t), "#+RESULTS[ab12]:\n: a\nz\n");
    }

    #[test]
    fn precedence() {
        let p = "#+PROPERTY: header-args :exports none\n";
        assert_eq!(apply_exports(&format!("{p}{}", BLOCK.replace("{}", ""))), format!("{p}\n\nafter\n"));
        let p = "#+PROPERTY: header-args :exports none\n#+PROPERTY: header-args:sh :exports results\n";
        assert_eq!(apply_exports(&format!("{p}{}", BLOCK.replace("{}", ""))), format!("{p}\n#+RESULTS: n\n: hi\n\nafter\n"));
        let h = "#+HEADER: :exports code\n";
        assert_eq!(apply_exports(&format!("{p}{h}{}", BLOCK.replace("{}", ""))), format!("{p}{h}#+NAME: n\n#+begin_src sh\necho hi\n#+end_src\n\n\nafter\n"), "#+HEADER: beats the property");
        assert_eq!(apply_exports(&format!("{h}{}", BLOCK.replace("{}", " :exports both"))), format!("{h}{}", BLOCK.replace("{}", " :exports both")), "the begin line beats #+HEADER:");
    }

    #[test]
    fn inline_forms() {
        let r = " {{{results(=hi\\, you=)}}}";
        let l = |h: &str| apply_exports(&format!("A src_sh{h}{{echo {{x}}}}{r} b.\n"));
        assert_eq!(l(""), "A =hi, you= b.\n", "default: results");
        assert_eq!(l("[:exports code]"), "A ~echo {x}~ b.\n");
        assert_eq!(l("[:exports both]"), "A ~echo {x}~ =hi, you= b.\n");
        assert_eq!(l("[:exports none]"), "A  b.\n");
        let t = "#+PROPERTY: header-args:sh :exports code\n* H\n:PROPERTIES:\n:header-args: :exports both\n:END:\nx src_sh{a} y\n";
        assert_eq!(apply_exports(t), t.replace("src_sh{a}", "~a~"), "a heading beats the file; no results yet");
        let t = "#+PROPERTY: header-args :exports none\nx src_sh[:exports code]{a~b} y\n";
        assert_eq!(apply_exports(t), t.replace("src_sh[:exports code]{a~b}", "=a~b="), "its own args win");
        // Calls: no code; a file link result; never-run forms and prose stay; a lone macro is its value.
        assert_eq!(apply_exports("It is call_sq[:x 1](n=3)[:exports both] {{{results(=9=)}}}.\n"), "It is =9=.\n");
        assert_eq!(apply_exports("P src_py{f()} {{{results([[file:a.png]])}}}\n"), "P [[file:a.png]]\n");
        let t = "Use call_api(x) or src_sh{date}, foo_call_x(1) {{{results(=1=)}}}.\n";
        assert_eq!(apply_exports(t), "Use call_api(x) or src_sh{date}, foo_call_x(1) =1=.\n");
        // Left alone: verbatim spans, keyword, comment and fixed-width lines, blocks, block results.
        for t in ["see ~src_sh{a} {{{results(=1=)}}}~ x\n", "#+TITLE: src_sh{a} {{{results(=1=)}}}\n", "# src_sh{a} {{{results(=1=)}}}\n", ": src_sh{a} {{{results(=1=)}}}\n", "#+begin_example\nsrc_sh{a} {{{results(=1=)}}}\n#+end_example\n", "#+begin_src sh\nx\n#+end_src\n#+RESULTS:\n: src_sh{a} {{{results(=1=)}}}\n"] {
            assert_eq!(apply_exports(t), t);
        }
        assert_eq!(apply_exports("#+begin_quote\nq src_sh{a} {{{results(=1=)}}}\n#+end_quote\n"), "#+begin_quote\nq =1=\n#+end_quote\n");
    }

    #[test]
    fn appending_property() {
        let p = "#+PROPERTY: header-args :results silent\n#+PROPERTY: header-args+ :exports none\n";
        assert_eq!(apply_exports(&format!("{p}{}", BLOCK.replace("{}", ""))), format!("{p}\n\nafter\n"));
        let p = "#+PROPERTY: header-args :exports none\n#+PROPERTY: header-args:sh+ :dir x\n#+PROPERTY: header-args+ :tangle no\n";
        assert_eq!(apply_exports(&format!("{p}{}", BLOCK.replace("{}", ""))), format!("{p}\n\nafter\n"), "an append keeps the earlier :exports");
        let p = "#+PROPERTY: header-args+ :exports none\n#+PROPERTY: header-args :dir x\n";
        assert_eq!(apply_exports(&format!("{p}{}", BLOCK.replace("{}", ""))), format!("{p}{}", BLOCK.replace("{}", "")), "a plain line resets");
    }

    #[test]
    fn property_in_a_block_is_text() {
        let b = BLOCK.replace("{}", "");
        let p = "#+PROPERTY: header-args :exports none\n";
        for (k, e) in [("example", "example"), ("quote", "quote"), ("src sh", "src")] {
            let t = format!("#+begin_{k}\n{p}#+end_{e}\n{b}");
            assert_eq!(apply_exports(&t), t, "{k}");
        }
        let t = format!("#+begin_example\n#+begin_quote\n{p}#+end_quote\n{p}#+end_example\n{b}");
        assert_eq!(apply_exports(&t), t, "nested");
        let t = format!("#+BEGIN_example\n{p}#+END_EXAMPLE\n{p}{b}");
        assert_eq!(apply_exports(&t), format!("#+BEGIN_example\n{p}#+END_EXAMPLE\n{p}\n\nafter\n"), "after the block it applies");
        let t = format!("{b}#+begin_example\n{p}");
        assert_eq!(apply_exports(&t), format!("\n\nafter\n#+begin_example\n{p}"), "unclosed begin does not hide it");
    }

    #[test]
    fn subtree_property() {
        let b = BLOCK.replace("{}", "");
        let h = "* A\nSCHEDULED: <2026-12-21 Mon>\n:PROPERTIES:\n:header-args:SH: :exports none\n:END:\n";
        assert_eq!(apply_exports(&format!("{h}{b}")), format!("{h}\n\nafter\n"), "after a planning line, LANG any case");
        let p = "#+PROPERTY: header-args :exports none\n";
        let h = "* A\n:PROPERTIES:\n:header-args: :exports results\n:END:\n** B\n:PROPERTIES:\n:header-args: :dir x\n:END:\n";
        assert_eq!(apply_exports(&format!("{p}{h}{b}")), format!("{p}{h}\n#+RESULTS: n\n: hi\n\nafter\n"), "beats the file, inherited");
        let h = "* A\n:PROPERTIES:\n:header-args: :exports none\n:END:\n* B\n";
        assert_eq!(apply_exports(&format!("{h}{b}")), format!("{h}{b}"), "not from a sibling");
        let h = "* A\n:PROPERTIES:\n:header-args:python: :exports none\n:END:\n";
        assert_eq!(apply_exports(&format!("{h}{b}")), format!("{h}{b}"), "another language's");
        let h = "* A\n:PROPERTIES:\n:header-args: :exports none\n** B\n:END:\n";
        assert_eq!(apply_exports(&format!("{h}{b}")), format!("{h}{b}"), "a drawer without its :END:");
        let h = "* A\n:PROPERTIES:\n:header-args: :exports none\n:END:\n#+begin_example\n* B\n#+end_example\n";
        assert_eq!(apply_exports(&format!("{h}{b}")), format!("{h}\n\nafter\n"), "a heading in an example block");
    }

    #[test]
    fn only_real_blocks() {
        let ex = "#+begin_example\n#+begin_src sh :exports none\nx\n#+end_src\n#+end_example\n";
        assert_eq!(apply_exports(ex), ex);
        let m = "#+begin_src mermaid :exports none\ngraph TD\n#+end_src\n";
        assert_eq!(apply_exports(m), m);
        let open = "#+begin_src sh :exports none\nx\n";
        assert_eq!(apply_exports(open), open);
        assert_eq!(apply_exports("#+begin_quote\n#+begin_src sh :exports none\nx\n#+end_src\n#+end_quote\n"), "#+begin_quote\n#+end_quote\n");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sh_run(code: &str, timeout: Duration) -> Out {
        run(&["sh".into()], "sh", code, &std::env::temp_dir(), timeout, None).unwrap()
    }

    #[test]
    fn only_listed_languages() {
        let tmp = std::env::temp_dir();
        assert!(run(&[], "sh", "echo hi", &tmp, TIMEOUT, None).unwrap_err().contains("babel_languages"));
        assert!(run(&["python".into()], "sh", "echo hi", &tmp, TIMEOUT, None).is_err());
        assert!(run(&["lua".into()], "lua", "print(1)", &tmp, TIMEOUT, None).unwrap_err().contains("only sh"));
        assert_eq!(run(&["SH".into()], "sh", "echo hi", &tmp, TIMEOUT, None).unwrap().output, "hi\n");
        assert!(run(&["sh".into()], "shell", "echo hi", &tmp, TIMEOUT, None).is_err(), "each name must be listed");
        assert!(run(&["sh".into()], "bash", "echo hi", &tmp, TIMEOUT, None).unwrap_err().contains("babel_languages"));
        if std::process::Command::new("bash").arg("-c").arg(":").status().is_ok() {
            let o = run(&["bash".into()], "bash", "[[ a == a* ]] && echo ${BASH_VERSION:+ok}", &tmp, TIMEOUT, None).unwrap();
            assert_eq!(o.output, "ok\n");
        }
    }

    #[test]
    fn interpreters() {
        assert_eq!(interp("python3"), Some(("python3", "-c")));
        assert_eq!(interp("javascript"), Some(("node", "-e")));
        assert_eq!(interp("lua"), None);
        let tmp = std::env::temp_dir();
        for (lang, bin, code) in [("python", "python3", "print(1+1)"), ("node", "node", "console.log(1+1)"), ("ruby", "ruby", "puts 1+1"), ("perl", "perl", "print 1+1, qq(\n)")] {
            if std::process::Command::new(bin).arg("--version").output().is_ok() {
                assert_eq!(run(&[lang.into()], lang, code, &tmp, TIMEOUT, None).unwrap().output, "2\n", "{lang}");
            }
        }
        // `:results value`, as babel.ts `valueCode` wraps `return 6 * 7` for python3 -c.
        if std::process::Command::new("python3").arg("--version").output().is_ok() {
            let code = "def __margin_main():\n    return 6 * 7\n    pass\n__r = __margin_main()\nif __r is not None: print(__r)\n";
            assert_eq!(run(&["python".into()], "python", code, &tmp, TIMEOUT, None).unwrap().output, "42\n");
        }
    }

    #[test]
    fn output_and_exit() {
        let o = sh_run("echo out; echo err >&2; exit 3", TIMEOUT);
        assert_eq!((o.output.as_str(), o.exit), ("out\nerr\n[exit 3]", Some(3)));
        let o = sh_run("printf ok", TIMEOUT);
        assert_eq!((o.output.as_str(), o.exit), ("ok", Some(0)));
        let o = sh_run("", TIMEOUT);
        assert_eq!((o.output.as_str(), o.exit), ("", Some(0)));
        assert!(sh_run("cat", TIMEOUT).exit == Some(0), "stdin is empty, not the app's");
    }

    #[test]
    fn stdin() {
        let (tmp, sh) = (std::env::temp_dir(), ["sh".to_string()]);
        let o = run(&sh, "sh", "wc -l | tr -d ' '; cat", &tmp, TIMEOUT, Some("")).unwrap();
        assert_eq!((o.output.as_str(), o.exit), ("0\n", Some(0)));
        assert_eq!(run(&sh, "sh", "cat", &tmp, TIMEOUT, Some("a\nb\n")).unwrap().output, "a\nb\n");
        assert_eq!(run(&sh, "sh", "head -1", &tmp, TIMEOUT, Some(&"x\n".repeat(200_000))).unwrap().output, "x\n", "a reader that stops early");
        assert!(run(&sh, "sh", "cat", &tmp, TIMEOUT, Some(&"x".repeat(MAX_IN + 1))).unwrap_err().contains("1 MiB"));
        // A child that never reads a pipe-filling input is still killed at the timeout.
        let t = Instant::now();
        let o = run(&sh, "sh", "sleep 30", &tmp, Duration::from_secs(1), Some(&"x".repeat(MAX_IN))).unwrap();
        assert!(o.exit != Some(0) && t.elapsed() < Duration::from_secs(5), "{o:?}");
    }

    #[test]
    fn runs_in_cwd() {
        let d = std::env::temp_dir().join(format!("margin-babel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("marker.txt"), "").unwrap();
        let o = run(&["sh".into()], "sh", "ls", &d, TIMEOUT, None).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(o.output, "marker.txt\n");
    }

    #[test]
    fn run_dir_stays_inside_notes() {
        let root = std::env::temp_dir().join(format!("margin-rundir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (notes, outside) = (root.join("notes"), root.join("outside"));
        std::fs::create_dir_all(notes.join("a/sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, notes.join("a/out")).unwrap();
        std::fs::write(notes.join("a/sub/m.txt"), "").unwrap();
        let note = notes.join("a/n.org");
        let canon = notes.canonicalize().unwrap();
        assert_eq!(run_dir(&notes, &note, "").unwrap(), canon.join("a"));
        assert_eq!(run_dir(&notes, &note, " ./sub ").unwrap(), canon.join("a/sub"));
        let o = run(&["sh".into()], "sh", "ls", &run_dir(&notes, &note, "sub").unwrap(), TIMEOUT, None).unwrap();
        assert_eq!(o.output, "m.txt\n");
        for bad in ["..", "sub/../..", "/tmp", "out", "nope"] {
            assert!(run_dir(&notes, &note, bad).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn output_is_cut() {
        let o = sh_run("yes x | head -c 200000", TIMEOUT);
        assert!(o.output.ends_with("\n[output cut at 64 KB]"), "{}", &o.output[o.output.len() - 40..]);
        assert!(o.output.len() < MAX + 40);
        // A command printing far more than the limit still finishes instead of blocking on a full pipe.
        let t = Instant::now();
        assert_eq!(sh_run("yes | head -c 5000000; echo done >&2", TIMEOUT).exit, Some(0));
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn timeout_kills_the_group() {
        let t = Instant::now();
        let o = sh_run("echo started; sleep 30 | cat", Duration::from_secs(1));
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
        assert_eq!(o.output, "started\n[stopped after 1 s]");
        // A background job holding the pipe after sh exits is stopped too.
        let t = Instant::now();
        let o = sh_run("sleep 30 & echo bg", Duration::from_secs(1));
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
        assert!(o.output.starts_with("bg\n[stopped after"), "{}", o.output);
        // Nothing in the pipeline outlives the kill.
        let d = std::env::temp_dir().join(format!("margin-babel-kill-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        run(&["sh".into()], "sh", "(sleep 2; touch late) | cat", &d, Duration::from_secs(1), None).unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        let late = d.join("late").exists();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(!late, "the subshell kept running after the timeout");
    }

    #[test]
    fn tangle_writes_inside_the_notes_folder_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("margin-tangle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (notes, outside) = (root.join("notes"), root.join("outside"));
        std::fs::create_dir_all(notes.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, notes.join("sub/out")).unwrap();
        let note = notes.join("sub/n.org");
        let f = |path: &str, content: &str, exec: bool, mkdirp: bool| Tangle { path: path.into(), content: content.into(), exec, mkdirp };
        let err = |path: &str, mkdirp: bool| tangle(&notes, &note, &[f(path, "x", false, mkdirp)], true).unwrap_err();

        assert!(err("../../outside/x", true).contains("without .."));
        assert!(err(outside.join("x").to_str().unwrap(), true).contains("without .."));
        assert!(err("out/x", true).contains("outside the notes"), "a symlink out is refused");
        assert!(err("out/new/x", true).contains("outside the notes"));
        assert!(err("new/x", false).contains(":mkdirp"));
        assert!(err("", false).contains("relative"));
        for p in ["n.org", "other.org", "sub/x.org", "X.ORG", "new/y.Org"] {
            assert!(err(p, true).contains("is a note"), "{p}");
        }
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);

        // New files: nothing would change, so no confirm; :mkdirp creates folders, :shebang makes it executable.
        let files = [f("bin/run.sh", "#!/bin/sh\necho\n", true, true), f("a.conf", "a\n", false, false)];
        assert_eq!(tangle(&notes, &note, &files, false).unwrap(), Vec::<String>::new());
        assert!(!notes.join("sub/bin").exists(), "a dry run writes nothing");
        tangle(&notes, &note, &files, true).unwrap();
        assert_eq!(std::fs::read_to_string(notes.join("sub/bin/run.sh")).unwrap(), "#!/bin/sh\necho\n");
        assert_eq!(std::fs::metadata(notes.join("sub/bin/run.sh")).unwrap().permissions().mode() & 0o777, 0o755);
        // Same content again: nothing to confirm or back up. Changed content: listed, and the old one kept as .bak.
        assert!(tangle(&notes, &note, &files, true).unwrap().is_empty());
        assert!(!notes.join("sub/a.conf.bak").exists());
        let changed = [f("a.conf", "b\n", false, false)];
        assert_eq!(tangle(&notes, &note, &changed, false).unwrap(), ["a.conf"]);
        assert_eq!(std::fs::read_to_string(notes.join("sub/a.conf")).unwrap(), "a\n");
        tangle(&notes, &note, &changed, true).unwrap();
        assert_eq!(std::fs::read_to_string(notes.join("sub/a.conf")).unwrap(), "b\n");
        assert_eq!(std::fs::read_to_string(notes.join("sub/a.conf.bak")).unwrap(), "a\n");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_stays_inside_notes() {
        let root = std::env::temp_dir().join(format!("margin-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (notes, outside) = (root.join("notes"), root.join("outside"));
        std::fs::create_dir_all(notes.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, notes.join("sub/out")).unwrap();
        let note = notes.join("sub/n.org");
        for bad in ["../x.png", "/tmp/x.png", "out/x.png", "", "a/../../x"] {
            let e = file(&notes, &note, bad).unwrap_err();
            assert!(e.starts_with(":file") && !e.contains("tangle"), "{bad}: {e}");
        }
        let f = file(&notes, &note, "img/x.png").unwrap();
        assert_eq!((f.path, f.exists), (notes.join("sub/img/x.png").to_string_lossy().into_owned(), false));
        std::fs::write(notes.join("sub/x.png"), "").unwrap();
        assert!(file(&notes, &note, "./x.png").unwrap().exists);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn write_file_stays_inside_notes() {
        let root = std::env::temp_dir().join(format!("margin-wfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (notes, outside) = (root.join("notes"), root.join("outside"));
        std::fs::create_dir_all(notes.join("sub/dir")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("f.txt"), "keep").unwrap();
        std::os::unix::fs::symlink(&outside, notes.join("sub/out")).unwrap();
        std::os::unix::fs::symlink(outside.join("f.txt"), notes.join("sub/link.txt")).unwrap();
        let note = notes.join("sub/n.org");
        for bad in ["../x.txt", "/tmp/x.txt", "out/x.txt", "out/new/x.txt", "link.txt", "", "n.org", "a/../../x"] {
            let e = write_file(&notes, &note, bad, "x").unwrap_err();
            assert!(e.starts_with(":file") && !e.contains("tangle"), "{bad}: {e}");
        }
        assert!(write_file(&notes, &note, "dir", "x").unwrap_err().contains("folder"));
        assert_eq!(std::fs::read_to_string(outside.join("f.txt")).unwrap(), "keep");
        assert!(!outside.join("new").exists());
        write_file(&notes, &note, "a/b/x.txt", "one\n").unwrap();
        write_file(&notes, &note, "a/b/x.txt", "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(notes.join("sub/a/b/x.txt")).unwrap(), "two\n");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
