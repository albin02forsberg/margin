mod activity;
mod ai;
mod attach;
mod babel;
mod backup;
mod config;
mod crypt;
mod embed;
mod export;
mod feeds;
mod highlights;
mod ics;
mod ledger;
mod macros;
mod media;
mod mcp;
mod mdimport;
mod taskimport;
#[cfg(desktop)]
mod idle;
#[cfg(target_os = "linux")]
mod wayland_idle;
mod notes;
mod org;
mod quit;
mod remind;
mod retrieve;
mod timeclock;
mod tray;
mod watcher;
mod weblink;
mod bib;
mod cli;
pub use cli::cli;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use config::Config;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use notify_debouncer_mini::{new_debouncer, notify, DebounceEventResult, Debouncer};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use timeclock::{format_hm, Project, Tc};

type R<T> = Result<T, String>;

struct App {
    cfg_path: PathBuf,
    cfg: Mutex<Config>,
    /// Why config.toml couldn't be loaded (the last good settings, or the defaults at startup, stay); cleared by a good reload.
    cfg_error: Mutex<Option<String>>,
    profile: Mutex<String>,
    cache: org::Cache,
    watcher: Mutex<Option<Debouncer<notify::RecommendedWatcher>>>,
    /// The semantic index in memory (#1010), loaded on first use; see `index_in`.
    semantic: Mutex<Option<embed::Cached>>,
    /// The passphrase of the last lock/unlock (#1086), in memory only; see `crypt_pass`.
    crypt: PassSlot,
}

impl App {
    fn cfg(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }
    fn profile(&self) -> String {
        self.profile.lock().unwrap().clone()
    }
    fn profile_file(&self) -> PathBuf {
        self.cfg().data().join("active-profile.txt")
    }
    fn tc(&self) -> Tc {
        tc_of(&self.cfg(), &self.profile())
    }
    fn kw(&self) -> org::Kw {
        kw_of(&self.cfg())
    }
    /// Parsed notes, minus the capture-template files.
    fn files(&self) -> Vec<Arc<org::OrgFile>> {
        files_of(&self.cfg(), &self.cache)
    }
    fn semantic(&self) -> MutexGuard<'_, Option<embed::Cached>> {
        self.semantic.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The semantic index slot, or None while a reindex round holds it.
    fn semantic_now(&self) -> Option<MutexGuard<'_, Option<embed::Cached>>> {
        match self.semantic.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
    fn backup(&self) {
        let c = self.cfg();
        backup::backup(&c.data(), true);
        backup::backup(&c.notes(), false);
    }
    /// The notes root and the dirs an `#+INCLUDE:` may never read (data, config), for notes::IncludeRoots.
    fn include_roots(&self) -> (PathBuf, [PathBuf; 2]) {
        let c = self.cfg();
        (c.notes(), [c.data(), self.cfg_path.parent().unwrap().to_path_buf()])
    }
    /// Only let the frontend touch files under the notes, data or config dirs.
    fn check(&self, p: &Path) -> R<()> {
        let c = self.cfg();
        check_in(&[c.notes(), c.data(), self.cfg_path.parent().unwrap().to_path_buf()], p)
    }
}

/// PROFILE's timeclock (App::tc; also `margin --mcp`, which has no App).
fn tc_of(c: &Config, profile: &str) -> Tc {
    let p = profile.to_lowercase();
    Tc { dir: c.data().join(&p), diary: c.notes().join(format!("dagbok-{p}.org")), cal: timeclock::Calendar::new(c.expected_daily_hours, &c.weekday_hours).with_days(&c.public_holidays, &c.extra_days_off) }
}

fn kw_of(c: &Config) -> org::Kw {
    org::Kw { todo: c.todo_keywords.clone(), done: c.done_keywords.clone() }
}

/// Parsed notes, minus the capture-template files.
fn files_of(c: &Config, cache: &org::Cache) -> Vec<Arc<org::OrgFile>> {
    let mut v = org::scan(&c.notes(), &kw_of(c), cache);
    if let Some(t) = c.templates_path() {
        v.retain(|f| !f.path.starts_with(&t));
    }
    v
}

/// The profile saved in `active-profile.txt`, else the first one.
fn saved_profile(c: &Config) -> String {
    let saved = std::fs::read_to_string(c.data().join("active-profile.txt")).unwrap_or_default();
    c.profiles.iter().find(|p| **p == saved.trim()).or(c.profiles.first()).cloned().unwrap_or("Work".into())
}

/// App::check's rule: P has no `..` and lies under one of ROOTS (compared as written, never resolved).
fn check_in(roots: &[PathBuf], p: &Path) -> R<()> {
    if p.components().any(|c| c == Component::ParentDir) || !roots.iter().any(|r| p.starts_with(r)) {
        return Err(format!("{} is outside the notes/data/config dirs", p.display()));
    }
    Ok(())
}

/// P lies under NOTES (the stricter scope of note renames; check_in also allows data and config).
fn in_notes(notes: &Path, p: &Path) -> R<()> {
    if !p.starts_with(notes) {
        return Err(format!("{} isn't in the notes folder", p.display()));
    }
    Ok(())
}

/// A CSV export may go anywhere the user picks (export_dir defaults to ~/Desktop), but only to an
/// absolute `.csv` path with no `..`, and never into the data/config dirs (time logs, config.toml).
fn csv_dest(p: &Path, forbidden: &[PathBuf]) -> R<()> {
    let csv = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    if !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) || !csv {
        return Err(format!("{} must be an absolute path to a .csv file", p.display()));
    }
    if forbidden.iter().any(|r| p.starts_with(r)) {
        return Err(format!("{} is inside the app's data or config folder", p.display()));
    }
    Ok(())
}

/// A relative CSV name (e.g. `report.csv`) lands in `export_dir`; absolute paths pass through.
fn csv_target(p: PathBuf, export_dir: &Path) -> PathBuf {
    if p.is_relative() { export_dir.join(p) } else { p }
}

fn today() -> NaiveDate {
    timeclock::now().date()
}

fn date(input: &str) -> R<NaiveDate> {
    date_at(input, today())
}

fn past_date(input: &str) -> R<NaiveDate> {
    org::read_past_date(input, today()).map(|d| d.0).ok_or_else(|| format!("can't read a past date: {input}"))
}

fn date_at(input: &str, today: NaiveDate) -> R<NaiveDate> {
    org::read_date(input, today).map(|d| d.0).ok_or_else(|| format!("can't parse date: {input}"))
}

// ---------------------------------------------------------------- config & files

/// The tutorial note, kept beside config.toml so its examples stay out of the agenda.
/// Written when missing; returns its path and whether it was just written (first run).
#[tauri::command]
fn tutorial(s: State<App>) -> R<(PathBuf, bool)> {
    let p = s.cfg_path.with_file_name("tutorial.org");
    let new = !p.exists();
    if new {
        std::fs::write(&p, include_str!("tutorial.org")).map_err(|e| e.to_string())?;
    }
    Ok((p, new))
}

/// Looks shipped in theme.css: a user file with one of these names is ignored.
const BUILTIN_LOOKS: [&str; 3] = ["classic", "retro", "emacs"];

/// Where user looks (`<name>.css`) live: `looks/` beside config.toml.
fn looks_dir(s: &App) -> PathBuf {
    s.cfg_path.with_file_name("looks")
}

/// A look name that stays a plain file name in the looks folder: no separators, no leading dot (so no `..`).
fn look_ok(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0'])
}

/// The user looks in DIR: the sorted stems of its `.css` files, minus the built-in names and unusable ones.
fn looks_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "css"))
        .filter_map(|p| p.file_stem()?.to_str().map(String::from))
        .filter(|n| look_ok(n) && !BUILTIN_LOOKS.contains(&n.as_str()))
        .collect();
    v.sort();
    v
}

/// The user init scripts: `{name, text}` of each `*.js` / `*.ts` (not `*.d.ts`) in `init/` beside config.toml, sorted by name. Never creates the dir.
#[tauri::command]
fn list_init_scripts(s: State<App>) -> Vec<serde_json::Value> {
    init_scripts_in(&s.cfg_path.with_file_name("init"))
}

fn init_scripts_in(dir: &Path) -> Vec<serde_json::Value> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "js" || e == "ts"))
        .filter_map(|p| Some((p.file_name()?.to_str()?.to_string(), std::fs::read_to_string(&p).ok()?)))
        .filter(|(n, _)| !n.ends_with(".d.ts"))
        .collect();
    v.sort();
    v.into_iter().map(|(name, text)| serde_json::json!({ "name": name, "text": text })).collect()
}

/// Create `margin.d.ts` with TEXT in DIR (made if missing) unless it exists; true when written. Never overwrites.
fn write_init_types_in(dir: &Path, text: &str) -> std::io::Result<bool> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join("margin.d.ts")) {
        Ok(mut f) => f.write_all(text.as_bytes()).map(|_| true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// Write the init script types to `init/margin.d.ts` once; an existing (maybe edited) file is left alone. Returns whether it wrote.
#[tauri::command]
fn write_init_types(s: State<App>, text: String) -> R<bool> {
    write_init_types_in(&s.cfg_path.with_file_name("init"), &text).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_looks(s: State<App>) -> Vec<String> {
    looks_in(&looks_dir(&s))
}

/// The CSS of user look NAME, or None for a built-in or a missing file (the look then falls back to classic).
#[tauri::command]
fn read_look(s: State<App>, name: String) -> R<Option<String>> {
    if !look_ok(&name) {
        return Err(format!("not a look name: {name}"));
    }
    if BUILTIN_LOOKS.contains(&name.as_str()) {
        return Ok(None);
    }
    Ok(std::fs::read_to_string(looks_dir(&s).join(format!("{name}.css"))).ok())
}

#[tauri::command]
fn config(s: State<App>) -> Value {
    let c = s.cfg();
    let tc = s.tc();
    json!({
        "config": c, "defaults": Config::default(), "config_path": s.cfg_path, "notes": c.notes(), "data": c.data(), "export": config::expand(&c.export_dir),
        "profile": s.profile(), "log_path": tc.log_path(), "projects_path": tc.projects_path(), "diary_path": tc.diary, "config_error": s.cfg_error.lock().unwrap().clone(),
        "config_missing": matches!(s.cfg_path.try_exists(), Ok(false)),
    })
}

/// Write the current settings to a missing config.toml (never over one that exists again) and reload.
#[tauri::command]
fn config_recreate(app: AppHandle, s: State<App>) -> R<String> {
    config::recreate(&s.cfg_path, &s.cfg())?;
    reload_config(app, s)
}

/// Re-read config.toml and apply it. Before the swap the open session is clocked out of the
/// log it started in if the folders or profile change (whoever edited the file); afterwards the
/// profile falls back to the first one if gone. Returns a warning (or "") for a shortcut that
/// won't register and for files left behind in old folders. A broken or missing file keeps the current settings (and is reported via `cfg_error`).
#[tauri::command(async)]
fn reload_config(app: AppHandle, s: State<App>) -> R<String> {
    let new = Config::load(&s.cfg_path).inspect_err(|e| *s.cfg_error.lock().unwrap() = Some(e.clone()))?;
    let (old, profile) = (s.cfg(), s.profile());
    if s.tc().locked(|tc| clock_out_before_setup(tc, &old, &new, &profile))? {
        s.backup();
    }
    org::set_week_start(new.week_start());
    *s.cfg.lock().unwrap() = new.clone();
    *s.cfg_error.lock().unwrap() = None;
    s.cache.clear();
    watch(&app);
    apply_spellcheck(&app, new.spellcheck, &new.spellcheck_languages);
    // A shortcut that won't register is reported, but the rest still applies.
    let rebind = rebind_capture(&app, &old.capture_shortcut, &new.capture_shortcut).err();
    if let Some(p) = new.profiles.first().filter(|_| !new.profiles.contains(&profile)) {
        tc_switch_profile(s, p.clone())?;
    }
    Ok(rebind.into_iter().chain([orphan_warning(&old, &new)]).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
}

/// Turn WebKitGTK's spell checker on or off for the main window (#514); it is off by default
/// and ignores the `spellcheck` attribute until then. WebKit on macOS and WebView2 need nothing.
#[cfg(target_os = "linux")]
fn apply_spellcheck(app: &AppHandle, on: bool, langs: &[String]) {
    use webkit2gtk::{WebContextExt, WebViewExt};
    let Some(w) = app.get_webview_window("main") else { return };
    let langs = langs.to_vec();
    if let Err(e) = w.with_webview(move |v| {
        if let Some(c) = v.inner().context() {
            c.set_spell_checking_enabled(on);
            // An empty list would leave WebKit's previous languages (or none) in place, so an
            // unset config falls back to the system locale (#565).
            let langs = if langs.is_empty() {
                let names = webkit2gtk::glib::language_names();
                system_spell_langs(&names.iter().map(|n| n.as_str()).collect::<Vec<_>>())
            } else {
                langs
            };
            c.set_spell_checking_languages(&langs.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }) {
        eprintln!("spellcheck: {e}");
    }
}
#[cfg(not(target_os = "linux"))]
fn apply_spellcheck(_: &AppHandle, _: bool, _: &[String]) {}

/// Spell-check languages from locale names (`sv_SE.UTF-8`, `sv`, `C`): keep `ll_CC` ones with the
/// encoding/modifier stripped, deduped; `["en_US"]` when none qualify.
#[cfg(any(target_os = "linux", test))]
fn system_spell_langs(names: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names {
        let l = n.split(['.', '@']).next().unwrap_or("");
        if l.split_once('_').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) && !out.iter().any(|o| o == l) {
            out.push(l.to_string());
        }
    }
    if out.is_empty() {
        out.push("en_US".into());
    }
    out
}

/// Move the quick-capture shortcut from OLD to NEW (either may be empty = none).
#[cfg(desktop)]
fn rebind_capture(app: &AppHandle, old: &str, new: &str) -> R<()> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    if old == new {
        return Ok(());
    }
    let gs = app.global_shortcut();
    if !old.is_empty() {
        let _ = gs.unregister(old); // may never have registered (e.g. Wayland)
    }
    if new.is_empty() {
        return Ok(());
    }
    gs.register(new).map_err(|e| format!("quick capture shortcut {new}: {e}"))
}
#[cfg(not(desktop))]
fn rebind_capture(_: &AppHandle, _: &str, _: &str) -> R<()> {
    Ok(())
}

/// Add a `[[views]]` entry to config.toml (or RENAME the one with QUERY), leaving the rest of the file as written.
/// Returns reload_config's warning (or "").
#[tauri::command]
fn save_view(app: AppHandle, s: State<App>, name: String, query: String, rename: bool) -> R<String> {
    let text = std::fs::read_to_string(&s.cfg_path).map_err(|e| e.to_string())?;
    let new = if rename { config::rename_view(&text, &query, &name)? } else { config::add_view(&text, &name, &query)? };
    config::write_atomic(&s.cfg_path, new).map_err(|e| e.to_string())?;
    reload_config(app, s)
}

/// The setup prompts' answers (see config::setup): create the folders, save, reload, and
/// move to the first profile if the current one is gone. Returns a warning (or "") when
/// the old folders' files are left behind; nothing is moved.
#[tauri::command]
fn setup(app: AppHandle, s: State<App>, notes_dir: String, data_dir: String, profiles: String) -> R<String> {
    let text = std::fs::read_to_string(&s.cfg_path).map_err(|e| e.to_string())?;
    let (text, c) = config::setup(&text, &notes_dir, &data_dir, &profiles)?;
    apply_config(app, s, text, c)
}

/// The settings page's changed VALUES, RESET keys (see config::save), saved VIEWS and capture
/// TEMPLATES, editor SNIPPETS and FEEDS (see config::set_tables), saved like setup's answers.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn save_config(app: AppHandle, s: State<App>, values: toml::Table, reset: Option<Vec<String>>, views: Option<Vec<toml::Table>>, templates: Option<Vec<toml::Table>>, snippets: Option<Vec<toml::Table>>, feeds: Option<Vec<toml::Table>>) -> R<String> {
    let text = std::fs::read_to_string(&s.cfg_path).map_err(|e| e.to_string())?;
    let (mut text, mut c) = config::save(&text, values, &reset.unwrap_or_default())?;
    for (key, items) in [("views", views), ("templates", templates), ("snippets", snippets), ("feeds", feeds)] {
        if let Some(v) = items {
            (text, c) = config::set_tables(&text, key, v)?;
        }
    }
    apply_config(app, s, text, c)
}

/// Write config TEXT (parsed: C) and reload; see setup and reload_config.
fn apply_config(app: AppHandle, s: State<App>, text: String, c: Config) -> R<String> {
    for d in [c.notes(), c.data()] {
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    config::write_atomic(&s.cfg_path, text).map_err(|e| e.to_string())?;
    reload_config(app, s)
}

/// Clock out OLD_TC if the config moves the notes or data folder or drops PROFILE (the config
/// then points elsewhere, and the clock-out would land in the wrong log). An empty list drops nothing.
fn clock_out_before_setup(old_tc: &Tc, old: &Config, new: &Config, profile: &str) -> R<bool> {
    if old.notes() == new.notes() && old.data() == new.data() && (new.profiles.is_empty() || new.profiles.iter().any(|p| p == profile)) {
        return Ok(false);
    }
    old_tc.clock_out("Auto-clockout (Config changed folders or profiles)")
}

/// Which of the old notes/data folders and dropped profiles' time logs still hold files
/// that the new settings no longer point at (empty string if none).
fn orphan_warning(old: &Config, new: &Config) -> String {
    let has_files = |p: &Path| std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_some());
    let mut left: Vec<PathBuf> = vec![];
    for (o, n) in [(old.notes(), new.notes()), (old.data(), new.data())] {
        if o != n && has_files(&o) && !has_files(&n) {
            left.push(o);
        }
    }
    if old.data() == new.data() {
        let dropped = old.profiles.iter().filter(|p| !new.profiles.contains(p));
        left.extend(dropped.map(|p| old.data().join(p.to_lowercase())).filter(|d| has_files(d)));
    }
    left.dedup();
    if left.is_empty() {
        return String::new();
    }
    let list: Vec<_> = left.iter().map(|p| p.display().to_string()).collect();
    format!("Files stay in {} (nothing was moved); copy them over if you need them.", list.join(", "))
}

/// Whether CFG (the file or, for a symlink, its target CFG_REAL) is among PATHS, and the PATHS under ROOTS (minus .git),
/// sorted and deduplicated. Under the first root (the notes) dot entries (.trash, lock files) and Emacs `#…#` autosaves are noise and dropped too.
fn split_changes(paths: Vec<PathBuf>, cfg: &Path, cfg_real: &Path, roots: &[PathBuf]) -> (bool, Vec<PathBuf>) {
    let cfg_changed = paths.iter().any(|p| p == cfg || p == cfg_real);
    let noise = |p: &Path| p.strip_prefix(&roots[0]).is_ok_and(|r| r.components().any(|c| c.as_os_str().to_str().is_some_and(|n| n.starts_with('.') || (n.len() > 1 && n.starts_with('#') && n.ends_with('#')))));
    let mut rest: Vec<PathBuf> = paths.into_iter().filter(|p| roots.iter().any(|r| p.starts_with(r)) && !p.components().any(|c| c.as_os_str() == ".git") && !noise(p)).collect();
    rest.sort();
    rest.dedup();
    (cfg_changed, rest)
}

/// Whether a change to P can alter notes, agenda or tray: anything outside the notes folder NOTES, a `.org` file, a folder (also a dotted one, or a gone one: it can't be stat-ed) or a data file.
/// Other existing files in the notes (images, attachments) only matter to an open tab.
fn needs_refresh(p: &Path, notes: &Path) -> bool {
    !p.starts_with(notes) || !p.exists() || p.is_dir() || p.extension().is_none_or(|e| ["org", "jsonl", "json", "toml"].contains(&e.to_str().unwrap_or("org")))
}

/// Watch the notes and data dirs; the UI gets an "fs-changed" event (with the
/// changed paths and which of them `needs_refresh`) whenever anything there changes — our own writes, Emacs, sync tools.
/// config.toml edited elsewhere (so it no longer matches the loaded config) gets "config-changed",
/// a change in the looks folder "looks-changed".
fn watch(app: &AppHandle) {
    let s = app.state::<App>();
    let c = s.cfg();
    let handle = app.clone();
    let (cfg_path, roots) = (s.cfg_path.clone(), [c.notes(), c.data()]);
    let cfg_real = std::fs::canonicalize(&cfg_path).unwrap_or_else(|_| cfg_path.clone());
    let real = cfg_real.clone();
    let looks = looks_dir(&s);
    let _ = std::fs::create_dir_all(&looks);
    let looks_real = std::fs::canonicalize(&looks).unwrap_or_else(|_| looks.clone());
    let (looks_w, looks_rw) = (looks.clone(), looks_real.clone());
    let debouncer = new_debouncer(std::time::Duration::from_millis(150), move |res: DebounceEventResult| {
        let Ok(events) = res else { return };
        let all: Vec<PathBuf> = events.into_iter().map(|e| e.path).collect();
        if all.iter().any(|p| p.parent().is_some_and(|d| d == looks_w || d == looks_rw)) {
            let _ = handle.emit("looks-changed", ());
        }
        let (cfg_changed, paths) = split_changes(all, &cfg_path, &real, &roots);
        if cfg_changed {
            let disk = std::fs::read_to_string(&cfg_path).ok().and_then(|t| toml::from_str::<Config>(&t).ok());
            let s = handle.state::<App>();
            // A load error (cfg_error) means the file was broken or gone: a fix always reloads.
            if disk.and_then(|d| toml::Table::try_from(d).ok()) != toml::Table::try_from(s.cfg()).ok() || s.cfg_error.lock().unwrap().is_some() {
                let _ = handle.emit("config-changed", ());
            }
        }
        if !paths.is_empty() {
            let refresh: Vec<_> = paths.iter().filter(|p| needs_refresh(p, &roots[0])).collect();
            if !refresh.is_empty() {
                tray::refresh(&handle);
                write_calendar(&handle);
                if refresh.iter().any(|p| p.starts_with(&roots[0])) {
                    reindex(&handle);
                }
            }
            let _ = handle.emit("fs-changed", serde_json::json!({ "paths": paths, "refresh": refresh }));
        }
    });
    let mut d = match debouncer {
        Ok(d) => d,
        Err(e) => return eprintln!("file watching unavailable: {e}"),
    };
    for dir in [c.notes(), c.data()] {
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = d.watcher().watch(&dir, notify::RecursiveMode::Recursive) {
            eprintln!("can't watch {}: {e}", dir.display());
        }
    }
    // A symlinked config.toml: edits to its target land in the target's directory.
    let mut dirs = vec![s.cfg_path.parent().unwrap(), cfg_real.parent().unwrap(), looks.as_path(), looks_real.as_path()];
    dirs.dedup();
    for dir in dirs {
        if let Err(e) = d.watcher().watch(dir, notify::RecursiveMode::NonRecursive) {
            eprintln!("can't watch {}: {e}", dir.display());
        }
    }
    *s.watcher.lock().unwrap() = Some(d);
    reindex(app);
}

/// Where nightly builds (nightly.yml) publish their update manifest.
const NIGHTLY_UPDATES: &str = "https://github.com/albin02forsberg/margin/releases/download/nightly/latest.json";

/// The updater plugin's `check`, on the nightly channel when config.toml asks for it (the JS `check`
/// can't change endpoints); the frontend wraps the result in the plugin's `Update`.
#[tauri::command]
async fn update_check(webview: tauri::Webview, s: State<'_, App>) -> R<Option<Value>> {
    use tauri_plugin_updater::UpdaterExt;
    let e = |e: tauri_plugin_updater::Error| e.to_string();
    let mut b = webview.updater_builder();
    if s.cfg().nightly_updates {
        b = b.endpoints(vec![NIGHTLY_UPDATES.parse().unwrap()]).map_err(e)?;
    }
    let Some(u) = b.build().map_err(e)?.check().await.map_err(e)? else { return Ok(None) };
    let mut meta = json!({ "currentVersion": u.current_version, "version": u.version, "body": u.body, "rawJson": u.raw_json, "pacman": pacman_owned() });
    meta["rid"] = webview.resources_table().add(u).into();
    Ok(Some(meta))
}

/// Whether pacman installed this copy (packaging/arch, #127): it can't install the .deb update itself.
/// An AppImage runs from /tmp/.mount_*, so it still updates itself.
fn pacman_owned() -> bool {
    cfg!(target_os = "linux")
        && Path::new("/usr/bin/pacman").exists()
        && std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/"))
}

#[tauri::command(async)]
fn list_files(s: State<App>) -> Vec<PathBuf> {
    let mut v = org::org_paths(&s.cfg().notes());
    v.sort();
    v
}

#[tauri::command]
fn read_file(s: State<App>, path: PathBuf) -> R<String> {
    s.check(&path)?;
    read_or_empty(&path)
}

/// PATH's text; a missing file reads as "", anything else unreadable (a folder) is an error.
fn read_or_empty(path: &Path) -> R<String> {
    std::fs::read_to_string(path).or_else(|e| if path.exists() { Err(e.to_string()) } else { Ok(String::new()) })
}

/// Whether a save of TEXT may replace DISK (None: no file) when the caller last saw EXPECT
/// (None: overwrite anyway): not if someone else changed the file since. CRLF counts as LF.
fn may_overwrite(disk: Option<&str>, expect: Option<&str>, text: &str) -> bool {
    let (Some(d), Some(e)) = (disk, expect) else { return true };
    let d = d.replace("\r\n", "\n").replace('\r', "\n");
    d == e || d == text
}

/// Held across a note save and a rename's or trash's file moves and link rewrites, so a rename can't
/// write back a linking note over an autosave that landed after it read the note.
static NOTE_WRITES: Mutex<()> = Mutex::new(());

fn note_writes() -> std::sync::MutexGuard<'static, ()> {
    NOTE_WRITES.lock().unwrap_or_else(|e| e.into_inner())
}

/// write_file's save, under NOTE_WRITES so the disk check and the write are one step.
fn write_checked(path: &Path, text: String, expect: Option<&str>) -> R<()> {
    let _lock = note_writes();
    if expect.is_some() {
        let disk = std::fs::read_to_string(path);
        // An existing file we can't read is never overwritten (only a missing one counts as "no file").
        if let (Err(e), true) = (&disk, path.exists()) {
            return Err(format!("unreadable: {e}"));
        }
        if !may_overwrite(disk.ok().as_deref(), expect, &text) {
            return Err("changed-on-disk".into());
        }
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    config::write_atomic(path, text).map_err(|e| e.to_string())
}

/// Whether PATH exists (read_file reads a missing file as "", which an emptied file also gives).
#[tauri::command]
fn file_exists(s: State<App>, path: PathBuf) -> R<bool> {
    s.check(&path)?;
    Ok(path.exists())
}

/// Returns reload_config's warning when PATH is config.toml, else "". With EXPECT (the text the
/// frontend last saved or loaded), fails with "changed-on-disk" instead of overwriting another app's edit.
#[tauri::command]
fn write_file(app: AppHandle, s: State<App>, path: PathBuf, text: String, expect: Option<String>) -> R<String> {
    s.check(&path)?;
    write_checked(&path, text, expect.as_deref())?;
    if path == s.cfg_path {
        return reload_config(app, s);
    }
    Ok(String::new())
}

/// Copy SRC into NOTE's attachment folder; returns the link target relative to the note.
#[tauri::command]
fn attach_file(s: State<App>, note: PathBuf, src: PathBuf) -> R<String> {
    let name = src.file_name().ok_or("not a file")?.to_string_lossy().to_string();
    let c = s.cfg();
    attach_in(&c.notes(), &c.attachments_dir, &c.images_dir, &note, &name, |p| p.exists(), |dst| std::fs::copy(&src, dst).map(|_| ()))
}

/// Save the pasted bytes (raw body) as header `name` in header `note`'s attachment
/// folder; both headers percent-encoded. Returns the link target.
#[tauri::command]
fn attach_bytes(s: State<App>, request: tauri::ipc::Request) -> R<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected raw bytes".into()) };
    let header = |k: &str| -> R<String> {
        let v = request.headers().get(k).ok_or(format!("missing {k}"))?.to_str().map_err(|e| e.to_string())?;
        Ok(percent_encoding::percent_decode_str(v).decode_utf8().map_err(|e| e.to_string())?.into_owned())
    };
    let c = s.cfg();
    attach_in(&c.notes(), &c.attachments_dir, &c.images_dir, Path::new(&header("note")?), &header("name")?, |p| p.exists(), |dst| std::fs::write(dst, bytes))
}

/// Reserves the name with `create_new`, so concurrent attaches of one name don't collide
/// (`taken` may be stale; an `AlreadyExists` retries).
fn attach_in(
    notes: &Path,
    dir: &str,
    images: &str,
    note: &Path,
    name: &str,
    taken: impl Fn(&Path) -> bool,
    write: impl FnOnce(&Path) -> std::io::Result<()>,
) -> R<String> {
    loop {
        let (dst, link) = attach::target(notes, dir, images, note, name, &taken)?;
        std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?;
        match std::fs::File::create_new(&dst) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dst.display())),
            Ok(_) => {}
        }
        return write(&dst).map(|_| link).map_err(|e| {
            let _ = std::fs::remove_file(&dst);
            format!("{}: {e}", dst.display())
        });
    }
}

/// Import the Markdown/Obsidian folder DIR as org notes under `imported/<name>/` (#900); DRY only reports.
#[tauri::command(async)]
fn md_import(s: State<App>, dir: String, dry: bool) -> R<mdimport::Summary> {
    let (c, dir) = (s.cfg(), config::expand(dir.trim()));
    mdimport::source_ok(&dir, &[c.notes(), c.data(), s.cfg_path.parent().unwrap().to_path_buf()])?;
    mdimport::import(&dir, &c.notes(), &c.attachments_dir, &c.images_dir, dry)
}

/// Import a Kindle `My Clippings.txt` or Readwise CSV at PATH as one note per book under `Reading/` (#1040);
/// existing notes are only appended to. DRY only reports; DRILL tags new highlights `drill`.
#[tauri::command(async)]
fn highlights_import(s: State<App>, path: String, dry: bool, drill: Option<bool>) -> R<highlights::Summary> {
    let (c, path) = (s.cfg(), config::expand(path.trim()));
    let _lock = note_writes();
    highlights::import(&path, &c.notes(), dry, drill.unwrap_or(false))
}

/// Import a todo.txt or Todoist CSV file at PATH as a new note `imported/<name>.org` (#1677); DRY only reports.
#[tauri::command(async)]
fn task_import(s: State<App>, path: String, dry: bool) -> R<taskimport::Summary> {
    let (c, path) = (s.cfg(), config::expand(path.trim()));
    let _lock = note_writes();
    taskimport::import(&path, &c.notes(), &c.todo_keywords, &c.done_keywords, chrono::Local::now().date_naive(), dry)
}

/// Completions of the typed path PREFIX for the import prompts (#1683); only lists a directory.
#[tauri::command(async)]
fn path_complete(prefix: String, dirs_only: bool) -> Vec<String> {
    path_completions(&prefix, dirs_only)
}

/// Entries of PREFIX's directory whose name starts with its last segment (any case), as PREFIX's directory part
/// plus the name: folders first with a trailing separator, dot entries only when the segment starts with `.`,
/// at most 200. A missing or unreadable directory, or a PREFIX without a separator, gives none.
fn path_completions(prefix: &str, dirs_only: bool) -> Vec<String> {
    let prefix = if prefix == "~" { "~/" } else { prefix };
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let Some(cut) = prefix.rfind(seps).map(|i| i + 1) else { return vec![] };
    let (dir, part) = prefix.split_at(cut);
    let Ok(rd) = std::fs::read_dir(config::expand(dir)) else { return vec![] };
    let part = part.to_lowercase();
    let mut v: Vec<(bool, String)> = rd
        .filter_map(|e| {
            let e = e.ok()?;
            let name = e.file_name().into_string().ok()?;
            if !name.to_lowercase().starts_with(&part) || (name.starts_with('.') && !part.starts_with('.')) {
                return None;
            }
            let is_dir = std::fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false); // follows symlinks
            (is_dir || !dirs_only).then_some((!is_dir, name))
        })
        .collect();
    v.sort_by_cached_key(|(file, n)| (*file, n.to_lowercase()));
    v.into_iter().take(200).map(|(file, n)| if file { format!("{dir}{n}") } else { format!("{dir}{n}{}", std::path::MAIN_SEPARATOR) }).collect()
}

/// Files under ROOT, skipping `.trash`.
fn attachment_files(root: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.file_name() != ".trash")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

/// The IMAGES folders (see `Config::images_dir`) anywhere under NOTES, skipping dot folders.
fn image_dirs(notes: &Path, images: &str) -> Vec<PathBuf> {
    if images.is_empty() {
        return vec![];
    }
    walkdir::WalkDir::new(notes)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir() && e.depth() > 0 && e.path().ends_with(images))
        .map(|e| e.into_path())
        .collect()
}

/// Files in the attachments and images folders (outside `.trash`) that no note links to.
#[tauri::command(async)]
fn unused_attachments(s: State<App>) -> Vec<PathBuf> {
    let c = s.cfg();
    let mut files = attachment_files(&c.notes().join(&c.attachments_dir));
    files.extend(image_dirs(&c.notes(), &c.images_dir).into_iter().flat_map(|d| attachment_files(&d)));
    files.sort();
    files.dedup();
    let notes = org::scan(&c.notes(), &s.kw(), &s.cache);
    let notes: Vec<(&Path, &str)> = notes.iter().map(|f| (f.path.as_path(), f.text.as_str())).collect();
    let mut v = attach::unused(&notes, &files);
    v.sort();
    v
}

/// Move FILE (a file under ROOT, outside `ROOT/.trash`) to `ROOT/.trash/<subpath>`, adding `.1`, `.2`… on a
/// name clash. Returns where it went.
fn trash_to(root: &Path, f: &Path) -> R<PathBuf> {
    let rel = f
        .strip_prefix(root)
        .ok()
        .filter(|r| f.is_file() && !r.starts_with(".trash") && r.components().all(|c| matches!(c, Component::Normal(_))))
        .ok_or_else(|| format!("{} can't be moved to {}", f.display(), root.join(".trash").display()))?;
    let trash = root.join(".trash");
    let mut dst = trash.join(rel);
    for i in 1.. {
        if !dst.exists() {
            break;
        }
        dst = trash.join(format!("{}.{i}", rel.display()));
    }
    std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(f, &dst).map_err(|e| format!("{}: {e}", f.display()))?;
    Ok(dst)
}

/// Where the trashed note TRASHED (under `ROOT/.trash`) goes back to: its subpath under ROOT, minus the
/// `.N` that `trash_to` appended on a name clash, and minus a tag rename's `tag-rename-*` folder (#816).
fn restore_target(root: &Path, trashed: &Path) -> R<PathBuf> {
    let bad = || format!("{} isn't a note in {}", trashed.display(), root.join(".trash").display());
    let mut rel = trashed
        .strip_prefix(root.join(".trash"))
        .ok()
        .filter(|r| r.components().all(|c| matches!(c, Component::Normal(_))))
        .ok_or_else(bad)?;
    if rel.components().count() > 1 && rel.iter().next().and_then(|c| c.to_str()).is_some_and(|c| c.starts_with("tag-rename-")) {
        rel = rel.strip_prefix(rel.iter().next().unwrap()).unwrap();
    }
    let name = rel.file_name().and_then(|n| n.to_str()).ok_or_else(bad)?;
    let base = match name.rsplit_once('.') {
        Some((b, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) && b.ends_with(".org") => b,
        _ => name,
    };
    if !base.ends_with(".org") {
        return Err(bad());
    }
    Ok(root.join(rel.with_file_name(base)))
}

/// Move the trashed note TRASHED back to its original place under ROOT; refuses to replace a file.
fn restore_to(root: &Path, trashed: &Path) -> R<PathBuf> {
    let to = restore_target(root, trashed)?;
    if !trashed.is_file() {
        return Err(format!("{} is gone", trashed.display()));
    }
    if to.exists() {
        return Err(format!("{} already exists; rename it first", to.strip_prefix(root).unwrap_or(&to).display()));
    }
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(trashed, &to).map_err(|e| format!("{}: {e}", trashed.display()))?;
    Ok(to)
}

/// The notes in `ROOT/.trash` (recursively) with their modification time (unix seconds), newest first.
fn trashed_in(root: &Path) -> Vec<(PathBuf, u64)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                walk(&p, out);
            } else {
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                out.push((p, t.map_or(0, |d| d.as_secs())));
            }
        }
    }
    let mut v = Vec::new();
    walk(&root.join(".trash"), &mut v);
    v.retain(|(p, _)| restore_target(root, p).is_ok());
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// The folder whose `.trash` attachment F goes to: ATTACH (the attachments folder) when F is in it,
/// else the nearest IMAGES folder under NOTES holding F.
fn trash_root(notes: &Path, attach: &Path, images: &str, f: &Path) -> R<PathBuf> {
    if f.starts_with(attach) {
        return Ok(attach.to_path_buf());
    }
    f.ancestors()
        .skip(1)
        .take_while(|a| a.starts_with(notes) && *a != notes)
        .find(|a| !images.is_empty() && a.ends_with(images))
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} isn't an attachment", f.display()))
}

/// Move attachment FILES to `<attachments_dir>/.trash/` (images to `<their images folder>/.trash/`),
/// keeping their subpaths.
#[tauri::command]
fn trash_attachments(s: State<App>, files: Vec<PathBuf>) -> R<()> {
    let c = s.cfg();
    for f in files {
        trash_to(&trash_root(&c.notes(), &c.notes().join(&c.attachments_dir), &c.images_dir, &f)?, &f)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- org

type SpentFn = std::rc::Rc<dyn Fn(&str, &str) -> Option<u32>>;

/// Minutes clocked on a heading by (category, title), from the time log (see timeclock::spent_on).
fn spent_lookup(s: &App) -> SpentFn {
    let tc = s.tc();
    let (spent, projects) = (timeclock::spent_by_task(&tc.events(), timeclock::now()), tc.projects());
    std::rc::Rc::new(move |cat, title| timeclock::spent_on(&spent, &projects, cat, title))
}

/// ITEMS with their clocked minutes (from SPENT, a spent_lookup) filled in.
fn with_spent(spent: &dyn Fn(&str, &str) -> Option<u32>, items: Vec<org::Item>) -> Vec<org::Item> {
    items.into_iter().map(|i| org::Item { spent: spent(&i.category, &i.title), ..i }).collect()
}

#[tauri::command(async)]
fn agenda(s: State<App>, start: String, days: i64) -> R<Vec<org::Item>> {
    let (files, start) = (s.files(), date(&start)?);
    // Birthdays (read-only, #1183) first on their day.
    let mut items: Vec<org::Item> = org::birthdays(&files, start, days, today(), s.cfg().birthday_lead_days).into_iter()
        .chain(org::agenda(&files, &s.kw(), start, days, today()).into_iter().filter(|i| !org::someday(&i.tags, &i.inherited))).collect();
    items.sort_by_key(|i| i.date);
    Ok(with_spent(&*spent_lookup(&s), items))
}

/// Stuck projects: open tasks with open subtasks but no next action (see org::stuck).
#[tauri::command(async)]
fn org_stuck(s: State<App>) -> Vec<org::Stuck> {
    org::stuck(&s.files(), &s.kw(), &s.cfg().stuck_next_keywords)
}

/// `:GOAL:` headings with the progress of their subtasks (see org::goals).
#[tauri::command(async)]
fn org_goals(s: State<App>) -> Vec<org::Goal> {
    org::goals(&s.files(), &s.kw(), today(), &*spent_lookup(&s))
}

/// (path, line) of open tasks scheduled before today (see org::overdue_scheduled).
#[tauri::command(async)]
fn overdue_scheduled(s: State<App>) -> Vec<(PathBuf, usize)> {
    org::overdue_scheduled(&s.files(), &s.kw(), today())
}

#[tauri::command(async)]
fn todos(s: State<App>) -> Vec<org::Item> {
    with_spent(&*spent_lookup(&s), org::todos(&s.files(), &s.kw(), false, |_, h| !h.someday(), today()))
}

/// The habits overview (`Space x H`): open habits over the last DAYS days, worst completion rate first.
#[tauri::command(async)]
fn habit_overview(s: State<App>, days: i64) -> Vec<org::Item> {
    org::habits(&s.files(), &s.kw(), today(), days.clamp(1, 366))
}

/// Tasks matching QUERY (see org::query).
#[tauri::command(async)]
fn search_todos(s: State<App>, query: String) -> R<Vec<org::Item>> {
    query_todos(&s, &s.files(), &query)
}

/// search_todos over FILES: the saved views' query path, shared with tasks blocks.
fn query_todos(s: &App, files: &[Arc<org::OrgFile>], query: &str) -> R<Vec<org::Item>> {
    let (kw, f) = (s.kw(), spent_lookup(s));
    let (g, bl) = (f.clone(), std::rc::Rc::new(org::blocked(files, &kw)));
    let b2 = bl.clone();
    let (keep, done) = org::query(query, today(), &kw, move |h| g(&h.category, &h.title), move |o, h| b2.contains_key(&(o.path.clone(), h.line)))?;
    Ok(with_spent(&*f, org::todos_with(files, &bl, &kw, done, keep, today())))
}

/// Open tasks tagged (own or inherited) `@NAME` or naming `@NAME` in the title, and other lines mentioning it.
fn person(files: &[Arc<org::OrgFile>], root: &Path, kw: &org::Kw, name: &str) -> (Vec<org::Item>, Vec<notes::Mention>) {
    let Some(re) = notes::person_re(name) else { return (vec![], vec![]) };
    let tag = format!("@{}", name.trim().trim_start_matches('@'));
    let keep = |_: &org::OrgFile, h: &org::Headline| h.tags.iter().chain(&h.inherited).any(|t| t.eq_ignore_ascii_case(&tag)) || re.is_match(&h.title);
    (org::todos(files, kw, false, keep, today()), notes::mentions_of(files, root, name))
}

/// Waiting-for tasks whose `:WAITING_ON:` names NAME (`@name`, the bare name, or a text mentioning `@name`).
fn waiting_on(files: &[Arc<org::OrgFile>], kw: &org::Kw, name: &str) -> Vec<org::Waiting> {
    let Some(re) = notes::person_re(name) else { return vec![] };
    let n = name.trim().trim_start_matches('@');
    org::waiting(files, kw, today()).into_iter().filter(|w| w.who.as_deref().is_some_and(|x| x.trim().trim_start_matches('@').eq_ignore_ascii_case(n) || re.is_match(x))).collect()
}

/// The person view (`Space n @`): `{ tasks, notes, payments, waiting }` for `@NAME`; PAYMENTS are their ledger entries
/// (#790) with the ledger's path, WAITING the tasks waiting on them (#808).
#[tauri::command(async)]
fn person_view(s: State<App>, name: String) -> Value {
    let (files, kw) = (s.files(), s.kw());
    let (tasks, notes) = person(&files, &s.cfg().notes(), &kw, &name);
    let payments: Vec<Value> = ledger_text(&s).map(|(p, t)| ledger::payments(&t, &name).into_iter().map(|r| json!({ "path": p, "line": r.line, "date": r.date, "cents": r.cents, "currency": r.currency, "text": r.text })).collect()).unwrap_or_default();
    let last = contacts(&s, std::slice::from_ref(&name)).into_values().next().map(|(d, src)| json!({ "date": d, "source": src }));
    json!({ "tasks": with_spent(&*spent_lookup(&s), tasks), "notes": notes, "payments": payments, "waiting": waiting_on(&files, &kw, &name), "last": last })
}

type Contacts = std::collections::HashMap<String, (NaiveDate, &'static str)>;

/// Last contact (#969) with each of NAMES, keyed lowercase without `@`: the latest of a non-task line mentioning
/// `@name` (DAY gives the file's day and source: a daily file's date, else its mtime, which only counts for names
/// with no other date since a sync bumps it), a done task tagged or titled
/// `@name` (its CLOSED day, "task") and PAYMENTS (payee, date: "ledger"). One pass over FILES outside `ROOT/.trash`.
fn last_contacts(files: &[Arc<org::OrgFile>], root: &Path, kw: &org::Kw, names: &[String], day: impl Fn(&org::OrgFile) -> Option<(NaiveDate, &'static str)>,
                 payments: &[(String, NaiveDate)]) -> Contacts {
    let mut keys: Vec<String> = names.iter().map(|n| n.trim().trim_start_matches('@').to_lowercase()).filter(|n| !n.is_empty()).collect();
    keys.sort_by_key(|n| std::cmp::Reverse(n.len())); // longest first, so `@anna-lena` isn't cut at `@anna`
    keys.dedup();
    let (mut out, mut weak) = (Contacts::new(), Contacts::new()); // weak: mtime-dated notes, only for names with no dated source
    let mut add = |n: &str, d: NaiveDate, src: &'static str| {
        let k = n.trim_start_matches('@').to_lowercase();
        let m = if src == "note" { &mut weak } else { &mut out };
        if keys.contains(&k) && m.get(&k).is_none_or(|(o, _)| d > *o) {
            m.insert(k, (d, src));
        }
    };
    let word = |n: &str| if n.ends_with(|c: char| c.is_alphanumeric() || c == '_') { r"\b" } else { "" };
    let alts: Vec<String> = keys.iter().map(|n| format!("{}{}", regex::escape(n), word(n))).collect();
    // notes::person_re for every name at once.
    let Some(re) = Some(alts).filter(|a| !a.is_empty()).and_then(|a| regex::Regex::new(&format!(r"(?i)(?:^|[^\w@.])@({})", a.join("|"))).ok()) else { return out };
    let trash = root.join(".trash");
    for f in files.iter().filter(|f| !f.path.starts_with(&trash) && re.is_match(&f.text)) {
        let tasks: std::collections::BTreeSet<usize> = f.headlines.iter().filter(|h| h.keyword.is_some()).map(|h| h.line).collect();
        if let Some((d, src)) = day(f) {
            // On the mtime path a heading counts by its title only: a `:@name:` tag is no contact.
            let titles: std::collections::HashMap<usize, &str> = f.headlines.iter().map(|h| (h.line, h.title.as_str())).collect();
            for (i, l) in f.text.lines().enumerate().filter(|(i, _)| !tasks.contains(i)) {
                let l = if src == "note" { titles.get(&i).copied().unwrap_or(l) } else { l };
                re.captures_iter(l).for_each(|c| add(&c[1], d, src));
            }
        }
        for h in f.headlines.iter().filter(|h| h.keyword.as_deref().is_some_and(|k| kw.is_done(k))) {
            let Some(d) = h.closed.map(|c| c.date()) else { continue };
            h.tags.iter().chain(&h.inherited).filter(|t| t.starts_with('@')).for_each(|t| add(t, d, "task"));
            re.captures_iter(&h.title).for_each(|c| add(&c[1], d, "task"));
        }
    }
    payments.iter().for_each(|(n, d)| add(n, *d, "ledger"));
    for (k, v) in weak {
        out.entry(k).or_insert(v);
    }
    out
}

/// `last_contacts` for NAMES over the app's notes (daily files dated by name, others by mtime) and ledger payees.
fn contacts(s: &App, names: &[String]) -> Contacts {
    let c = s.cfg();
    let root = c.notes();
    let day = |f: &org::OrgFile| {
        let daily = is_daily_path(&root, &c.daily_dir, &f.path).then(|| f.path.file_stem()?.to_str()?.get(..10)?.parse::<NaiveDate>().ok()).flatten();
        daily.map(|d| (d, "journal")).or_else(|| f.mtime.map(|t| (chrono::DateTime::<chrono::Local>::from(t).date_naive(), "note")))
    };
    let pays: Vec<(String, NaiveDate)> = ledger_text(s).map(|(_, t)| ledger::rows(&t, |e| e.payee().is_some()).into_iter().filter_map(|r| Some((r.payee?, r.date))).collect()).unwrap_or_default();
    last_contacts(&s.files(), &root, &s.kw(), names, day, &pays)
}

/// Last contact `(date, source)` per lowercased name, for sorting the `Space n @` picker (#969).
#[tauri::command(async)]
fn people_last(s: State<App>, names: Vec<String>) -> Contacts {
    contacts(&s, &names)
}

/// The waiting-for list (`Space x w`, #808): open WAIT tasks with whom and since when (see org::waiting).
#[tauri::command(async)]
fn waiting_for(s: State<App>) -> Vec<org::Waiting> {
    org::waiting(&s.files(), &s.kw(), today())
}

#[tauri::command]
fn org_heading(s: State<App>, text: String, line: usize) -> Option<org::Parts> {
    org::heading(&text, line, &s.kw())
}

/// Headline edits. OP: cycle (VALUE ±1) | keyword (VALUE or none; leaving WAIT drops `:WAITING_ON:`/`:WAITING_SINCE:`)
/// | waiting (VALUE: whom it waits on; see org::set_waiting) | priority (letter or none)
/// | priority-cycle (±1) | tags ("a:b") | title (new text) | child (title of a new last-child TODO) | shift ("SCHEDULED 1")
/// | effort ("0:30", "2h"; empty clears) | prop (a "KEY VALUE" per line; no VALUE removes KEY) | move ("SCHEDULED tomorrow": absolute date, keeps time and repeater)
/// | blocker ("ID TITLE": append to `:BLOCKER:`) | unblocker (ID: drop from `:BLOCKER:`) | ordered (toggle `:ORDERED:`).
#[tauri::command]
fn org_edit(s: State<App>, text: String, line: usize, op: String, value: Option<String>) -> R<String> {
    let (cfg, now) = (s.cfg(), timeclock::now());
    let new = org_edit_op(&text, line, &op, value, &s.kw(), now, cfg.log_done)?;
    // Only the date moves; a DONE repeater advance (keyword/cycle) is not a reschedule.
    Ok(if cfg.log_reschedule && matches!(op.as_str(), "shift" | "move") { org::log_reschedule(&text, &new, line, now) } else { new })
}

/// `org_edit` without app state or clock; LOG stamps `CLOSED:` on done (config `log_done`).
fn org_edit_op(text: &str, line: usize, op: &str, value: Option<String>, kw: &org::Kw, now: NaiveDateTime, log: bool) -> R<String> {
    let v = value.unwrap_or_default();
    let n = || v.trim().parse::<i32>().map_err(|_| format!("bad number: {v}"));
    let opt = || Some(v.trim()).filter(|x| !x.is_empty());
    Ok(match op {
        "cycle" | "keyword" => {
            let hl = org::headline_at(&text.lines().map(String::from).collect::<Vec<_>>(), line).unwrap_or(line);
            let t = if op == "cycle" { org::cycle_todo(text, line, kw, n()?, now, log) } else { org::set_keyword(text, line, kw, opt(), now, log) };
            org::drop_waiting(&t, hl, kw)
        }
        "waiting" => org::set_waiting(text, line, kw, &v, now)?,
        "priority" => org::set_priority(text, line, kw, opt()),
        "priority-cycle" => org::cycle_priority(text, line, kw, n()?),
        "title" if v.trim().is_empty() => return Err("A task needs a title.".into()),
        "title" => org::set_title(text, line, kw, &v),
        "child" if v.trim().is_empty() => return Err("A task needs a title.".into()),
        "child" => org::add_child(text, line, kw, &v),
        "note" if v.trim().is_empty() => return Err("The note is empty.".into()),
        "note" => org::add_note(text, line, &v, now),
        "effort" => org::set_effort(text, line, opt().map(|e| org::parse_effort(e).ok_or_else(|| format!("Not a duration: {e} (try 0:30, 2h or 45min)"))).transpose()?),
        "file-prop" => {
            let (k, val) = v.split_once('=').ok_or("file-prop needs \"KEY=VALUE\"")?;
            org::set_file_prop(text, k, val)?
        }
        "prop" => v.lines().filter(|l| !l.trim().is_empty()).try_fold(text.to_string(), |t, l| {
            let (k, val) = l.trim().split_once(' ').map_or((l.trim(), ""), |(k, v)| (k, v.trim()));
            if k.contains(':') { return Err(format!("bad property name {k}")) }
            Ok(org::set_prop(&t, line, k, Some(val).filter(|v| !v.is_empty())))
        })?,
        "blocker" => {
            let (id, title) = v.split_once(' ').unwrap_or((&v, ""));
            org::add_blocker(text, line, id, title.trim())?
        }
        "unblocker" => org::remove_blocker(text, line, v.trim()),
        "ordered" => org::toggle_ordered(text, line)?,
        "tags" => org::set_tags(text, line, kw, v.split(':').map(|t| t.trim().to_string()).collect()),
        "shift" => {
            let (kind, days) = v.split_once(' ').ok_or("shift needs \"KIND DAYS\"")?;
            org::shift_date(text, line, kind, days.trim().parse().map_err(|_| "bad day count")?)
        }
        "move" => {
            let (kind, input) = v.split_once(' ').ok_or("move needs \"KIND DATE\"")?;
            org::move_planning(text, line, kind, date_at(input.trim(), now.date())?)
        }
        o => return Err(format!("unknown org op {o}")),
    })
}

/// Sort the children of the heading at or above LINE (None: top level) by KEY; `KEY-` sorts descending.
#[tauri::command]
fn org_sort(s: State<App>, text: String, line: Option<usize>, key: String) -> R<String> {
    org::sort_children(&text, line, &s.kw(), key.trim_end_matches('-'), key.ends_with('-'))
}

#[tauri::command(async)]
fn org_targets(s: State<App>) -> Vec<org::Target> {
    org::targets(&s.files(), &s.cfg().notes())
}

/// Flashcards: headings tagged `:drill:` (see org::drill_cards).
#[tauri::command(async)]
fn drill_cards(s: State<App>) -> Vec<org::Card> {
    org::drill_cards(&s.files())
}

#[tauri::command(async)]
fn org_tags(s: State<App>) -> Vec<String> {
    org::all_tags(&s.files())
}

/// Returns [new source text, new destination text].
#[tauri::command]
fn org_refile(src: String, line: usize, dst: String, dst_line: Option<usize>) -> R<[String; 2]> {
    org::refile(&src, line, &dst, dst_line).map(|(a, b)| [a, b])
}

/// `org_refile` for several (non-nested) LINES, kept in source order.
#[tauri::command]
fn org_refile_many(src: String, lines: Vec<usize>, dst: String, dst_line: Option<usize>) -> R<[String; 2]> {
    org::refile_many(&src, &lines, &dst, dst_line).map(|(a, b)| [a, b])
}

#[tauri::command]
fn org_refile_same(text: String, line: usize, dst_line: Option<usize>) -> R<String> {
    org::refile_same(&text, line, dst_line)
}

/// `org_refile_same` for several (non-nested) LINES; also returns the target line after the cut.
#[tauri::command]
fn org_refile_same_many(text: String, lines: Vec<usize>, dst_line: Option<usize>) -> R<(String, Option<usize>)> {
    org::refile_same_many(&text, &lines, dst_line)
}

/// Returns the new destination text (the source is unchanged).
#[tauri::command]
fn org_refile_copy(src: String, line: usize, dst: String, dst_line: Option<usize>) -> R<String> {
    org::refile_copy(&src, line, &dst, dst_line)
}

#[tauri::command]
fn org_refile_copy_same(text: String, line: usize, dst_line: Option<usize>) -> R<String> {
    org::refile_copy_same(&text, line, dst_line)
}

/// N copies of the subtree at LINE after it, each with its dates moved one more STEP.
#[tauri::command]
fn org_clone(s: State<App>, text: String, line: usize, n: u32, step: String) -> R<String> {
    org::clone_shift(&text, line, n, &step, &s.kw())
}

#[tauri::command]
fn org_archive(src: String, line: usize, dst: String, src_path: String) -> R<[String; 2]> {
    org::archive(&src, line, &dst, &src_path, timeclock::now()).map(|(a, b)| [a, b])
}

/// `org_archive` for several (non-nested) LINES, kept in source order.
#[tauri::command]
fn org_archive_many(src: String, lines: Vec<usize>, dst: String, src_path: String) -> R<[String; 2]> {
    org::archive_many(&src, &lines, &dst, &src_path, timeclock::now()).map(|(a, b)| [a, b])
}

/// Every done subtree of SRC moved to the archive text DST: (new src, new dst, count).
#[tauri::command]
fn org_archive_done(s: State<App>, src: String, dst: String, src_path: String) -> (String, String, usize) {
    org::archive_done(&src, &dst, &src_path, timeclock::now(), &s.kw())
}

/// Date input → Some(date), "" → None, unreadable → error.
fn opt_date_at(input: &str, now: NaiveDateTime) -> R<Option<org::When>> {
    if input.trim().is_empty() {
        return Ok(None);
    }
    org::read_date_at(input, now).map(Some).ok_or_else(|| format!("can't read date \"{input}\""))
}

#[tauri::command]
fn task_entry(s: State<App>, title: String, priority: Option<String>, tags: Vec<String>, scheduled: String, deadline: String) -> R<String> {
    task_text(&s.cfg().todo_keywords, &title, priority.as_deref(), tags, &scheduled, &deadline, timeclock::now())
}

/// The heading `task_entry` files: the first TODO keyword, dates read relative to NOW.
fn task_text(todo: &[String], title: &str, priority: Option<&str>, tags: Vec<String>, scheduled: &str, deadline: &str, now: NaiveDateTime) -> R<String> {
    if title.trim().is_empty() {
        return Err("the task needs a title".into());
    }
    Ok(org::task_entry(title, todo.first().map(String::as_str), priority.filter(|p| !p.is_empty()), tags, opt_date_at(scheduled, now)?, opt_date_at(deadline, now)?))
}

/// Human preview of a date input, for live feedback while typing.
#[tauri::command]
fn date_preview(input: String, kind: Option<String>) -> String {
    if kind.as_deref() == Some("past") {
        return preview_when(if input.trim().is_empty() { Ok(None) } else { org::read_past_date(&input, today()).map(Some).ok_or(String::new()) }, false);
    }
    let scheduled = kind.as_deref() == Some("SCHEDULED");
    // Planning prompts (kind given) also take a `norepeat` word.
    if kind.is_some() && input.split_whitespace().any(|w| w == org::NO_REPEAT) {
        let rest = input.split_whitespace().filter(|w| *w != org::NO_REPEAT).collect::<Vec<_>>().join(" ");
        let d = date_preview_at(&rest, timeclock::now(), scheduled);
        return if d.is_empty() { "no repeat, keeps the date".into() } else if d.starts_with('✗') { d } else { format!("{d}, no repeat") };
    }
    date_preview_at(&input, timeclock::now(), scheduled)
}

/// SCHEDULED: a `-3d` cookie delays the entry instead of warning ahead.
fn date_preview_at(input: &str, now: NaiveDateTime, scheduled: bool) -> String {
    preview_when(opt_date_at(input, now), scheduled)
}

fn preview_when(when: R<Option<org::When>>, scheduled: bool) -> String {
    match when {
        Ok(None) => String::new(),
        Ok(Some((d, t, r, w))) => [Some(d.format("%A %-d %B %Y").to_string()), t, r.as_deref().and_then(repeat_text), w.as_deref().and_then(|w| warn_text(w, scheduled))]
            .into_iter().flatten().collect::<Vec<_>>().join(", "),
        Err(_) => "✗ can't read this date".into(),
    }
}

/// "+1w" -> "every week", "++2d" -> "every 2 days, catching up", ".+1m" -> "1 month after done".
fn repeat_text(r: &str) -> Option<String> {
    let c = org::REPEATER.captures(r)?;
    let unit = match &c[3] { "h" => "hour", "d" => "day", "w" => "week", "m" => "month", _ => "year" };
    let n = &c[2];
    let every = if n == "1" { unit.to_string() } else { format!("{n} {unit}s") };
    Some(match &c[1] {
        "+" => format!("every {every}"),
        "++" => format!("every {every}, catching up"),
        _ => format!("{n} {unit}{} after done", if n == "1" { "" } else { "s" }),
    })
}

/// "-3d" -> "warn 3 days before", "-1w" -> "warn 1 week before"; SCHEDULED: "show 3 days later".
fn warn_text(w: &str, scheduled: bool) -> Option<String> {
    let w = w.strip_prefix('-')?;
    let (n, u) = w.split_at(w.len().checked_sub(1)?);
    let unit = match u { "d" => "day", "w" => "week", "m" => "month", _ => "year" };
    let (verb, rel) = if scheduled { ("show", "later") } else { ("warn", "before") };
    Some(format!("{verb} {n} {unit}{} {rel}", if n == "1" { "" } else { "s" }))
}

#[tauri::command]
fn capture_insert(s: State<App>, text: String, heading: Option<String>, entry: String) -> String {
    org::capture_insert(&text, heading.as_deref(), &entry, &s.kw())
}

/// TEXT (the ledger file) with quick-add INPUT filed under its month: [new text, the entry line].
#[tauri::command]
fn ledger_add(s: State<App>, text: String, input: String) -> R<(String, String)> {
    let mut e = ledger::parse_quick(&input, today(), &s.cfg().ledger_currency)?;
    ledger::autocategory(&text, &mut e);
    Ok((ledger::add(&text, &e, &s.kw()), ledger::format_entry(&e)))
}

type LedgerMonth = (Option<PathBuf>, Vec<ledger::Total>, Vec<ledger::Row>, Vec<ledger::Budget>);

/// MONTH (`YYYY-MM`) of the ledger file: its path (None while the file doesn't exist), totals per currency, entries and category budgets.
#[tauri::command(async)]
fn ledger_month(s: State<App>, month: String) -> R<LedgerMonth> {
    let (p, text) = ledger_text(&s)?;
    let c = s.cfg();
    let (totals, rows) = ledger::summarize(&text, &month, &c.ledger_currency);
    let budgets = ledger::budgets(&c.ledger_budgets, &totals, &c.ledger_currency);
    Ok((p.exists().then_some(p), totals, rows, budgets))
}

/// The weekly review's ledger part (#1197): the 7 days from FROM (`YYYY-MM-DD`) against the week before, per currency, and
/// the category budgets this calendar month went over. Both empty without a ledger file.
#[tauri::command(async)]
fn ledger_week(s: State<App>, from: String) -> R<(Vec<ledger::Week>, Vec<ledger::Budget>)> {
    let from = NaiveDate::parse_from_str(&from, "%Y-%m-%d").map_err(|e| format!("bad week start {from:?}: {e}"))?;
    let (text, c) = (ledger_text(&s)?.1, s.cfg());
    let (totals, _) = ledger::summarize(&text, &today().format("%Y-%m").to_string(), &c.ledger_currency);
    let over = ledger::budgets(&c.ledger_budgets, &totals, &c.ledger_currency).into_iter().filter(|b| b.used > b.budget).collect();
    Ok((ledger::week_summary(&text, from, &c.ledger_currency), over))
}

/// The monthly review's ledger part (#1220): FROM's calendar month (`YYYY-MM-DD`) against the month before, per currency,
/// and the category budgets that month went over, shaped like `ledger_week`.
#[tauri::command(async)]
fn ledger_month_review(s: State<App>, from: String) -> R<(Vec<ledger::Week>, Vec<ledger::Budget>)> {
    let from = NaiveDate::parse_from_str(&from, "%Y-%m-%d").map_err(|e| format!("bad month start {from:?}: {e}"))?;
    let (text, c) = (ledger_text(&s)?.1, s.cfg());
    let (totals, _) = ledger::summarize(&text, &from.format("%Y-%m").to_string(), &c.ledger_currency);
    let over = ledger::budgets(&c.ledger_budgets, &totals, &c.ledger_currency).into_iter().filter(|b| b.used > b.budget).collect();
    Ok((ledger::month_summary(&text, from, &c.ledger_currency), over))
}

/// YEAR (`YYYY`) of the ledger file per month and category (#1196): its path (None while the file doesn't exist) and totals per currency.
#[tauri::command(async)]
fn ledger_year(s: State<App>, year: String) -> R<(Option<PathBuf>, Vec<ledger::Year>)> {
    let (p, text) = ledger_text(&s)?;
    let years = ledger::summarize_year(&text, &year, &s.cfg().ledger_currency);
    Ok((p.exists().then_some(p), years))
}

/// C's ledger file (`ledger_file` under the notes folder, its date placeholders filled for now). Shared with the MCP server.
fn ledger_path(c: &Config) -> R<PathBuf> {
    capture_file(&c.notes(), &c.ledger_file, None, timeclock::now())
}

/// The ledger file's path and text ("" while it doesn't exist).
fn ledger_text(s: &App) -> R<(PathBuf, String)> {
    let p = ledger_path(&s.cfg())?;
    s.check(&p)?;
    let t = read_or_empty(&p)?;
    Ok((p, t))
}

/// All-time ledger income and expense per currency of each project in NAMES (#790), for the project cards in one call.
#[tauri::command(async)]
fn ledger_projects(s: State<App>, names: Vec<String>) -> R<std::collections::BTreeMap<String, Vec<ledger::Total>>> {
    Ok(ledger::project_totals(&ledger_text(&s)?.1, &names, &ledger::id_categories(&s.files())))
}

/// Ledger entries dated START..=END as CSV at PATH (a bare name lands in `export_dir`), guarded like `tc_csv` (#791).
#[tauri::command(async)]
fn ledger_csv(s: State<App>, start: String, end: String, path: PathBuf) -> R<String> {
    let path = csv_target(path, &config::expand(&s.cfg().export_dir));
    csv_dest(&path, &[s.cfg().data(), s.cfg_path.parent().unwrap().to_path_buf()])?;
    let csv = ledger::to_csv(&ledger_text(&s)?.1, date(&start)?, date(&end)?);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    config::write_atomic(&path, &csv).map_err(|e| e.to_string())?;
    Ok(format!("✅ {} ledger entries exported to {}", csv.lines().count() - 1, path.display()))
}

/// Where the remembered CSV column mappings live: app state, in the local data dir (not data_dir, which backups commit).
fn import_memo(app: &AppHandle) -> R<PathBuf> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("ledger-import.json"))
}

/// A bank CSV at PATH (absolute `.csv`, not in the data or config folder; UTF-8, else read as Latin-1) and the mapping
/// SPEC it is read with (None: the one remembered for its header if that still parses, else guessed), and whether
/// that was the remembered one.
fn bank_csv(s: &App, app: &AppHandle, path: &Path, spec: Option<&str>) -> R<(String, ledger::Mapping, bool)> {
    let path = &config::expand(&path.to_string_lossy()); // `~/` from the path prompt (#1683)
    csv_dest(path, &[s.cfg().data(), s.cfg_path.parent().unwrap().to_path_buf()])?;
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let csv = String::from_utf8(b).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    if let Some(sp) = spec.filter(|s| !s.trim().is_empty()) {
        return Ok((csv, ledger::Mapping::parse(sp)?, false));
    }
    let memo = import_memo(app).ok().and_then(|p| ledger::remembered(&p, &csv)).and_then(|sp| ledger::Mapping::parse(&sp).ok());
    let remembered = memo.is_some();
    Ok((csv.clone(), memo.unwrap_or_else(|| ledger::Mapping::guess(&csv)), remembered))
}

/// What importing the bank CSV at PATH with SPEC (None: a guess) would propose, against the ledger and the inbox on disk:
/// `{ spec, remembered (read from the spec remembered for this header), rows: [[entry line, duplicate]] (the first 15), new, dupes, skipped }`.
#[tauri::command(async)]
fn ledger_import_preview(s: State<App>, app: AppHandle, path: PathBuf, spec: Option<String>) -> R<Value> {
    let (csv, m, remembered) = bank_csv(&s, &app, &path, spec.as_deref())?;
    let c = s.cfg();
    let inbox = std::fs::read_to_string(c.notes().join(&c.inbox)).unwrap_or_default();
    let ledger = ledger_text(&s)?.1;
    let (mut es, skipped) = ledger::read_csv(&csv, &m, &c.ledger_currency, &[&ledger, &inbox]);
    ledger::categorize_import(&ledger, &mut es);
    let dupes = es.iter().filter(|x| x.1).count();
    let rows: Vec<(String, bool)> = es.iter().take(15).map(|(e, d)| (ledger::format_entry(e), *d)).collect();
    Ok(json!({ "spec": m.spec(), "remembered": remembered, "rows": rows, "new": es.len() - dupes, "dupes": dupes, "skipped": skipped }))
}

/// TEXT (the inbox) with the new entries of the bank CSV at PATH proposed for review: [new text, added, duplicates].
#[tauri::command(async)]
fn ledger_import(s: State<App>, app: AppHandle, text: String, path: PathBuf, spec: String) -> R<(String, usize, usize)> {
    let (csv, m, _) = bank_csv(&s, &app, &path, Some(&spec))?;
    let ledger = ledger_text(&s)?.1;
    let (mut es, _) = ledger::read_csv(&csv, &m, &s.cfg().ledger_currency, &[&ledger, &text]);
    ledger::categorize_import(&ledger, &mut es);
    let new: Vec<ledger::Entry> = es.iter().filter(|x| !x.1).map(|x| x.0.clone()).collect();
    // Best effort: a failed write must not lose the import.
    if let Ok(p) = import_memo(&app) {
        ledger::remember(&p, &csv, &spec).ok();
    }
    Ok((ledger::propose(&text, &new, &s.kw()), new.len(), es.len() - new.len()))
}

/// Where the recurring rules' watermarks live (#1182): app state beside `ledger-import.json`.
fn recurring_marks(app: &AppHandle) -> R<PathBuf> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("ledger-recurring.json"))
}

/// The recurring ledger entries due today against LEDGER and INBOX (the texts as open):
/// `{ entries: [entry line], review, errors, marks }`; MARKS go back to `ledger_recurring_mark` once they are filed.
#[tauri::command]
fn ledger_recurring(s: State<App>, app: AppHandle, ledger: String, inbox: String) -> R<Value> {
    let c = s.cfg();
    let due = ledger::recurring(&c.ledger_recurring, &ledger::load_marks(&recurring_marks(&app)?), &[&ledger, &inbox], today(), &c.ledger_currency);
    let entries: Vec<String> = due.entries.iter().map(ledger::format_entry).collect();
    Ok(json!({ "entries": entries, "review": c.ledger_review_recurring, "errors": due.errors, "marks": due.marks }))
}

/// TEXT with ENTRIES (ledger lines) proposed for review (TEXT is the inbox) or filed under their months (the ledger).
#[tauri::command]
fn ledger_recurring_file(s: State<App>, text: String, entries: Vec<String>, review: bool) -> String {
    let es: Vec<ledger::Entry> = entries.iter().filter_map(|l| ledger::parse_entry(l)).collect();
    if review { ledger::propose(&text, &es, &s.kw()) } else { es.iter().fold(text, |t, e| ledger::add(&t, e, &s.kw())) }
}

/// Save the recurring rules' watermarks once their entries are filed.
#[tauri::command]
fn ledger_recurring_mark(app: AppHandle, marks: std::collections::BTreeMap<String, NaiveDate>) -> R<()> {
    ledger::save_marks(&recurring_marks(&app)?, &marks)
}

/// The entry under the heading at LINE of TEXT (an inbox proposal) filed into LEDGER: [new text, new ledger, entry line].
#[tauri::command]
fn ledger_accept(s: State<App>, text: String, line: usize, ledger: String) -> R<(String, String, String)> {
    ledger::accept(&text, line, &ledger, &s.kw())
}

/// Every open import proposal of TEXT filed into LEDGER: [new text, new ledger, count].
#[tauri::command]
fn ledger_accept_all(s: State<App>, text: String, ledger: String) -> R<(String, String, usize)> {
    ledger::accept_all(&text, &ledger, &s.kw())
}

/// Config templates, then one per .org file in <notes>/<templates_dir>/.
#[tauri::command]
fn capture_templates(s: State<App>) -> Vec<config::Template> {
    let c = s.cfg();
    let files = template_files(c.templates_path());
    c.templates.into_iter().chain(files).collect()
}

/// One template per .org file directly in DIR, by file name; unreadable files are skipped.
fn template_files(dir: Option<PathBuf>) -> Vec<config::Template> {
    let mut paths: Vec<PathBuf> = dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "org")).collect();
    paths.sort();
    paths.iter().filter_map(|p| Some(config::Template::from_file(&p.file_stem()?.to_string_lossy(), &std::fs::read_to_string(p).ok()?))).collect()
}

/// New-note templates: one per .org file in <notes>/<templates_dir>/notes/.
#[tauri::command]
fn note_templates(s: State<App>) -> Vec<config::Template> {
    template_files(s.cfg().templates_path().map(|t| t.join("notes")))
}

#[tauri::command]
fn template_prompts(body: String) -> Vec<org::Prompt> {
    org::template_prompts(&body)
}

/// Expand template BODY with ANSWERS and file it into TEXT: [new text, cursor line, cursor column].
/// DATETREE files it under today in an org datetree.
/// LINK / FILE are %a / %f: the link back to where the capture started and that note's file name.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn capture_template(s: State<App>, text: String, heading: Option<String>, body: String, answers: std::collections::HashMap<String, String>, selection: String, link: Option<String>, file: Option<String>, datetree: Option<bool>) -> (String, usize, usize) {
    let here = (link.as_deref().unwrap_or(""), file.as_deref().unwrap_or(""));
    let now = timeclock::now();
    let entry = org::expand_template(&body, now, &selection, here, |p| answers.get(p).cloned().unwrap_or_default());
    org::capture_template(&text, heading.as_deref(), datetree.unwrap_or(false).then(|| now.date()), &entry, &s.kw())
}

/// Resolve a strftime file pattern under the notes dir for DATE_INPUT (default
/// now), creating it as an org-roam note titled after its name if missing. With JOURNAL,
/// a new file also gets the `journal_template` expanded for that day, as does any new
/// file directly in the daily folder.
#[tauri::command]
fn capture_path(s: State<App>, file: String, date_input: Option<String>, journal: Option<bool>) -> R<PathBuf> {
    let now = timeclock::now();
    let p = capture_file(&s.cfg().notes(), &file, date_input.as_deref(), now)?;
    s.check(&p)?;
    if !p.exists() {
        let c = s.cfg();
        let journal = journal == Some(true) || is_daily_path(&c.notes(), &c.daily_dir, &p);
        let day = match date_input.as_deref() {
            Some(i) => date_at(i, now.date())?,
            None => now.date(),
        };
        new_day_file(&p, &if journal { journal_template_for(&c, day) } else { String::new() }, day)?;
    }
    Ok(p)
}

/// The journal template for DAY: `<templates_dir>/journal/<mon..sun>.org` if it has text, else the
/// `journal_template` setting.
pub(crate) fn journal_template_for(c: &config::Config, day: NaiveDate) -> String {
    let name = format!("{}.org", day.weekday().to_string().to_lowercase());
    c.templates_path()
        .and_then(|t| std::fs::read_to_string(t.join("journal").join(name)).ok())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| c.journal_template.clone())
}

/// Create P as an org-roam note titled after its name, with TEMPLATE expanded for DAY below it.
fn new_day_file(p: &Path, template: &str, day: NaiveDate) -> R<()> {
    let title = p.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    notes::write_note(p, &title).map_err(|e| e.to_string())?;
    append_journal_template(p, template, day)
}

/// The journal's day-file pattern in DAILY_DIR (the frontend's `journalFile`); an empty DAILY_DIR
/// keeps it in the notes folder rather than at `/`.
fn journal_file(daily_dir: &str) -> String {
    match daily_dir.trim_matches('/') {
        "" => "%Y-%m-%d.org".into(),
        d => format!("{d}/%Y-%m-%d.org"),
    }
}

/// Whether P is a direct child of the daily folder DAILY_DIR under NOTES.
fn is_daily_path(notes: &Path, daily_dir: &str, p: &Path) -> bool {
    !daily_dir.trim_matches('/').is_empty() && p.parent() == Some(notes.join(daily_dir).as_path())
}

/// Append TEMPLATE, expanded for DAY at midnight (prompts and `%^{}` empty), to the new note P.
fn append_journal_template(p: &Path, template: &str, day: NaiveDate) -> R<()> {
    if template.trim().is_empty() {
        return Ok(());
    }
    let mut body = org::expand_template(template, day.and_hms_opt(0, 0, 0).unwrap(), "", ("", ""), |_| String::new()).replace('\u{1}', ""); // %? marker
    if !body.ends_with('\n') {
        body.push('\n');
    }
    let mut f = std::fs::OpenOptions::new().append(true).open(p).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut f, body.as_bytes()).map_err(|e| e.to_string())
}

/// FILE (a strftime pattern) under NOTES for DATE_INPUT at NOW's time, or for NOW.
fn capture_file(notes: &Path, file: &str, date_input: Option<&str>, now: NaiveDateTime) -> R<PathBuf> {
    let t = match date_input {
        Some(i) => date_at(i, now.date())?.and_time(now.time()),
        None => now,
    };
    Ok(notes.join(org::fmt_time(t, file).ok_or_else(|| format!("bad date format in {file}"))?))
}

/// INPUT is org-read-date style; "rm" removes the entry; a `norepeat` word drops the
/// repeater (alone: keeps the date and time).
#[tauri::command]
fn org_planning(s: State<App>, text: String, line: usize, kind: String, input: String) -> R<String> {
    let new = planning_at(&text, line, &kind, &input, timeclock::now())?;
    Ok(if s.cfg().log_reschedule { org::log_reschedule(&text, &new, line, timeclock::now()) } else { new })
}

fn planning_at(text: &str, line: usize, kind: &str, input: &str, now: NaiveDateTime) -> R<String> {
    let stop = org::NO_REPEAT;
    let words: Vec<&str> = input.split_whitespace().collect();
    let d = if input.trim() == "rm" {
        None
    } else if words.contains(&stop) {
        let rest = words.iter().filter(|w| **w != stop).copied().collect::<Vec<_>>().join(" ");
        let (date, time, _, warn) = if rest.is_empty() {
            let old = org::planning_ts(text, line, kind);
            match old {
                Some(o) => (o.date, o.span(), None, None),
                None => return Ok(text.to_string()),
            }
        } else {
            org::read_date_at(&rest, now).ok_or("can't parse date")?
        };
        Some((date, time, Some(stop.to_string()), warn))
    } else {
        Some(org::read_date_at(input, now).ok_or("can't parse date")?)
    };
    Ok(org::set_planning(text, line, kind, d))
}

/// Active timestamp for INPUT (blank = today), keeping time range, repeater and warning.
fn date_stamp_at(input: &str, now: NaiveDateTime) -> R<String> {
    let (d, time, rep, warn) = opt_date_at(input, now)?.unwrap_or((now.date(), None, None, None));
    Ok(org::ts_string(d, time.as_deref(), rep.as_deref(), warn.as_deref()))
}

#[tauri::command]
fn date_stamp(input: String) -> R<String> {
    date_stamp_at(&input, timeclock::now())
}

#[tauri::command]
fn read_date(input: String) -> R<String> {
    date(&input).map(|d| d.to_string())
}

/// Like `read_date` for past days: weekday names look back, the future is refused.
#[tauri::command]
fn read_past_date(input: String) -> R<String> {
    past_date(&input).map(|d| d.to_string())
}

/// Category and title of the heading at LINE (for clock-in suggestions).
#[tauri::command]
fn org_context(s: State<App>, path: PathBuf, text: String, line: usize) -> Value {
    context_of(&org::parse(&path, &text, &s.kw()), line)
}

fn context_of(f: &org::OrgFile, line: usize) -> Value {
    match f.headlines.iter().rev().find(|h| h.line <= line) {
        Some(h) => json!({ "category": h.category, "title": h.title }),
        None => json!({ "category": f.category, "title": f.title }),
    }
}

// ---------------------------------------------------------------- notes

/// A new note titled TITLE, seeded with template BODY expanded with ANSWERS (its `%?` line is the
/// returned `line`, else 0).
#[tauri::command]
fn notes_new(s: State<App>, title: String, body: Option<String>, answers: Option<std::collections::HashMap<String, String>>) -> R<notes::Node> {
    let answers = answers.unwrap_or_default();
    let body = org::expand_template(&body.unwrap_or_default(), timeclock::now(), "", ("", ""), |p| answers.get(p).cloned().unwrap_or_default());
    new_note_at_cursor(&s.cfg().notes(), title, &body).map_err(|e| e.to_string())
}

/// `notes::new_note` with BODY minus its `%?` marker; the node's line is the marker's (0 if none).
fn new_note_at_cursor(dir: &Path, title: String, body: &str) -> std::io::Result<notes::Node> {
    let clean = body.replace('\u{1}', "");
    let (path, id) = notes::new_note(dir, &title, &clean)?;
    let line = match body.find('\u{1}') {
        Some(i) if !clean.trim().is_empty() => {
            let text = std::fs::read_to_string(&path)?;
            let head = text.len() - clean.trim_end().len() - 1; // the header new_note wrote before BODY
            text[..head].matches('\n').count() + body[..i].matches('\n').count()
        }
        _ => 0,
    };
    Ok(notes::Node { id, title, path, line })
}

/// Move the subtree at LINE of TEXT (the live text of PATH) into a new note
/// next to PATH, leaving a link. Returns [new text of PATH, new note's path].
#[tauri::command]
fn note_extract(s: State<App>, path: PathBuf, text: String, line: usize) -> R<[String; 2]> {
    s.check(&path)?;
    let dir = path.parent().ok_or("no folder")?;
    let mut new = PathBuf::new();
    let src = org::extract_subtree(&text, line, &s.kw(), |title, body| {
        let (p, id) = notes::new_note(dir, title, body).map_err(|e| e.to_string())?;
        new = p;
        Ok(id)
    })?;
    Ok([src, new.to_string_lossy().into_owned()])
}

type PassSlot = Mutex<Option<(String, std::time::Instant)>>;

/// GIVEN, else the cached passphrase unless it went unused for IDLE minutes (then it is dropped:
/// "passphrase-needed").
fn crypt_pass(slot: &PassSlot, given: Option<String>, idle: i64) -> R<String> {
    if let Some(p) = given.filter(|p| !p.is_empty()) {
        return Ok(p);
    }
    let mut c = slot.lock().unwrap_or_else(|e| e.into_inner());
    let ttl = std::time::Duration::from_secs(idle.max(1) as u64 * 60);
    *c = c.take().filter(|(_, t)| t.elapsed() < ttl);
    Ok(c.as_ref().ok_or("passphrase-needed")?.0.clone())
}

/// The frontend's own idle timer fired (no idle source): forget the passphrase.
#[tauri::command]
fn crypt_forget(s: State<App>) {
    *s.crypt.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Cache PASS after it worked, restarting its idle clock.
fn crypt_remember(slot: &PassSlot, pass: String) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((pass, std::time::Instant::now()));
}

/// Lock the heading on LINE of TEXT (the live text of PATH): keeps the local pre-encryption copy
/// first (crypt::backup_before_lock), then writes like write_file with EXPECT. Returns the new text
/// and, when this made the first copy of PATH, where it is.
fn crypt_lock_in(local: &Path, path: &Path, text: &str, line: usize, expect: &str, pass: &str, kw: &org::Kw) -> R<(String, Option<PathBuf>)> {
    let (new, _, _) = crypt::lock(text, line, pass, kw)?;
    let _lock = note_writes();
    if !may_overwrite(std::fs::read_to_string(path).ok().as_deref(), Some(expect), &new) {
        return Err("changed-on-disk".into());
    }
    let first = crypt::backup_before_lock(local, path, text)?;
    config::write_atomic(path, &new).map_err(|e| e.to_string())?;
    Ok((new, first.then(|| crypt::backup_path(local, path))))
}

/// Space n q (#1086): encrypt the body of the heading on LINE of TEXT (PATH's live text, last
/// saved as EXPECT). PASS omitted uses the cached passphrase.
#[tauri::command(async)]
fn crypt_lock(app: AppHandle, s: State<App>, path: PathBuf, text: String, line: usize, expect: String, pass: Option<String>) -> R<(String, Option<PathBuf>)> {
    s.check(&path)?;
    let pass = crypt_pass(&s.crypt, pass, s.cfg().idle_threshold_minutes)?;
    let local = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let r = crypt_lock_in(&local, &path, &text, line, &expect, &pass, &s.kw())?;
    crypt_remember(&s.crypt, pass);
    Ok(r)
}

/// Like `crypt_lock_in` but re-encrypts the locked heading from OLD to NEW (#1155). Never touches
/// the backup slot: TEXT is already ciphertext, so a copy of it would shadow the later plaintext one.
fn crypt_rekey_in(path: &Path, text: &str, line: usize, expect: &str, old: &str, new: &str) -> R<(String, Option<PathBuf>)> {
    let (out, _, _) = crypt::rekey(text, line, old, new)?;
    let _lock = note_writes();
    if !may_overwrite(std::fs::read_to_string(path).ok().as_deref(), Some(expect), &out) {
        return Err("changed-on-disk".into());
    }
    config::write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok((out, None))
}

/// Space n K (#1155): change the passphrase of the locked heading on LINE. OLD omitted uses the
/// cached one (a stale cache asks again: "passphrase-needed").
#[tauri::command(async)]
fn crypt_rekey(s: State<App>, path: PathBuf, text: String, line: usize, expect: String, passes: (String, Option<String>)) -> R<(String, Option<PathBuf>)> {
    s.check(&path)?;
    let (new, old) = passes;
    if new.is_empty() {
        return Err("the new passphrase is empty".into());
    }
    let given = old.as_ref().is_some_and(|p| !p.is_empty());
    let old = crypt_pass(&s.crypt, old, s.cfg().idle_threshold_minutes)?;
    let r = crypt_rekey_in(&path, &text, line, &expect, &old, &new).map_err(|e| if given || !e.starts_with("wrong passphrase") { e } else { "passphrase-needed".into() })?;
    crypt_remember(&s.crypt, new);
    Ok(r)
}

/// Like `crypt_rekey_in` but encrypts the edited PLAIN (the block must still decrypt to PREV) under
/// PASS (#1154). No backup either: TEXT already holds only ciphertext for this heading.
fn crypt_relock_in(path: &Path, text: &str, line: usize, expect: &str, prev: &str, plain: &str, pass: &str) -> R<String> {
    let (out, _) = crypt::relock(text, line, prev, plain, pass)?;
    let _lock = note_writes();
    if !may_overwrite(std::fs::read_to_string(path).ok().as_deref(), Some(expect), &out) {
        return Err("changed-on-disk".into());
    }
    config::write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// :w in a decrypted tab (#1154): EDIT is (the plaintext the tab opened with, its text now); the
/// locked heading on LINE of TEXT (PATH's live text, last saved as EXPECT) gets the new text.
#[tauri::command(async)]
fn crypt_relock(s: State<App>, path: PathBuf, text: String, line: usize, expect: String, edit: (String, String), pass: Option<String>) -> R<String> {
    s.check(&path)?;
    let given = pass.as_ref().is_some_and(|p| !p.is_empty());
    let p = crypt_pass(&s.crypt, pass, s.cfg().idle_threshold_minutes)?;
    let r = crypt_relock_in(&path, &text, line, &expect, &edit.0, &edit.1, &p).map_err(|e| if given || !e.starts_with("wrong passphrase") { e } else { "passphrase-needed".into() })?;
    crypt_remember(&s.crypt, p);
    Ok(r)
}

/// Like `crypt_rekey_in` but writes the locked heading back as plain text (#1168). No backup: the
/// file held only the ciphertext of this same text.
fn crypt_remove_in(path: &Path, text: &str, line: usize, expect: &str, pass: &str, kw: &org::Kw) -> R<String> {
    let out = crypt::decrypt_in_place(text, line, pass, kw)?;
    let _lock = note_writes();
    if !may_overwrite(std::fs::read_to_string(path).ok().as_deref(), Some(expect), &out) {
        return Err("changed-on-disk".into());
    }
    config::write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Palette "remove the encryption" (#1168): decrypt the locked heading on LINE of TEXT (PATH's live
/// text, last saved as EXPECT) back into the note and drop its `crypt` tag.
#[tauri::command(async)]
fn crypt_remove(s: State<App>, path: PathBuf, text: String, line: usize, expect: String, pass: Option<String>) -> R<String> {
    s.check(&path)?;
    let given = pass.as_ref().is_some_and(|p| !p.is_empty());
    let p = crypt_pass(&s.crypt, pass, s.cfg().idle_threshold_minutes)?;
    let r = crypt_remove_in(&path, &text, line, &expect, &p, &s.kw()).map_err(|e| if given || !e.starts_with("wrong passphrase") { e } else { "passphrase-needed".into() })?;
    crypt_remember(&s.crypt, p);
    Ok(r)
}

/// Space n Q: the plaintext of the locked heading on LINE of TEXT. Takes no path, so it can't
/// write a file. A cached passphrase that doesn't fit asks for one ("passphrase-needed").
#[tauri::command(async)]
fn crypt_unlock(s: State<App>, text: String, line: usize, pass: Option<String>) -> R<String> {
    let given = pass.as_ref().is_some_and(|p| !p.is_empty());
    let p = crypt_pass(&s.crypt, pass, s.cfg().idle_threshold_minutes)?;
    let plain = crypt::unlock(&text, line, &p).map_err(|e| if given || !e.starts_with("wrong passphrase") { e } else { "passphrase-needed".into() })?;
    crypt_remember(&s.crypt, p);
    Ok(plain)
}

/// Copy the live TEXT of note PATH into a new note TITLE beside it (fresh IDs;
/// the original's file properties and `:ID:`s are not copied). Returns (path, id).
#[tauri::command]
fn note_duplicate(s: State<App>, path: PathBuf, text: String, title: String) -> R<(PathBuf, String)> {
    s.check(&path)?;
    in_notes(&s.cfg().notes(), &path)?;
    let title = title.trim();
    if title.is_empty() {
        return Err("title is empty".into());
    }
    let dir = path.parent().ok_or("no folder")?;
    notes::new_note(dir, title, &org::duplicate_body(&text)).map_err(|e| e.to_string())
}

/// Every note's title (`#+title`, else the file name), with or without an ID.
#[tauri::command(async)]
fn note_titles(s: State<App>) -> std::collections::HashMap<PathBuf, String> {
    s.files().iter().map(|f| (f.path.clone(), f.title.clone())).collect()
}

#[tauri::command(async)]
fn notes_nodes(s: State<App>) -> Vec<notes::Node> {
    notes::nodes(&s.files())
}

#[tauri::command(async)]
fn notes_backlinks(s: State<App>, path: PathBuf) -> Vec<notes::Hit> {
    notes::backlinks(&s.files(), &path)
}

/// Notes that may link to a heading of note PATH by `[[file:…::*Title]]` (read-only).
#[tauri::command(async)]
fn retitle_candidates(s: State<App>, path: PathBuf) -> Vec<PathBuf> {
    notes::retitle_candidates(&s.files(), &path)
}

/// TEXT of NOTE with its links to heading OLD of TARGET pointed at NEW (see notes::retitle_links).
/// Pure: the frontend writes the result, so the change is undoable and open tabs stay in sync.
#[tauri::command]
fn retitle_links(text: String, note: PathBuf, target: PathBuf, old: String, new: String) -> Option<(String, usize)> {
    notes::retitle_links(&text, &note, &target, &old, &new)
}

/// Rename note FROM to NAME in its folder and fix the `[[file:]]` links to it (see notes::rename),
/// after a backup. Returns the new path and the notes whose links changed.
#[tauri::command(async)]
fn rename_note(s: State<App>, from: PathBuf, name: String) -> R<(PathBuf, Vec<PathBuf>)> {
    let notes = s.cfg().notes();
    for p in [from.clone(), from.with_file_name(name.trim())] {
        s.check(&p)?;
        in_notes(&notes, &p)?;
    }
    s.backup();
    let _lock = note_writes();
    notes::rename(&s.files(), &from, &name)
}

/// Move note FROM into folder DIR under the notes folder (not a dot folder or the attachments
/// folder), fixing the links to and from it (see notes::move_note), after a backup.
#[tauri::command(async)]
fn move_note(s: State<App>, from: PathBuf, dir: PathBuf) -> R<(PathBuf, Vec<PathBuf>)> {
    let c = s.cfg();
    for p in [&from, &dir] {
        s.check(p)?;
        in_notes(&c.notes(), p)?;
    }
    notes::folder_ok(&c.notes(), &c.attachments_dir, &c.images_dir, &dir)?;
    s.backup();
    let _lock = note_writes();
    notes::move_note(&s.files(), &from, &dir)
}

/// Move the note PATH to `<notes>/.trash/`, keeping its subpath (after a backup). Returns where it went.
#[tauri::command(async)]
fn trash_note(s: State<App>, path: PathBuf) -> R<PathBuf> {
    s.check(&path)?;
    if path.extension().and_then(|e| e.to_str()) != Some("org") {
        return Err(format!("{} isn't a note", path.display()));
    }
    s.backup();
    let _lock = note_writes();
    trash_to(&s.cfg().notes(), &path)
}

/// Merge note FROM into note INTO (see notes::merge_plan); with APPLY, write it after a backup and move
/// FROM to `.trash`, else only report what would change. Returns the plan and where FROM went.
#[tauri::command(async)]
fn merge_note(s: State<App>, from: PathBuf, into: PathBuf, apply: bool) -> R<(notes::Merge, Option<PathBuf>)> {
    let notes = s.cfg().notes();
    for p in [&from, &into] {
        s.check(p)?;
        in_notes(&notes, p)?;
        if p.extension().and_then(|e| e.to_str()) != Some("org") || p.starts_with(notes.join(".trash")) {
            return Err(format!("{} isn't a note", p.display()));
        }
    }
    if apply {
        s.backup();
    }
    let _lock = note_writes();
    let m = notes::merge_plan(&s.files(), &from, &into)?;
    if !apply {
        return Ok((m, None));
    }
    let mut trashed = None;
    notes::merge_apply(&m, || trash_to(&notes, &from).map(|p| trashed = Some(p))).map_err(|e| format!("Nothing merged: {e}"))?;
    Ok((m, trashed))
}

/// The notes in `<notes>/.trash`, newest first, as (path, trashed unix seconds).
#[tauri::command(async)]
fn trashed_notes(s: State<App>) -> Vec<(PathBuf, u64)> {
    trashed_in(&s.cfg().notes())
}

/// Move the trashed note PATH back to where it came from (after a backup). Returns the restored path.
#[tauri::command(async)]
fn restore_note(s: State<App>, path: PathBuf) -> R<PathBuf> {
    s.check(&path)?;
    s.backup();
    let _lock = note_writes();
    restore_to(&s.cfg().notes(), &path)
}

#[tauri::command(async)]
fn notes_graph(s: State<App>, path: PathBuf) -> notes::Graph {
    notes::graph(&s.files(), &path, 2)
}

/// Whether PATH is the inbox, a journal file or trashed: not a note for orphans and tags.
fn not_a_note(c: &Config) -> impl Fn(&Path) -> bool {
    let (notes, daily, inbox) = (c.notes(), c.daily_dir.clone(), c.notes().join(&c.inbox));
    move |p: &Path| p == inbox || is_daily_path(&notes, &daily, p) || p.starts_with(notes.join(".trash"))
}

/// Notes with no links in or out (journal and inbox excluded), most recently changed first, as (path, title).
#[tauri::command(async)]
fn notes_orphans(s: State<App>) -> Vec<(PathBuf, String)> {
    let mut v: Vec<_> = notes::orphans(&s.files(), not_a_note(&s.cfg()))
        .into_iter()
        .map(|f| (f.mtime, f.path.clone(), f.title.clone()))
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.0));
    v.into_iter().map(|(_, p, t)| (p, t)).collect()
}

/// Links that lead nowhere (unknown ID, missing file, heading or CUSTOM_ID), in notes outside journal, inbox and trash.
#[tauri::command(async)]
fn notes_broken_links(s: State<App>) -> Vec<notes::Broken> {
    notes::broken_links(&s.files(), not_a_note(&s.cfg()))
}

/// `[[http(s)://…]]` links in notes outside `.trash`, one per URL, for `Space n W` to check (#1325).
#[tauri::command(async)]
fn notes_web_links(s: State<App>) -> Vec<weblink::WebLink> {
    let trash = s.cfg().notes().join(".trash");
    weblink::web_links(&s.files(), |p| p.starts_with(&trash))
}

/// Headings tagged `:crypt:` whose body isn't locked (#1169), journal and inbox included, `.trash` not.
#[tauri::command(async)]
fn notes_crypt_unlocked(s: State<App>) -> Vec<notes::Hit> {
    crypt::unlocked(&s.files(), &s.cfg().notes().join(".trash"))
}

/// ITEMS (path, title, mtime secs) outside `ROOT/.trash`, newest first, at most LIMIT.
fn recent_by_mtime(items: Vec<(PathBuf, String, u64)>, root: &Path, limit: usize) -> Vec<(PathBuf, String, u64)> {
    let trash = root.join(".trash");
    let mut v: Vec<_> = items.into_iter().filter(|i| !i.0.starts_with(&trash)).collect();
    v.sort_by_key(|i| std::cmp::Reverse(i.2));
    v.truncate(limit);
    v
}

/// Notes (journal and inbox included, `.trash` not) most recently changed first, as (path, title, mtime in epoch seconds).
#[tauri::command(async)]
fn notes_recent(s: State<App>, limit: Option<usize>) -> Vec<(PathBuf, String, u64)> {
    let items = s.files().iter().filter_map(|f| {
        let t = f.mtime?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((f.path.clone(), f.title.clone(), t.as_secs()))
    }).collect();
    recent_by_mtime(items, &s.cfg().notes(), limit.unwrap_or(50))
}

/// ITEMS (path, title, mtime secs) untouched for at least DAYS before NOW, skipping those SKIP accepts or archive files, oldest first, at most LIMIT.
fn stale_by_mtime(items: Vec<(PathBuf, String, u64)>, skip: impl Fn(&Path) -> bool, now: u64, days: u64, limit: usize) -> Vec<(PathBuf, String, u64)> {
    let cutoff = now.saturating_sub(days * 86400);
    let mut v: Vec<_> = items.into_iter().filter(|i| i.2 <= cutoff && !skip(&i.0) && i.0.extension().is_none_or(|e| e != "org_archive")).collect();
    v.sort_by_key(|i| i.2);
    v.truncate(limit);
    v
}

/// Notes (journal, inbox, trash and archives excluded) unchanged for MIN_AGE_DAYS, oldest first, as (path, title, mtime in epoch seconds).
#[tauri::command(async)]
fn notes_stale(s: State<App>, min_age_days: u64, limit: Option<usize>) -> Vec<(PathBuf, String, u64)> {
    let items = s.files().iter().filter_map(|f| {
        let t = f.mtime?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((f.path.clone(), f.title.clone(), t.as_secs()))
    }).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    stale_by_mtime(items, not_a_note(&s.cfg()), now, min_age_days, limit.unwrap_or(usize::MAX))
}

/// The git commits that touched the note at PATH, newest first (Space n V, #768).
#[tauri::command(async)]
fn note_history(s: State<App>, path: PathBuf) -> R<Vec<backup::Rev>> {
    s.check(&path)?;
    backup::file_log(&path)
}

/// The note at PATH as of commit SHA, where it lived at repo-relative OLD (from `note_history`).
#[tauri::command(async)]
fn note_version(s: State<App>, path: PathBuf, sha: String, old: String) -> R<String> {
    s.check(&path)?;
    backup::file_at(&path, &sha, &old)
}

/// What `#+TRANSCLUDE: [[LINK]] PROPS` in note FROM shows (#784); Err says why it can't (missing, outside the notes).
#[tauri::command(async)]
fn transclude_text(s: State<App>, link: String, props: Option<String>, from: PathBuf) -> R<notes::Transclusion> {
    s.check(&from)?;
    notes::transclude(&s.files(), &from, &link, props.as_deref().unwrap_or(""), &|p| s.check(p))
}

/// What `#+INCLUDE: "FILE" PROPS` in note FROM shows (#1618): the file's text, read only from the notes folder.
#[tauri::command(async)]
fn include_text(s: State<App>, file: String, props: Option<String>, from: PathBuf) -> R<notes::Transclusion> {
    s.check(&from)?;
    let (notes, deny) = s.include_roots();
    notes::include_text(&notes::IncludeRoots { notes: &notes, deny: &deny }, &from, &file, props.as_deref().unwrap_or(""))
}

/// Tags used in notes (file and non-task heading tags) as (tag, count), most used first.
#[tauri::command(async)]
fn notes_tags(s: State<App>) -> Vec<(String, usize)> {
    notes::tags(&s.files(), not_a_note(&s.cfg()))
}

/// Notes and headings tagged TAG (any case) as (path, line, title); line 0 is a file tag.
#[tauri::command(async)]
fn notes_tagged(s: State<App>, tag: String) -> Vec<(PathBuf, usize, String)> {
    notes::tagged(&s.files(), &tag, not_a_note(&s.cfg()))
}

/// What renaming a tag changes (or changed): tagged PLACES (headings and `#+FILETAGS` lines) in NOTES,
/// saved VIEWS, notes SKIPPED (unsaved edits), ERRORS (unwritable notes) and the folder of the COPIES.
#[derive(serde::Serialize, Default)]
struct TagRename {
    places: usize,
    notes: usize,
    views: usize,
    skipped: Vec<PathBuf>,
    errors: Vec<String>,
    copies: Option<PathBuf>,
    /// The notes written, as (path under the notes dir, sha256 of the new text): the undo manifest's files.
    #[serde(skip)]
    written: Vec<(PathBuf, String)>,
}

/// `manifest.json` in a tag rename's copies folder (#816): what `tag_rename_undo` needs to put the notes back.
#[derive(serde::Serialize, serde::Deserialize)]
struct RenameManifest {
    /// "tag" (a tag rename; manifests from before #872 have none) or "text" (a text replace, notes_replace).
    #[serde(default = "tag_kind")]
    kind: String,
    old: String,
    new: String,
    files: Vec<(PathBuf, String)>,
}

fn tag_kind() -> String {
    "tag".into()
}

fn sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(text))
}

/// Create a new folder BASE, or BASE-2, BASE-3… if taken (`create_dir` fails on an existing one, so two
/// renames in one second get their own). Returns the folder made.
fn unique_dir(base: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(base.parent().unwrap_or(base))?;
    for i in 1.. {
        let d = if i == 1 { base.to_path_buf() } else { PathBuf::from(format!("{}-{i}", base.display())) };
        match std::fs::create_dir(&d) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            r => return r.map(|_| d),
        }
    }
    unreachable!()
}

/// Each task query with its `tag:OLD` terms renamed to NEW (config::retag_query), None where it has none (#824).
#[tauri::command]
fn retag_queries(queries: Vec<String>, old: String, new: String) -> Vec<Option<String>> {
    queries.iter().map(|q| config::retag_query(q, &old, &new)).collect()
}

/// Rename tag OLD (any case) to NEW in every note's heading tags (tasks too) and `#+FILETAGS`, and in saved
/// views' `tag:` terms (#785); an existing NEW merges. Only counts unless APPLY; the count uses the same
/// rewrite, so it matches what is written. Notes (or config.toml) in SKIP, open with unsaved edits, are left alone and listed.
/// APPLY backs up, writes the views first (a config error stops before any note), then copies each note it
/// changes to a new `<notes>/.trash/tag-rename-<time>/` before writing it, with a `manifest.json` for the undo.
#[tauri::command(async)]
fn tag_rename(app: AppHandle, s: State<App>, old: String, new: String, skip: Vec<PathBuf>, apply: bool) -> R<TagRename> {
    let (old, new) = (old.trim().trim_matches(':'), new.trim().trim_matches(':'));
    if !notes::tag_ok(new) {
        return Err(format!("“{new}” isn't a tag: use letters, digits, _ @ # or %"));
    }
    if old.is_empty() || old == new {
        return Err("That's already its name.".into());
    }
    let notes_dir = s.cfg().notes();
    let (views, n) = config::retag_views(&std::fs::read_to_string(&s.cfg_path).map_err(|e| e.to_string())?, old, new)?;
    let mut r = TagRename { views: n, ..Default::default() };
    if n > 0 && skip.contains(&s.cfg_path) {
        (r.views, r.skipped) = (0, vec![s.cfg_path.clone()]); // config.toml open with unsaved edits
    }
    if apply {
        s.backup();
        if r.views > 0 {
            config::write_atomic(&s.cfg_path, views).map_err(|e| e.to_string())?;
            reload_config(app, s.clone())?;
        }
    }
    // Only the apply writes, so only it holds the lock that autosaves wait on (#821).
    let _lock = apply.then(note_writes);
    let copies = match apply {
        true => Some(unique_dir(&notes_dir.join(".trash").join(chrono::Local::now().format("tag-rename-%Y%m%d-%H%M%S").to_string())).map_err(|e| e.to_string())?),
        false => None,
    };
    retag_files(&s.files(), &notes_dir, old, new, &skip, copies.as_deref(), &mut r);
    if let Some(copies) = copies {
        let m = RenameManifest { kind: tag_kind(), old: old.into(), new: new.into(), files: std::mem::take(&mut r.written) };
        write_manifest(&copies, m, &mut r.errors);
    }
    Ok(r)
}

/// After the apply: COPIES gets the undo manifest M, or is removed if no note was written.
fn write_manifest(copies: &Path, m: RenameManifest, errors: &mut Vec<String>) {
    if m.files.is_empty() {
        let _ = std::fs::remove_dir_all(copies);
        return;
    }
    let res = serde_json::to_string_pretty(&m).map_err(std::io::Error::other).and_then(|j| std::fs::write(copies.join("manifest.json"), j));
    if let Err(e) = res {
        errors.push(format!("undo record: {e}"));
    }
}

/// Copy note PATH to COPIES (at its place under NOTES_DIR), then write OUT to it. Returns its undo manifest
/// entry: (path under NOTES_DIR, sha256 of OUT).
fn copy_then_write(notes_dir: &Path, copies: &Path, path: &Path, out: String) -> std::io::Result<(PathBuf, String)> {
    let hash = sha256(&out);
    let rel = path.strip_prefix(notes_dir).map_err(std::io::Error::other)?;
    let dst = copies.join(rel);
    std::fs::create_dir_all(dst.parent().unwrap_or(copies))?;
    std::fs::copy(path, &dst)?;
    config::write_atomic(path, out)?;
    Ok((rel.to_path_buf(), hash))
}

/// tag_rename's per-note pass over FILES: counts, and with COPIES (the apply) copies each changed note there
/// and writes it. A note whose cached text lacks OLD (any case) isn't read from disk; the rest are re-read.
fn retag_files(files: &[Arc<org::OrgFile>], notes_dir: &Path, old: &str, new: &str, skip: &[PathBuf], copies: Option<&Path>, r: &mut TagRename) {
    let old_lc = old.to_lowercase();
    for f in files.iter().filter(|f| f.text.to_lowercase().contains(&old_lc)) {
        let Ok(text) = std::fs::read_to_string(&f.path) else { continue };
        let (out, places) = notes::retag(&text, old, new);
        if places == 0 {
            continue;
        }
        if skip.contains(&f.path) {
            r.skipped.push(f.path.clone());
            continue;
        }
        if let Some(copies) = copies {
            match copy_then_write(notes_dir, copies, &f.path, out) {
                Ok(w) => r.written.push(w),
                Err(e) => {
                    r.errors.push(format!("{}: {e}", f.path.display()));
                    continue;
                }
            }
            r.copies = Some(copies.to_path_buf());
        }
        (r.places, r.notes) = (r.places + places, r.notes + 1);
    }
}

/// A tag rename (or text replace: KIND "text") that can be undone: its copies FOLDER, OLD and NEW tag (or
/// text), how many NOTES, and when (unix seconds).
#[derive(serde::Serialize)]
struct RenameUndo {
    folder: PathBuf,
    kind: String,
    old: String,
    new: String,
    notes: usize,
    secs: u64,
}

/// The tag renames in `ROOT/.trash` with a manifest not yet undone, newest first.
fn rename_undos(root: &Path) -> Vec<RenameUndo> {
    let mut v: Vec<RenameUndo> = std::fs::read_dir(root.join(".trash")).into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("tag-rename-")))
        .filter_map(|e| {
            let p = e.path().join("manifest.json");
            let m: RenameManifest = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
            let secs = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            Some(RenameUndo { folder: e.path(), kind: m.kind, old: m.old, new: m.new, notes: m.files.len(), secs })
        })
        .collect();
    v.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| b.folder.cmp(&a.folder)));
    v
}

/// What undoing a tag rename did: notes RESTORED, CONFLICTS (edited since, gone, or open with unsaved edits:
/// left alone), ERRORS, and the folder (UNDO) that got the renamed versions it replaced.
#[derive(serde::Serialize, Default)]
struct RenameUndone {
    restored: Vec<PathBuf>,
    conflicts: Vec<PathBuf>,
    errors: Vec<String>,
    undo: Option<PathBuf>,
}

/// Put back the notes the tag rename in FOLDER (`ROOT/.trash/tag-rename-*`) changed, if each is still exactly
/// what it wrote (manifest hash); each is first copied to a new `ROOT/.trash/tag-rename-undo-<time>/`.
/// Then marks the manifest undone (`manifest.undone.json`), unless an error left something to retry.
fn undo_retag(root: &Path, folder: &Path, skip: &[PathBuf]) -> R<RenameUndone> {
    let name = folder.strip_prefix(root.join(".trash")).ok().filter(|r| r.components().count() == 1).and_then(|r| r.to_str());
    if !name.is_some_and(|n| n.starts_with("tag-rename-") && !n.starts_with("tag-rename-undo-")) {
        return Err(format!("{} isn't a tag rename in .trash", folder.display()));
    }
    let manifest = folder.join("manifest.json");
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let m: RenameManifest = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let mut r = RenameUndone::default();
    for (rel, hash) in m.files {
        let note = root.join(&rel);
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            r.errors.push(format!("{}: not a note path", rel.display()));
            continue;
        }
        if skip.contains(&note) || std::fs::read_to_string(&note).map_or(true, |t| sha256(&t) != hash) {
            r.conflicts.push(note);
            continue;
        }
        let res = (|| -> std::io::Result<()> {
            let original = std::fs::read_to_string(folder.join(&rel))?;
            let undo = match &r.undo {
                Some(d) => d.clone(),
                None => {
                    let base = root.join(".trash").join(chrono::Local::now().format("tag-rename-undo-%Y%m%d-%H%M%S").to_string());
                    r.undo.insert(unique_dir(&base)?).clone()
                }
            };
            let dst = undo.join(&rel);
            std::fs::create_dir_all(dst.parent().unwrap_or(&undo))?;
            std::fs::copy(&note, &dst)?;
            config::write_atomic(&note, original)
        })();
        match res {
            Ok(()) => r.restored.push(note),
            Err(e) => r.errors.push(format!("{}: {e}", note.display())),
        }
    }
    if r.errors.is_empty() {
        std::fs::rename(&manifest, folder.join("manifest.undone.json")).map_err(|e| e.to_string())?;
    }
    Ok(r)
}

/// The tag renames that can be undone, newest first (#816).
#[tauri::command(async)]
fn tag_renames(s: State<App>) -> Vec<RenameUndo> {
    rename_undos(&s.cfg().notes())
}

/// Undo the tag rename whose copies are in FOLDER (after a backup); notes in SKIP (unsaved edits) are left alone.
#[tauri::command(async)]
fn tag_rename_undo(s: State<App>, folder: PathBuf, skip: Vec<PathBuf>) -> R<RenameUndone> {
    s.check(&folder)?;
    s.backup();
    let _lock = note_writes();
    undo_retag(&s.cfg().notes(), &folder, &skip)
}

/// Open top-level inbox entries: level-1 headlines that aren't done, archived or someday (plain notes count).
fn open_entries<'a>(f: &'a org::OrgFile, kw: &'a org::Kw) -> impl Iterator<Item = &'a org::Headline> {
    f.headlines.iter().filter(|h| h.level == 1 && !h.archived() && !h.someday() && !h.keyword.as_deref().is_some_and(|k| kw.is_done(k)))
}

/// Entries waiting in the inbox (for the nav badge). Reads the file directly, so an absolute inbox path outside the notes dir counts too.
#[tauri::command(async)]
fn inbox_count(s: State<App>) -> usize {
    let c = s.cfg();
    let path = c.notes().join(&c.inbox);
    std::fs::read_to_string(&path).map_or(0, |t| open_entries(&org::parse(&path, &t, &s.kw()), &s.kw()).count())
}

#[derive(serde::Serialize)]
struct InboxEntry {
    title: String,
    line: usize,
    keyword: Option<String>,
    tags: Vec<String>,
}

/// The open entries of inbox TEXT in file order (oldest first), with the badge's filter, for Inbox: process (#1137).
#[tauri::command]
fn inbox_entries(s: State<App>, text: String) -> Vec<InboxEntry> {
    let kw = s.kw();
    open_entries(&org::parse(Path::new("inbox.org"), &text, &kw), &kw).map(|h| InboxEntry { title: h.title.clone(), line: h.line, keyword: h.keyword.clone(), tags: h.tags.clone() }).collect()
}

#[tauri::command(async)]
fn notes_unlinked(s: State<App>, path: PathBuf) -> Vec<notes::Mention> {
    notes::unlinked(&s.files(), &path)
}

#[tauri::command]
fn notes_ensure_id(text: String) -> (String, String) {
    notes::ensure_id(&text)
}

/// Heading at LINE with an `:ID:` ensured: (new text, id, title).
#[tauri::command]
fn notes_heading_id(s: State<App>, text: String, line: usize) -> (String, String, String) {
    org::ensure_heading_id(&text, line, &s.kw())
}

/// `:BLOCKER:` entries of the heading at LINE of TEXT (PATH's buffer, which stands in for the indexed copy), with their tasks looked up.
#[tauri::command(async)]
fn org_blockers(s: State<App>, path: PathBuf, text: String, line: usize) -> Vec<org::Dep> {
    let mut files = s.files();
    files.retain(|f| f.path != path);
    files.insert(0, Arc::new(org::parse(&path, &text, &s.kw())));
    org::heading_blockers(&text, line, &files)
}

/// The open task blocking the heading at LINE of TEXT (PATH's unsaved buffer), if any.
#[tauri::command(async)]
fn org_blocked_at(s: State<App>, path: PathBuf, text: String, line: usize) -> Option<org::Blocker> {
    let kw = s.kw();
    let mut files = s.files();
    files.retain(|f| f.path != path);
    files.insert(0, Arc::new(org::parse(&path, &text, &kw)));
    org::blocked_at(&text, line, &files, &kw, &path)
}

/// A text replace across notes (#872): the preview's HITS as (note, line, old text, new text), at most its
/// limit, with LINES and NOTES counting all of them (#902); the apply's LINES and NOTES written, accepted hits STALE (`path:line` changed since the preview), notes SKIPPED
/// (unsaved edits), ERRORS and the folder of the COPIES.
#[derive(serde::Serialize, Default)]
struct TextReplace {
    hits: Vec<(PathBuf, usize, String, String)>,
    lines: usize,
    notes: usize,
    stale: Vec<String>,
    skipped: Vec<PathBuf>,
    errors: Vec<String>,
    copies: Option<PathBuf>,
    #[serde(skip)]
    written: Vec<(PathBuf, String)>,
}

/// One accepted hit of a text replace: (note, line, the line's text in the preview).
type Accept = (PathBuf, usize, String);

/// What a text replace writes: the accepted HITS, or `"all"` lines that match on disk (#902).
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Apply {
    Hits(Vec<Accept>),
    All(AllLines),
}

#[derive(serde::Deserialize)]
enum AllLines {
    #[serde(rename = "all")]
    All,
}

/// How notes_replace matches: CASE-sensitive, whole WORDs only, LINKS = also in link targets and `:ID:` lines.
#[derive(serde::Deserialize)]
struct ReplaceOpts {
    case: bool,
    word: bool,
    links: bool,
}

/// What a text replace swaps: matches of RE for REPL (see `notes::replace_hits` for LINKS).
struct Rep<'a> {
    re: &'a regex::Regex,
    repl: &'a str,
    links: bool,
}

/// Replace literal FIND (matched per OPTS) with REPLACE in every note: without ACCEPT, a preview of the
/// lines it changes (the first LIMIT listed); with ACCEPT hits, writes those, each only if its line on disk
/// still reads the same; with ACCEPT `"all"`, writes every line that matches on disk (#902).
/// Notes in SKIP (unsaved edits) are left alone and listed. The apply backs up and copies each changed note
/// to a new `<notes>/.trash/tag-rename-<time>/` with an undo manifest of kind "text" (undone like a tag rename).
#[tauri::command(async)]
fn notes_replace(s: State<App>, find: String, replace: String, opts: ReplaceOpts, skip: Vec<PathBuf>, accept: Option<Apply>, limit: Option<usize>) -> R<TextReplace> {
    if find.is_empty() || find.contains('\n') {
        return Err("Type the text to replace (one line).".into());
    }
    let (re, notes_dir) = (notes::literal(&find, opts.case, opts.word), s.cfg().notes());
    let rep = Rep { re: &re, repl: &replace, links: opts.links };
    let Some(accept) = accept else { return Ok(replace_preview(&s.files(), &rep, &skip, limit.unwrap_or(usize::MAX))) };
    s.backup();
    let _lock = note_writes();
    let copies = unique_dir(&notes_dir.join(".trash").join(chrono::Local::now().format("tag-rename-%Y%m%d-%H%M%S").to_string())).map_err(|e| e.to_string())?;
    let mut r = replace_files(&s.files(), &notes_dir, &rep, &skip, if let Apply::Hits(h) = &accept { Some(h) } else { None }, &copies);
    let m = RenameManifest { kind: "text".into(), old: find, new: replace, files: std::mem::take(&mut r.written) };
    write_manifest(&copies, m, &mut r.errors);
    Ok(r)
}

/// notes_replace's preview over FILES, each re-read from disk: the first LIMIT hits, LINES and NOTES all of them.
fn replace_preview(files: &[Arc<org::OrgFile>], rep: &Rep, skip: &[PathBuf], limit: usize) -> TextReplace {
    let mut r = TextReplace::default();
    for f in files.iter().filter(|f| rep.re.is_match(&f.text)) {
        let Ok(text) = std::fs::read_to_string(&f.path) else { continue };
        let hits = notes::replace_hits(&text, rep.re, rep.repl, rep.links);
        if !hits.is_empty() && skip.contains(&f.path) {
            r.skipped.push(f.path.clone());
            continue;
        }
        (r.lines, r.notes) = (r.lines + hits.len(), r.notes + usize::from(!hits.is_empty()));
        let room = limit.saturating_sub(r.hits.len());
        r.hits.extend(hits.into_iter().take(room).map(|(i, o, n)| (f.path.clone(), i, o, n)));
    }
    r
}

/// notes_replace's apply over FILES: writes the ACCEPT hits per note, or without ACCEPT every changed line in
/// the notes the preview looks at (re-read from disk), copying each changed note to COPIES first. Accepted
/// notes no longer among FILES are reported stale.
fn replace_files(files: &[Arc<org::OrgFile>], notes_dir: &Path, rep: &Rep, skip: &[PathBuf], accept: Option<&[Accept]>, copies: &Path) -> TextReplace {
    let mut r = TextReplace::default();
    let mut by: std::collections::BTreeMap<&Path, std::collections::HashMap<usize, &str>> = Default::default();
    for (p, i, old) in accept.unwrap_or_default() {
        by.entry(p.as_path()).or_default().insert(*i, old.as_str());
    }
    for f in files {
        let lines = match accept {
            Some(_) => match by.remove(f.path.as_path()) {
                Some(l) => Some(l),
                None => continue,
            },
            None if rep.re.is_match(&f.text) => None,
            None => continue,
        };
        // Like the preview, "all" lists a note in SKIP only when it has hits on disk.
        if skip.contains(&f.path) {
            let hit = || std::fs::read_to_string(&f.path).is_ok_and(|t| !notes::replace_hits(&t, rep.re, rep.repl, rep.links).is_empty());
            if lines.is_some() || hit() {
                r.skipped.push(f.path.clone());
            }
            continue;
        }
        let res = std::fs::read_to_string(&f.path).and_then(|text| {
            let (out, n, stale) = notes::replace_lines(&text, rep.re, rep.repl, lines.as_ref(), rep.links);
            r.stale.extend(stale.iter().map(|i| format!("{}:{}", f.path.display(), i + 1)));
            if n == 0 {
                return Ok(None);
            }
            copy_then_write(notes_dir, copies, &f.path, out).map(|w| Some((n, w)))
        });
        match res {
            Ok(Some((n, w))) => {
                r.written.push(w);
                (r.lines, r.notes, r.copies) = (r.lines + n, r.notes + 1, Some(copies.to_path_buf()));
            }
            Ok(None) => {}
            Err(e) => r.errors.push(format!("{}: {e}", f.path.display())),
        }
    }
    r.stale.extend(by.keys().map(|p| format!("{}: gone", p.display())));
    r
}

#[tauri::command(async)]
fn notes_search(s: State<App>, query: String) -> Result<Vec<notes::Hit>, String> {
    notes::search(&s.files(), &s.cfg().notes(), &query, 300)
}

/// Lines of the buffer TEXT matching QUERY, with heading paths (`Space s o`).
#[tauri::command(async)]
fn notes_occur(s: State<App>, text: String, query: String) -> Result<Vec<notes::Occur>, String> {
    notes::occur(&org::parse(Path::new("occur.org"), &text, &s.kw()), &query)
}

// ---------------------------------------------------------------- timeclock

#[tauri::command]
fn tc_status(s: State<App>) -> Value {
    status_json(&s.profile(), s.tc().status(), backup::last_failure())
}

type Status = (Option<(NaiveDateTime, String, String)>, Option<String>, f64);

/// The sidebar clock: PROFILE, Tc::status and the last backup failure.
fn status_json(profile: &str, (cur, on_break, today): Status, backup_error: Option<String>) -> Value {
    json!({
        "profile": profile,
        "project": cur.as_ref().map(|c| &c.1), "since": cur.as_ref().map(|c| c.0), "task": cur.as_ref().map(|c| &c.2),
        "on_break": on_break, "today": format_hm(today), "backup_error": backup_error,
    })
}

/// When to leave today (see timeclock::leave_time), for the open clock and today's hours.
fn leave_time(tc: &Tc, running: bool, on_break: bool, today_h: f64) -> String {
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    timeclock::leave_time(timeclock::now(), today_h, &tc.cal, &leave, running, on_break)
}

/// Whether the clock runs and today's hours are worked (timeclock::day_done), for the reminder thread.
pub(crate) fn day_done_now(s: &App) -> bool {
    let tc = s.tc();
    let (cur, on_break, today_h) = tc.status();
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    timeclock::day_done(timeclock::now(), today_h, &tc.cal, &leave, cur.is_some(), on_break.is_some())
}

#[tauri::command]
fn tc_leave_time(s: State<App>) -> String {
    let tc = s.tc();
    let (cur, on_break, today_h) = tc.status();
    leave_time(&tc, cur.is_some(), on_break.is_some(), today_h)
}

/// Everything the time dashboard shows, for the current week (from config `week_start`).
#[tauri::command]
fn tc_dashboard(s: State<App>) -> Value {
    let tc = s.tc();
    let (cur, on_break, today_hours) = tc.status();
    let leave_time = leave_time(&tc, cur.is_some(), on_break.is_some(), today_hours);
    dashboard(DashIn {
        today: today(), today_hours, sessions: tc.sessions(), projects: tc.projects(), leave: tc.leave(), cal: tc.cal.clone(),
        status: (cur, on_break), profile: s.profile(), profiles: s.cfg().profiles, leave_time, backup_error: backup::last_failure(), week_start: s.cfg().week_start(),
    })
}

/// Each of DATES' expected hours after leave, as the Time view shows them (`dashboard`'s `expected`);
/// 0 on days off. WORKED is what the day's log holds (0 if nothing).
fn expected_after_leave(dates: &[NaiveDate], cal: &timeclock::Calendar, leave: &[timeclock::Leave], worked: impl Fn(NaiveDate) -> f64) -> Vec<f64> {
    dates.iter().map(|&d| { let e = timeclock::expected_hours(d, cal); e - timeclock::leave_credit(leave, d, e, worked(d)) }).collect()
}

/// Hours worked per project ("Other" for none) over FROM..=TO, most first, their total and the hours expected (less leave),
/// for the monthly review (#1220). TODAY's worked hours are TODAY_H (the running clock included), as in `dashboard`.
fn project_hours(sessions: &[timeclock::Session], cal: &timeclock::Calendar, leave: &[timeclock::Leave], (from, to): (NaiveDate, NaiveDate), (today, today_h): (NaiveDate, f64)) -> Value {
    let merged = timeclock::prepare_report_sessions(sessions);
    let mut by: std::collections::BTreeMap<&str, f64> = Default::default();
    merged.iter().filter(|x| (from..=to).contains(&x.date)).for_each(|x| *by.entry(if x.project.is_empty() { "Other" } else { &x.project }).or_default() += x.hours);
    let mut projects: Vec<_> = by.into_iter().collect();
    projects.sort_by(|a, b| b.1.total_cmp(&a.1));
    let dates: Vec<NaiveDate> = from.iter_days().take_while(|d| *d <= to).collect();
    let worked = |d: NaiveDate| if d == today { today_h } else { sessions.iter().filter(|x| x.date == d).map(|x| x.hours).sum() };
    json!({
        "projects": projects.iter().map(|(p, w)| json!({ "project": p, "worked": w })).collect::<Vec<_>>(),
        "total": projects.iter().map(|x| x.1).sum::<f64>(),
        "expected": expected_after_leave(&dates, cal, leave, worked).iter().sum::<f64>(),
    })
}

/// `project_hours` of the active profile over FROM..=TO (`YYYY-MM-DD`).
#[tauri::command]
fn tc_project_hours(s: State<App>, from: String, to: String) -> R<Value> {
    let tc = s.tc();
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    Ok(project_hours(&tc.sessions(), &tc.cal, &leave, (date(&from)?, date(&to)?), (today(), tc.status().2)))
}

/// Expected hours (less leave) of the active profile for each `YYYY-MM-DD` in DATES, for the agenda's planned-vs-expected.
#[tauri::command]
fn expected_hours_for(s: State<App>, dates: Vec<String>) -> Vec<f64> {
    let tc = s.tc();
    let (sessions, leave, t) = (tc.sessions(), tc.leave().into_iter().map(|x| x.1).collect::<Vec<_>>(), today());
    let ds: Vec<NaiveDate> = dates.iter().map(|d| d.parse().unwrap_or(t)).collect();
    let today_h = tc.status().2;
    expected_after_leave(&ds, &tc.cal, &leave, |d| if d == t { today_h } else { sessions.iter().filter(|x| x.date == d).map(|x| x.hours).sum() })
}

/// Journal metrics (config `metrics`, from the daily files' top drawers) over the last DAYS days,
/// today included, with each day's hours clocked and expected (#721). Days with neither a journal
/// file nor clocked time are left out.
#[tauri::command(async)]
fn metric_trend(s: State<App>, days: u32) -> org::MetricTrend {
    let (c, tc, to) = (s.cfg(), s.tc(), today());
    let from = to - Duration::days(i64::from(days.clamp(1, 3660)) - 1);
    let in_range = |d: &NaiveDate| (from..=to).contains(d);
    let mut props: std::collections::BTreeMap<NaiveDate, Vec<(String, String)>> = Default::default();
    for f in s.files().iter().filter(|f| is_daily_path(&c.notes(), &c.daily_dir, &f.path)) {
        let day = f.path.file_stem().and_then(|n| n.to_str()?.get(..10)?.parse::<NaiveDate>().ok());
        if let Some(d) = day.filter(in_range) {
            props.entry(d).or_default().extend(org::file_props(&f.text));
        }
    }
    let mut hours: std::collections::HashMap<NaiveDate, f64> = Default::default();
    for x in tc.sessions().into_iter().filter(|x| in_range(&x.date)) {
        *hours.entry(x.date).or_default() += x.hours;
        props.entry(x.date).or_default();
    }
    let dates: Vec<NaiveDate> = props.keys().copied().collect();
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    let worked = |d: NaiveDate| hours.get(&d).copied().unwrap_or(0.0);
    let expected = expected_after_leave(&dates, &tc.cal, &leave, worked);
    let ds: Vec<org::MetricDay> = props.into_iter().zip(expected).map(|((date, props), expected)| org::MetricDay { date, props, hours: worked(date), expected }).collect();
    org::metric_trend(&ds, &c.metrics)
}

/// What `dashboard` is built from, gathered by `tc_dashboard`.
struct DashIn {
    today: NaiveDate,
    today_hours: f64,
    sessions: Vec<timeclock::Session>,
    projects: timeclock::Projects,
    leave: Vec<(usize, timeclock::Leave)>,
    cal: timeclock::Calendar,
    status: (Option<(NaiveDateTime, String, String)>, Option<String>),
    profile: String,
    profiles: Vec<String>,
    leave_time: String,
    backup_error: Option<String>,
    week_start: chrono::Weekday,
}

fn dashboard(inp: DashIn) -> Value {
    let DashIn { today: t, today_hours: today_h, sessions, projects, leave, cal, status: (cur, on_break), week_start, .. } = &inp;
    let (t, today_h) = (*t, *today_h);
    let leave_only: Vec<_> = leave.iter().map(|x| x.1.clone()).collect();
    let first = week_start_of(t, *week_start);
    let last = first + Duration::days(6);
    let in_week = |d: NaiveDate| first <= d && d <= last;
    let week: Vec<Value> = (0..7)
        .map(|i| {
            let d = first + Duration::days(i);
            let h: f64 = if d == t { today_h } else { sessions.iter().filter(|x| x.date == d).map(|x| x.hours).sum() };
            let e = timeclock::expected_hours(d, cal);
            let off = timeclock::leave_on(&leave_only, d, e, h);
            let kinds: Vec<&str> = off.iter().map(|x| x.0.kind.as_str()).collect();
            json!({ "date": d, "hours": h, "expected": e - timeclock::leave_credit(&leave_only, d, e, h), "leave": kinds.join(", "), "leave_hours": off.iter().map(|x| x.1).sum::<f64>() })
        })
        .collect();
    let merged = timeclock::prepare_report_sessions(sessions);
    let rounded = timeclock::apply_carry(&merged, projects).0;
    let mut by: std::collections::BTreeMap<String, (f64, f64)> = Default::default();
    merged.iter().filter(|x| in_week(x.date)).for_each(|x| by.entry(x.project.clone()).or_default().0 += x.hours);
    rounded.iter().filter(|x| in_week(x.date)).for_each(|x| by.entry(x.project.clone()).or_default().1 += x.hours);
    // Hours this calendar month; projects worked only earlier this month are listed too, with 0 this week.
    let in_month = |d: NaiveDate| d.year() == t.year() && d.month() == t.month();
    merged.iter().filter(|x| in_month(x.date)).for_each(|x| {
        by.entry(x.project.clone()).or_default();
    });
    let month = |p: &str| merged.iter().filter(|x| x.project == p && in_month(x.date)).map(|x| x.hours).sum::<f64>();
    // Billable hours this month at the project's rate (#801), null without one.
    let earned = |p: &str| projects.get(p).and_then(|x| x.rate()).map(|r| timeclock::earned(rounded.iter().filter(|x| x.project == p && in_month(x.date)).map(|x| x.hours).sum(), r));
    let mut per_project: Vec<Value> = by
        .into_iter()
        .map(|(p, (w, b))| json!({ "project": if p.is_empty() { "Other".to_string() } else { p.clone() }, "code": timeclock::export_code(&p, projects), "worked": w, "billable": b, "month": month(&p),
            "budget_hours": projects.get(&p).and_then(|x| x.budget_hours), "budget_period": projects.get(&p).map_or("month", |x| x.budget_period.as_str()),
            "rate": projects.get(&p).and_then(|x| x.rate()), "currency": projects.get(&p).map_or("", |x| x.currency.trim()), "earned": earned(&p) }))
        .collect();
    per_project.sort_by(|a, b| b["worked"].as_f64().unwrap_or(0.0).total_cmp(&a["worked"].as_f64().unwrap_or(0.0)));
    let (flex_total, flex_week, _) = timeclock::flex(sessions, projects, &leave_only, cal, Some((first, t)));
    json!({
        "profile": inp.profile, "profiles": inp.profiles,
        "project": cur.as_ref().map(|c| &c.1), "since": cur.as_ref().map(|c| c.0), "task": cur.as_ref().map(|c| &c.2), "on_break": on_break,
        "today_hours": today_h, "today": sessions.iter().filter(|x| x.date == t).collect::<Vec<_>>(),
        "week": week, "leave": leave, "projects": per_project, "flex_total": flex_total, "flex_week": flex_week, "backup_error": inp.backup_error,
        "leave_time": inp.leave_time,
    })
}

/// Log time off (vacation, sick, …) FROM..=TO.
#[tauri::command(async)]
fn tc_leave_add(s: State<App>, leave: timeclock::Leave) -> R<()> {
    s.tc().locked(|tc| tc.add_leave(leave))?;
    s.backup();
    Ok(())
}

#[tauri::command(async)]
fn tc_leave_remove(s: State<App>, line: usize) -> R<()> {
    s.tc().locked(|tc| tc.remove_leave(line))?;
    s.backup();
    Ok(())
}

/// Export codes of every kind of time off: saved ones, kinds in leave.jsonl and the defaults.
#[tauri::command]
fn tc_leave_codes(s: State<App>) -> R<timeclock::LeaveCodes> {
    let tc = s.tc();
    let mut c = tc.leave_codes()?;
    for k in ["vacation", "sick", "other"].map(String::from).into_iter().chain(tc.leave().into_iter().map(|x| x.1.kind)) {
        c.entry(k).or_default();
    }
    Ok(c)
}

#[tauri::command]
fn tc_save_leave_code(s: State<App>, kind: String, code: String) -> R<()> {
    s.tc().locked(|tc| tc.save_leave_code(&kind, &code))
}

#[tauri::command]
fn tc_projects(s: State<App>) -> R<timeclock::Projects> {
    s.tc().load_projects()
}

/// Write PROJECT's invoice for the month containing DATE_INPUT (empty: this month) into `<notes>/invoices/<project>-<YYYY-MM>.org`
/// (#832); a re-run replaces only its `#+NAME: invoice` table. Returns the note's path.
#[tauri::command(async)]
fn tc_invoice(s: State<App>, project: String, date_input: Option<String>) -> R<PathBuf> {
    let (from, to) = month_range(date_input.as_deref().filter(|d| !d.trim().is_empty()).map(date).transpose()?, today());
    let tc = s.tc();
    let block = timeclock::invoice_table(&tc.sessions(), &tc.load_projects()?, &project, from, to)?;
    let path = s.cfg().notes().join(timeclock::invoice_file(&project, from));
    s.check(&path)?;
    let _lock = note_writes();
    let text = read_or_empty(&path)?;
    let text = if text.is_empty() { format!("#+TITLE: Invoice {project} {}\n\n", from.format("%Y-%m")) } else { text };
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    config::write_atomic(&path, timeclock::put_invoice(&text, &block)).map_err(|e| e.to_string())?;
    Ok(path)
}

#[tauri::command]
fn tc_save_project(s: State<App>, name: String, project: Project) -> R<()> {
    if project.rate.is_some_and(|r| !(r.is_finite() && r >= 0.0)) {
        return Err("The hourly rate must be a positive number".into());
    }
    s.tc().locked(|tc| {
        let mut p = tc.load_projects()?;
        p.insert(name, project);
        tc.save_projects(&p)
    })
}

#[tauri::command]
fn tc_suggestions(s: State<App>, project: Option<String>) -> Vec<String> {
    timeclock::task_suggestions(&s.tc().sessions(), project.as_deref(), today())
}

#[tauri::command(async)]
fn tc_in(s: State<App>, project: String, task: String, export_code: Option<String>) -> R<String> {
    let switched = s.tc().locked(|tc| tc.clock_in(&project, &task, export_code.as_deref()))?;
    if switched {
        s.backup();
    }
    Ok(if project.trim().is_empty() { "⏱ Clocked in".into() } else { format!("⏱ Clocked in on: {project}") })
}

#[tauri::command(async)]
fn tc_out(s: State<App>, note: String) -> R<String> {
    if !s.tc().locked(|tc| tc.clock_out(&note))? {
        return Ok("Not clocked in.".into());
    }
    s.backup();
    Ok(if note.trim().is_empty() { "⏱ Clocked out.".into() } else { format!("⏱ Clocked out. Task: {note}") })
}

/// Idle prompt: clock out at SINCE, and back in at BACK unless stopping.
#[tauri::command(async)]
fn tc_idle(s: State<App>, since: NaiveDateTime, back: Option<NaiveDateTime>, note: String) -> R<String> {
    if !s.tc().locked(|tc| tc.discard_idle(since, back, &note))? {
        return Ok("Not clocked in.".into());
    }
    s.backup();
    Ok(if back.is_some() { "⏱ Idle time discarded.".into() } else { "⏱ Idle time discarded and clocked out.".into() })
}

/// Clock out at AT, earlier than now (forgot to stop).
#[tauri::command(async)]
fn tc_out_at(s: State<App>, at: NaiveDateTime, note: String) -> R<String> {
    if !s.tc().locked(|tc| tc.clock_out_earlier(at, &note))? {
        return Ok("Not clocked in.".into());
    }
    s.backup();
    Ok(format!("⏱ Clocked out at {}.", at.format("%H:%M")))
}

#[tauri::command]
fn tc_break(s: State<App>) -> R<String> {
    Ok(match s.tc().locked(|tc| tc.take_break())? {
        Some(p) => format!("☕ Clock paused! Project '{p}' saved."),
        None => "You are not clocked in right now!".into(),
    })
}

#[tauri::command]
fn tc_resume(s: State<App>) -> R<String> {
    Ok(match s.tc().locked(|tc| tc.resume())? {
        Some(p) => format!("▶ Clock is ticking again on: {p}"),
        None => "No valid break found to resume from.".into(),
    })
}

/// Clock in on the last stopped session's project and task (org-clock-in-last).
#[tauri::command]
fn tc_in_last(s: State<App>) -> R<String> {
    Ok(match s.tc().locked(|tc| tc.clock_in_last())? {
        Some((p, t)) => format!("⏱ Clocked in on: {}{}", if p.is_empty() { "no project" } else { &p }, if t.is_empty() { String::new() } else { format!(" / {t}") }),
        None => "Nothing to resume.".into(),
    })
}

#[tauri::command]
fn tc_adjust(s: State<App>, minutes: i64) -> R<String> {
    Ok(if s.tc().locked(|tc| tc.adjust_start(minutes))? { format!("⏪ Start time moved back by {minutes} minutes.") } else { "⚠ You must be clocked in to adjust the start time!".into() })
}

/// Clocked seconds per date for the activity calendar (#916): YEAR and the one before it (for streaks over
/// New Year), from one parse of the log.
#[tauri::command(async)]
fn tc_activity(s: State<App>, year: i32) -> R<std::collections::BTreeMap<NaiveDate, i64>> {
    let (from, to) = (NaiveDate::from_ymd_opt(year - 1, 1, 1), NaiveDate::from_ymd_opt(year, 12, 31));
    let (Some(from), Some(to)) = (from, to) else { return Err(format!("bad year: {year}")) };
    Ok(timeclock::daily(&timeclock::project_spans(&s.tc().events(), timeclock::now()), from, to))
}

type DayCounts = std::collections::BTreeMap<NaiveDate, u32>;

/// Per-day counts for the activity calendar's other measures (#919), each FROM..=TO.
#[derive(serde::Serialize, Default, Debug)]
struct ActivityCounts { closed: DayCounts, notes: DayCounts, habits: DayCounts }

/// Tally FILES (any under `.trash` skipped): CLOSED stamps, notes by last-modified date (MTIME; mtime only
/// knows the last touch) and habit completions (once per habit per day).
fn activity_tally(files: &[Arc<org::OrgFile>], mtime: impl Fn(&org::OrgFile) -> Option<NaiveDate>, from: NaiveDate, to: NaiveDate) -> ActivityCounts {
    let mut c = ActivityCounts::default();
    let add = |m: &mut DayCounts, d: NaiveDate| if (from..=to).contains(&d) { *m.entry(d).or_default() += 1 };
    for f in files.iter().filter(|f| !f.path.components().any(|c| c.as_os_str() == ".trash")) {
        if let Some(d) = mtime(f) { add(&mut c.notes, d) }
        for h in &f.headlines {
            if let Some(t) = h.closed { add(&mut c.closed, t.date()) }
            if h.habit {
                let mut ds = h.done_log.clone();
                ds.sort();
                ds.dedup();
                for d in ds { add(&mut c.habits, d) }
            }
        }
    }
    c
}

/// Tasks closed, notes edited and habits done per date for the activity calendar (#919): YEAR and the one before.
#[tauri::command(async)]
fn activity_counts(s: State<App>, year: i32) -> R<ActivityCounts> {
    let (from, to) = (NaiveDate::from_ymd_opt(year - 1, 1, 1), NaiveDate::from_ymd_opt(year, 12, 31));
    let (Some(from), Some(to)) = (from, to) else { return Err(format!("bad year: {year}")) };
    let mtime = |f: &org::OrgFile| f.mtime.map(|t| chrono::DateTime::<chrono::Local>::from(t).date_naive());
    Ok(activity_tally(&s.files(), mtime, from, to))
}

#[tauri::command]
fn tc_sessions_on(s: State<App>, date_input: String) -> R<Vec<timeclock::Session>> {
    let d = date(&date_input)?;
    Ok(s.tc().sessions().into_iter().filter(|x| x.date == d && x.line.is_some()).collect())
}

/// When clocked time falls by weekday and hour (`timeclock::rhythm`) over RANGE ending today: "4w", "12w"
/// or "month" (the 1st to today), on PROJECT when given.
#[tauri::command(async)]
fn tc_rhythm(s: State<App>, range: String, project: Option<String>) -> R<timeclock::Rhythm> {
    let to = today();
    let from = match range.as_str() {
        "4w" => to - Duration::days(27),
        "12w" => to - Duration::days(83),
        "month" => to.with_day(1).unwrap(),
        _ => return Err(format!("unknown range: {range}")),
    };
    let ev = s.tc().events();
    Ok(timeclock::rhythm(&timeclock::project_spans(&ev, timeclock::now()), from, to, project.as_deref().filter(|p| !p.is_empty())))
}

#[tauri::command]
fn tc_edit_session(s: State<App>, line: usize, note: String, old_hours: f64, new_hours: f64) -> R<String> {
    s.tc().locked(|tc| tc.edit_session(line, &note, old_hours, new_hours))?;
    Ok("✅ Session updated.".into())
}

/// Sessions clocked on task OLD per project (timeclock `Tc::rename_task`), renamed to NEW when APPLY (after a heading rename).
#[tauri::command(async)]
fn tc_rename_task(s: State<App>, category: String, old: String, new: String, apply: bool) -> R<std::collections::BTreeMap<String, usize>> {
    let by = s.tc().locked(|tc| tc.rename_task(&category, &old, &new, apply))?;
    if apply && !by.is_empty() {
        s.backup();
    }
    Ok(by)
}

/// Log a finished session after the fact (an accepted suggestion).
#[tauri::command(async)]
fn tc_add_session(s: State<App>, start: NaiveDateTime, end: NaiveDateTime, project: String, export_code: Option<String>, note: String) -> R<String> {
    s.tc().locked(|tc| tc.add_session(start, end, &project, export_code.as_deref(), &note))?;
    s.backup();
    Ok(format!("✅ Logged {}–{} on {}", start.format("%H:%M"), end.format("%H:%M"), if project.trim().is_empty() { "Other" } else { project.trim() }))
}

/// Suggested sessions for DATE_INPUT as `{source, items}`: from ActivityWatch when `activitywatch_url`
/// is set and answers, else from the built-in watcher's log when it's on; null when both are off.
#[tauri::command(async)]
fn activity_suggestions(s: State<App>, date_input: String) -> R<Value> {
    let c = s.cfg();
    let aw = !c.activitywatch_url.trim().is_empty();
    if !aw && !c.activity_watcher {
        return Ok(Value::Null);
    }
    // Bad patterns are skipped and reported, so one typo doesn't hide all suggestions.
    let (d, (exclude, mut warnings)) = (date(&date_input)?, activity::lenient("activity_exclude", &c.activity_exclude));
    let (source, (window, afk)) = match aw.then(|| activity::fetch(&c.activitywatch_url, d, &exclude)) {
        Some(Ok(x)) => ("ActivityWatch", x),
        Some(Err(e)) if !c.activity_watcher => return Err(e),
        _ => ("Margin", (watcher::spans(&c.data().join("activity"), d), vec![])),
    };
    let tc = s.tc();
    let projects: Vec<String> = tc.projects().into_iter().filter(|(_, p)| p.active).map(|(n, _)| n).collect();
    let tracked = timeclock::spans(&tc.events(), timeclock::now());
    let tasks: Vec<activity::Task> = org::todos(&s.files(), &s.kw(), false, |_, _| true, today()).into_iter().map(|t| (t.title, t.category)).collect();
    let (meetings, calendar, w) = meetings_and_calendar(&c, d, prefetched(&c));
    warnings.extend(w);
    let (rules, bad) = activity::parse_rules(&timeclock::read_or_empty(&tc.dir.join("activity_rules.toml"))?);
    warnings.extend(bad);
    let media = if c.activity_media_signal { media::intervals(&c.data().join("activity").join("media"), d) } else { vec![] };
    let all = activity::suggest(&window, &afk, &tracked, &exclude, activity::Known { projects: &projects, tasks: &tasks, meetings: &meetings, calendar: &calendar, rules: &rules, media: &media }, d);
    Ok(json!({ "source": source, "items": activity::undismissed(all, &dismissed(&tc).unwrap_or_default()), "warnings": warnings }))
}

/// The meeting patterns that compile and the calendars' events on D (via LOAD, the .ics text of a configured source);
/// a bad pattern or an unreachable calendar is a warning, not a reason to hide the other suggestions. "Show as free"
/// events are left out, so they don't name a block.
fn meetings_and_calendar(c: &Config, d: NaiveDate, load: impl FnMut(&str) -> R<String>) -> (Vec<regex::Regex>, Vec<ics::Event>, Vec<String>) {
    let (meetings, mut warnings) = activity::lenient("activity_meetings", &c.activity_meetings);
    let (mut calendar, w) = calendar_on(c, d, load);
    calendar.retain(|e| !e.free);
    warnings.extend(w);
    (meetings, calendar, warnings)
}

/// The calendar sources in `activity_calendar`: one path or URL per line, blank and `#` lines skipped, each once.
fn calendar_sources(c: &Config) -> Vec<&str> {
    let mut v: Vec<&str> = vec![];
    for l in c.activity_calendar.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if !v.contains(&l) {
            v.push(l);
        }
    }
    v
}

/// A `calendar_on` loader answering from the configured sources, all fetched at once up front.
fn prefetched(c: &Config) -> impl FnMut(&str) -> R<String> {
    let src = calendar_sources(c);
    let loaded: Vec<_> = src.iter().map(|s| s.to_string()).zip(ics::calendars(&src)).collect();
    move |p| loaded.iter().find(|(s, _)| s == p).map_or_else(|| Err("activity_calendar: unknown source".into()), |(_, r)| r.clone())
}

/// The configured calendars' events on D (via LOAD), merged by start (an event in several calendars once), and
/// one warning per source that couldn't be loaded; with several sources it names the source by its line, never its URL.
fn calendar_on(c: &Config, d: NaiveDate, mut load: impl FnMut(&str) -> R<String>) -> (Vec<ics::Event>, Vec<String>) {
    let (src, mut evs, mut warnings) = (calendar_sources(c), vec![], vec![]);
    for (i, p) in src.iter().enumerate() {
        match load(p) {
            Ok(t) => evs.extend(ics::events_in(&ics::parse_cached(&t), d)),
            Err(e) if src.len() > 1 => warnings.push(e.replacen("activity_calendar", &format!("activity_calendar #{}", i + 1), 1)),
            Err(e) => warnings.push(e),
        }
    }
    let key = |e: &ics::Event| (e.start, e.end, e.summary.clone());
    evs.sort_by_key(key);
    evs.dedup_by_key(|e| key(e));
    (evs, warnings)
}

/// The day a meeting-note picker lists: INPUT (`+1`, `fri`, ISO date) relative to TODAY, blank or none = today.
fn meeting_day(input: Option<&str>, today: NaiveDate) -> R<NaiveDate> {
    input.map(str::trim).filter(|i| !i.is_empty()).map_or(Ok(today), |i| date_at(i, today))
}

/// A day's calendar events for a meeting note (#1227, #1244; DATE default today): `{date, configured, events, warning}`.
#[tauri::command(async)]
fn meeting_events(s: State<App>, date: Option<String>) -> R<Value> {
    let c = s.cfg();
    let day = meeting_day(date.as_deref(), today())?;
    let (events, warnings) = calendar_on(&c, day, prefetched(&c));
    let warning = (!warnings.is_empty()).then(|| warnings.join("; "));
    let events: Vec<Value> = events.into_iter().map(|e| json!({ "start": e.start, "end": e.end, "summary": e.summary, "attendees": e.attendees, "free": e.free })).collect();
    Ok(json!({ "date": day.format("%Y-%m-%d").to_string(), "configured": !calendar_sources(&c).is_empty(), "events": events, "warning": warning }))
}

/// The meeting note `<notes>/meetings/YYYY-MM-DD TITLE.org` for START (default now), created with its
/// time, ATTENDEES as `@handles` and Notes / Action items headings; an existing one is returned untouched.
#[tauri::command]
fn meeting_note(s: State<App>, title: String, start: Option<NaiveDateTime>, end: Option<NaiveDateTime>, attendees: Vec<String>) -> R<MeetingNote> {
    let start = start.unwrap_or_else(timeclock::now);
    let p = s.cfg().notes().join("meetings").join(meeting_name(start.date(), &title));
    s.check(&p)?;
    let created = write_meeting(&p, &title, &meeting_body(start, end, &attendees))?;
    Ok(MeetingNote { path: p, created })
}

/// `meeting_note`'s result: the file and whether this call created it.
#[derive(serde::Serialize)]
struct MeetingNote {
    path: PathBuf,
    created: bool,
}

/// The file name `YYYY-MM-DD TITLE.org` with TITLE made safe: no path separators, `:` or other
/// characters Windows refuses, no leading/trailing dots or spaces, at most 80 characters.
fn meeting_name(day: NaiveDate, title: &str) -> String {
    let t: String = title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let t = t.trim_matches(|c: char| c == '.' || c == ' ');
    format!("{} {}.org", day.format("%Y-%m-%d"), if t.is_empty() { "Meeting" } else { t })
}

/// An attendee as a person handle: an address's local part, anything but letters, digits and `_` as `_`.
fn person_handle(a: &str) -> String {
    let a = a.trim().trim_start_matches("mailto:").trim_start_matches('@');
    let a = if a.contains('@') { a.split('@').next().unwrap_or_default() } else { a };
    let s: String = a.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    s.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_")
}

/// A meeting note's body: the time (inactive, so it doesn't show twice in the agenda), the attendees, and its headings.
fn meeting_body(start: NaiveDateTime, end: Option<NaiveDateTime>, attendees: &[String]) -> String {
    let when = match end {
        Some(e) if e.date() == start.date() && e > start => format!("[{}-{}]", start.format("%Y-%m-%d %a %H:%M"), e.format("%H:%M")),
        Some(e) if e > start => format!("[{}]--[{}]", start.format("%Y-%m-%d %a %H:%M"), e.format("%Y-%m-%d %a %H:%M")),
        _ => format!("[{}]", start.format("%Y-%m-%d %a %H:%M")),
    };
    let mut seen = std::collections::HashSet::new();
    let people: Vec<String> = attendees.iter().map(|a| person_handle(a)).filter(|h| !h.is_empty() && seen.insert(h.to_lowercase())).map(|h| format!("@{h}")).collect();
    let who = if people.is_empty() { String::new() } else { format!("Attendees: {}\n", people.join(" ")) };
    format!("{when}\n{who}\n* Notes\n\n* Action items\n")
}

/// Create the note P titled TITLE holding BODY, unless it exists; true when created.
fn write_meeting(p: &Path, title: &str, body: &str) -> R<bool> {
    if p.exists() {
        return Ok(false);
    }
    notes::write_note(p, &title.split_whitespace().collect::<Vec<_>>().join(" ")).map_err(|e| e.to_string())?;
    let mut f = std::fs::OpenOptions::new().append(true).open(p).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut f, body.as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// The profile's `activity_dismissed.json`; missing is empty, unreadable or malformed is an error.
fn dismissed(tc: &Tc) -> R<activity::Dismissed> {
    let path = tc.dir.join("activity_dismissed.json");
    match timeclock::read_or_empty(&path)? {
        t if t.is_empty() => Ok(Default::default()),
        t => serde_json::from_str(&t).map_err(|e| format!("{}: {e}", path.display())),
    }
}

/// Hide the suggestion START–END for good (well, 30 days).
#[tauri::command]
fn activity_dismiss(s: State<App>, start: NaiveDateTime, end: NaiveDateTime) -> R<()> {
    let tc = s.tc();
    let d = activity::dismiss(dismissed(&tc)?, start, end, today());
    std::fs::create_dir_all(&tc.dir).map_err(|e| e.to_string())?;
    config::write_atomic(&tc.dir.join("activity_dismissed.json"), serde_json::to_string(&d).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// The new items of the `[[feeds]]` as org entries to file, and the guids to pass to `mark_feeds_seen` once they are (feeds::pick).
#[tauri::command]
async fn fetch_feeds(s: State<'_, App>) -> R<feeds::Fetched> {
    let c = s.cfg();
    let seen = feeds::load(&c.data())?;
    Ok(feeds::fetch(&c.feeds, &seen, &c.inbox, timeclock::now()).await)
}

/// The (name, url) feeds of the OPML file at PATH (absolute or `~/`; read-only, at most 2 MiB).
#[tauri::command]
fn feeds_opml(path: String) -> R<Vec<(String, String)>> {
    use std::io::Read;
    let p = config::expand(path.trim());
    if !p.is_absolute() {
        return Err(format!("{} must be an absolute path", p.display()));
    }
    let mut buf = vec![];
    std::fs::File::open(&p).and_then(|f| f.take(2 << 20).read_to_end(&mut buf)).map_err(|e| format!("{}: {e}", p.display()))?;
    let text = String::from_utf8(buf).map_err(|_| format!("{} is not a UTF-8 file", p.display()))?;
    let v = feeds::opml(&text);
    if v.is_empty() { Err("No feeds with an xmlUrl found in that file".into()) } else { Ok(v) }
}

/// Remember SEEN (feed URL → guids) in data_dir's feeds_seen.json, so those items are never filed again.
#[tauri::command]
fn mark_feeds_seen(s: State<App>, seen: feeds::Seen) -> R<()> {
    let data = s.cfg().data();
    feeds::save(&data, seen)?;
    feeds::stamp(&data)
}

/// Unix seconds of the last filed fetch (feeds_last.txt), for the background timer.
#[tauri::command]
fn feeds_last(s: State<App>) -> Option<u64> {
    feeds::last(&s.cfg().data())
}

/// Remember that blocks titled TITLE (an EDITOR label) go to PROJECT (the user picked another project than the guess).
#[tauri::command]
fn activity_learn(s: State<App>, title: String, project: String, editor: bool) -> R<()> {
    activity::learn_file(&s.tc().dir.join("activity_rules.toml"), &title, &project, editor)
}

/// The learned rules as `[{pattern, project, missing}]`; MISSING when the project isn't an active one, so the rule is skipped.
#[tauri::command]
fn activity_rules_list(s: State<App>) -> R<Value> {
    let tc = s.tc();
    let projects = tc.projects();
    let rules = activity::rule_list(&timeclock::read_or_empty(&tc.dir.join("activity_rules.toml"))?)?;
    Ok(rules.into_iter().map(|(p, project)| json!({ "pattern": p, "missing": !projects.get(&project).is_some_and(|x| x.active), "project": project })).collect())
}

/// Forget the learned rule for PATTERN.
#[tauri::command]
fn activity_rules_delete(s: State<App>, pattern: String) -> R<()> {
    activity::forget_file(&s.tc().dir.join("activity_rules.toml"), &pattern)
}

/// What the model gets to draft a diary note for an accepted suggestion.
#[tauri::command]
fn ai_note_prompt(s: State<App>, project: Option<String>, task: Option<String>, apps: Vec<String>, titles: Vec<String>) -> R<String> {
    Ok(ai::note_prompt(project.as_deref(), task.as_deref(), &apps, &titles, &activity::exclude_rules(&s.cfg().activity_exclude)?))
}

/// What the model gets to summarize DATE_INPUT: logged sessions, plus ActivityWatch's titles when it's on and up.
#[tauri::command(async)]
fn ai_day_prompt(s: State<App>, date_input: String) -> R<String> {
    let (c, d) = (s.cfg(), date(&date_input)?);
    let exclude = activity::exclude_rules(&c.activity_exclude)?;
    let aw = Some(&c.activitywatch_url).filter(|u| !u.trim().is_empty()).and_then(|u| activity::fetch(u, d, &exclude).ok());
    let blocks = aw.map(|(w, a)| activity::suggest(&w, &a, &[], &exclude, Default::default(), d)).unwrap_or_default();
    let sessions: Vec<_> = s.tc().sessions().into_iter().filter(|x| x.date == d).collect();
    Ok(ai::day_prompt(d, &sessions, &blocks, &exclude))
}

/// The model's draft for PROMPT (the exact text the user was shown); ONE_LINE for a diary note.
#[tauri::command(async)]
fn ai_draft(app: AppHandle, s: State<App>, prompt: String, one_line: bool) -> R<String> {
    let c = s.cfg();
    if c.ai_model.trim().is_empty() {
        return Err("Pick a model with AI drafts: choose model… to draft with a local model.".into());
    }
    if prompt.len() > ai::MAX_PROMPT + 200 {
        return Err("That prompt is too long to send.".into());
    }
    ai::generate(c.ai_backend, &c.ai_url, &models_dir(&app)?, c.ai_model.trim(), &prompt, one_line)
}

/// Whether `ai_exclude` keeps the note at PATH from the AI.
#[tauri::command]
fn ai_excluded(s: State<App>, path: PathBuf) -> bool {
    let c = s.cfg();
    retrieve::excluded(&path, &c.notes(), &c.ai_exclude)
}

/// Which backend embeds C's semantic index: the built-in one with the built-in drafts backend
/// (#997) or when `ai_embed_model` names a built-in embedder, e.g. with Ollama chat (#1148).
pub(crate) fn embed_backend(c: &Config) -> ai::Backend {
    let builtin = c.ai_backend == ai::Backend::Embedded || ai::EMBED_MODELS.iter().any(|m| m.id == c.ai_embed_model.trim());
    if builtin { ai::Backend::Embedded } else { ai::Backend::Ollama }
}

/// C's embedding model (the index is keyed by it), or why semantic search can't run: Ollama's
/// `ai_embed_model`, or the built-in one (embed_backend).
pub(crate) fn semantic_model(c: &Config) -> R<&str> {
    let model = c.ai_embed_model.trim();
    if !c.ai_semantic {
        return Err("Semantic search is off: turn it on in Settings → AI.".into());
    }
    if embed_backend(c) == ai::Backend::Embedded {
        return Ok(ai::EMBED_MODELS[0].id);
    }
    if model.is_empty() {
        return Err("Set the embedding model in Settings → AI, e.g. nomic-embed-text.".into());
    }
    Ok(model)
}

/// semantic_model, but with the built-in embedder also that its model can run: an index for another
/// model would otherwise be dropped for an empty one that can't be filled (#1117).
fn semantic_ready<'a>(c: &'a Config, dir: &Path) -> R<&'a str> {
    let model = semantic_model(c)?;
    if embed_backend(c) == ai::Backend::Embedded {
        ai::embed_ready(dir, model)?;
    }
    Ok(model)
}

/// The vectors of TEXTS (questions when QUERY, else note sections) from MODEL (from
/// semantic_model), in one call; DIR holds the built-in models.
fn embed_texts(c: &Config, dir: &Path, model: &str, query: bool, texts: &[String]) -> R<Vec<Vec<f32>>> {
    let texts: Vec<String> = texts.iter().map(|t| embed::prefixed(model, query, t)).collect();
    match embed_backend(c) {
        ai::Backend::Ollama => ai::embed(&c.ai_url, model, &texts),
        ai::Backend::Embedded => ai::embed_local(dir, model, &texts),
    }
}

/// The index's K best sections for TEXT (path, line, similarity), or why not: off, index empty or
/// being updated, Ollama down. The chat falls back to keywords on any error (#966, #1017).
fn semantic_query(app: &AppHandle, c: &Config, text: &str, k: usize) -> R<Vec<(PathBuf, usize, f32)>> {
    const BUSY: &str = "The semantic index is empty or still building; try again in a moment.";
    let dir = models_dir(app)?;
    let model = semantic_ready(c, &dir)?;
    let path = index_file(app, c)?;
    // While a reindex round holds the index there are no hits; the text is embedded unlocked.
    let s = app.state::<App>();
    if s.semantic_now().is_none_or(|mut g| index_in(&mut g, &path, model).ix.files.is_empty()) {
        return Err(BUSY.into());
    }
    let q = embed_texts(c, &dir, model, true, &[text.into()])?.pop().ok_or("Got no embedding.")?;
    let Some(mut g) = s.semantic_now() else { return Err(BUSY.into()) };
    Ok(index_in(&mut g, &path, model).ix.top_k(&q, k).into_iter().map(|(p, l, c)| (p.to_path_buf(), l, c)).collect())
}

/// Search all notes by meaning (`~` in Search all notes): QUERY's K best sections (#1017).
#[tauri::command(async)]
fn semantic_search(app: AppHandle, s: State<App>, query: String, k: usize) -> R<Vec<embed::Found>> {
    let c = s.cfg();
    if query.trim().is_empty() {
        return Ok(vec![]);
    }
    let hits = semantic_query(&app, &c, query.trim(), k.clamp(1, 100))?;
    Ok(embed::found(&s.files(), &hits))
}

/// What "Use my notes" sends for QUESTION, as switched on in `ai_source_*`: the open tasks, agenda
/// and time log when asked about, then the matching notes, linked notes of the OPEN one included
/// (#304, #468). Notes matching `ai_exclude` are left out of all of it.
#[tauri::command(async)]
fn ai_retrieve(app: AppHandle, s: State<App>, question: String, open: Option<PathBuf>) -> Vec<retrieve::Source> {
    let (c, kw, day) = (s.cfg(), s.kw(), today());
    let root = c.notes();
    let files: Vec<_> = s.files().into_iter().filter(|f| !retrieve::excluded(&f.path, &root, &c.ai_exclude)).collect();
    let [tasks, agenda, time] = retrieve::wants(&question);
    let tasks = (c.ai_source_tasks && tasks).then(|| org::todos(&files, &kw, false, |_, _| true, day));
    let agenda = (c.ai_source_tasks && agenda).then(|| org::agenda(&files, &kw, day, 7, day));
    let time = (c.ai_source_time && time).then(|| s.tc().sessions());
    let mut out = retrieve::app_sources(tasks.as_deref(), agenda.as_deref(), time.as_deref(), day);
    if c.ai_source_notes {
        let used: usize = out.iter().map(retrieve::cost).sum();
        let hits = semantic_query(&app, &c, &question, 8).unwrap_or_default();
        out.extend(retrieve::retrieve(&files, &question, open.as_deref(), retrieve::BUDGET.saturating_sub(used), &hits));
    }
    out
}

/// The K notes closest in meaning to the note at PATH, from the semantic index with no embedding
/// call (#1016); empty while the index is being updated or the note isn't in it yet.
#[tauri::command(async)]
fn ai_related(app: AppHandle, s: State<App>, path: PathBuf, k: usize) -> R<Vec<embed::Found>> {
    s.check(&path)?;
    let c = s.cfg();
    let model = semantic_ready(&c, &models_dir(&app)?)?;
    let file = index_file(&app, &c)?;
    let hits: Vec<_> = match s.semantic_now() {
        Some(mut g) => index_in(&mut g, &file, model).ix.related(&path, k.clamp(1, 100)).into_iter().map(|(p, l, c)| (p.to_path_buf(), l, c)).collect(),
        None => vec![],
    };
    Ok(embed::found(&s.files(), &hits))
}

/// The model's answer to the chat MESSAGES, about the open NOTE (name, text; left out when the note
/// at OPEN is excluded) and the SOURCES from ai_retrieve if given; the raw answer streams to
/// ON_PIECE as it comes, and the cleaned one is returned. With `ai_tools` (Ollama, SOURCES given)
/// the model may also search and open notes, list tasks and read the agenda and time log itself,
/// as `ai_source_*` allow (#990); each call goes to ON_TOOL as {name, args}, and
/// {no_tools: true} when the model can't, before it answers from SOURCES alone (#469).
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn ai_chat(app: AppHandle, s: State<App>, messages: Vec<ai::Msg>, note: Option<(String, String)>, open: Option<PathBuf>, mut sources: Option<Vec<retrieve::Source>>, on_piece: tauri::ipc::Channel<String>, on_tool: tauri::ipc::Channel<serde_json::Value>) -> R<String> {
    let c = s.cfg();
    if c.ai_model.trim().is_empty() {
        return Err("Pick a model with AI drafts: choose model… (Space f a) to chat with a local model.".into());
    }
    let root = c.notes();
    let ex = |p: &Path| retrieve::excluded(p, &root, &c.ai_exclude);
    let note = note.filter(|_| !open.as_deref().is_some_and(ex));
    if let Some(v) = &mut sources {
        v.retain(|s| s.kind != "note" || !ex(s.path.as_path()));
    }
    let msgs = ai::chat_messages(note.as_ref().map(|(n, t)| (n.as_str(), t.as_str())), sources.as_deref(), &messages)?;
    let mut piece = |p: &str| {
        let _ = on_piece.send(p.into());
    };
    if c.ai_tools && (c.ai_source_notes || c.ai_source_tasks || c.ai_source_time) && c.ai_backend == ai::Backend::Ollama && sources.is_some() {
        let files: Vec<_> = s.files().into_iter().filter(|f| !ex(&f.path)).collect();
        let ctx = retrieve::ToolCtx { kw: s.kw(), today: today(), notes: c.ai_source_notes, tasks: c.ai_source_tasks, sessions: c.ai_source_time.then(|| s.tc().sessions()) };
        let mut with = msgs.clone();
        with[0].content += &format!("\n\n{}", retrieve::tool_note(&ctx));
        let mut run = |name: &str, args: &serde_json::Value| {
            let (out, used) = retrieve::tool_sources(&files, &ctx, name, args, &|q| semantic_query(&app, &c, q, 8).unwrap_or_default());
            let _ = on_tool.send(json!({ "name": name, "args": args, "sources": used }));
            out
        };
        if let Some(answer) = ai::chat_with_tools(&c.ai_url, c.ai_model.trim(), &with, &retrieve::tools(&ctx), &mut run, &mut piece)? {
            return Ok(answer);
        }
        let _ = on_tool.send(json!({ "no_tools": true }));
    }
    ai::chat(c.ai_backend, &c.ai_url, &models_dir(&app)?, c.ai_model.trim(), &msgs, &mut piece)
}

/// Stop the built-in model's running draft or a chat answer; it returns an error.
#[tauri::command]
fn ai_draft_cancel() {
    ai::cancel_draft();
}

/// Where downloaded models live: the app's local data dir, never data_dir (backups commit that).
fn models_dir(app: &AppHandle) -> R<PathBuf> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("models"))
}

fn model_file(app: &AppHandle, id: &str) -> R<(&'static ai::Model, PathBuf)> {
    let m = ai::model(id).ok_or_else(|| format!("unknown built-in model {id}"))?;
    Ok((m, m.path(&models_dir(app)?)))
}

#[derive(serde::Serialize)]
struct LocalModel {
    #[serde(flatten)]
    model: &'static ai::Model,
    path: PathBuf,
    /// Bytes on disk: SIZE once downloaded and checked, else what a paused download has.
    have: u64,
    ready: bool,
    /// Whether this build can run it (ai::RUNS).
    runs: bool,
}

fn local_model(app: &AppHandle, m: &'static ai::Model) -> R<LocalModel> {
    let (_, path) = model_file(app, m.id)?;
    let ready = path.is_file();
    let have = if ready { m.size } else { std::fs::metadata(ai::part(&path)).map(|x| x.len()).unwrap_or(0) };
    Ok(LocalModel { model: m, path, have, ready, runs: ai::RUNS })
}

/// The chat models Margin can download and run itself, and how much of each is here.
#[tauri::command]
fn ai_models(app: AppHandle) -> R<Vec<LocalModel>> {
    ai::MODELS.iter().map(|m| local_model(&app, m)).collect()
}

/// The built-in embedding model for the semantic index, as in ai_models (#997).
#[tauri::command]
fn ai_embed_local(app: AppHandle) -> R<LocalModel> {
    local_model(&app, &ai::EMBED_MODELS[0])
}

static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Download model ID (resuming a paused one), emitting `ai-download` {id, have, size} as it goes.
#[tauri::command]
async fn ai_download(app: AppHandle, id: String) -> R<()> {
    let (m, path) = model_file(&app, &id)?;
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Err("A model is already downloading.".into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    let mut next = 0;
    let r = ai::download(m.url, &path, m.size, m.sha256, &CANCEL, |have| {
        if have >= next || have == m.size {
            next = have + m.size / 200;
            let _ = app.emit("ai-download", json!({ "id": m.id, "have": have, "size": m.size }));
        }
    }).await;
    DOWNLOADING.store(false, Ordering::SeqCst);
    if r.is_ok() && ai::EMBED_MODELS.iter().any(|e| e.id == m.id) {
        reindex(&app);
    }
    r
}

/// Stop the running download; its partial file stays, so the next one resumes.
#[tauri::command]
fn ai_download_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Delete model ID from disk, partial download included.
#[tauri::command]
fn ai_model_delete(app: AppHandle, id: String) -> R<()> {
    let (_, path) = model_file(&app, &id)?;
    if DOWNLOADING.load(Ordering::SeqCst) {
        return Err("Cancel the download first.".into());
    }
    for p in [ai::part(&path), path] {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", p.display())),
            _ => {}
        }
    }
    Ok(())
}

static INDEXING: AtomicBool = AtomicBool::new(false);
/// A reindex was asked for while one ran: run again after it.
static INDEX_AGAIN: AtomicBool = AtomicBool::new(false);
/// Why the last run failed ("" = it didn't), shown under the switch in Settings.
static INDEX_ERR: Mutex<String> = Mutex::new(String::new());
/// Notes and sections in the index as last seen, shown while a run holds the lock.
static INDEX_NOTES: AtomicUsize = AtomicUsize::new(0);
static INDEX_SECTIONS: AtomicUsize = AtomicUsize::new(0);
/// Sections the last run left for the next one (0 when no run is going).
static INDEX_PENDING: AtomicUsize = AtomicUsize::new(0);
/// Sections embedded per run.
const INDEX_CAP: usize = 64;
/// While runs follow each other, the index is saved at most this often (and when they stop).
const INDEX_SAVE: std::time::Duration = std::time::Duration::from_secs(30);

/// Where the semantic index of the notes lives (#965), beside the downloaded models.
fn index_file(app: &AppHandle, c: &Config) -> R<PathBuf> {
    Ok(embed::index_path(&app.path().app_local_data_dir().map_err(|e| e.to_string())?, &c.notes()))
}

/// The in-memory index in SLOT for PATH and MODEL, loaded on first use or when the notes folder or
/// model changed (the old one's unsaved work written first).
fn index_in<'a>(slot: &'a mut Option<embed::Cached>, path: &Path, model: &str) -> &'a mut embed::Cached {
    if !slot.as_ref().is_some_and(|c| c.is(path, model)) {
        if let Some(old) = slot.as_mut() {
            let _ = old.save_if(std::time::Duration::ZERO);
        }
        *slot = Some(embed::Cached::open(path, model));
    }
    slot.as_mut().unwrap()
}

/// With `ai_semantic` on, bring the semantic index up to date on one background worker, INDEX_CAP
/// sections a run until done; emits `ai-index` when it stops. Errors leave keyword search alone.
fn reindex(app: &AppHandle) {
    if !app.state::<App>().cfg().ai_semantic {
        return;
    }
    if INDEXING.swap(true, Ordering::SeqCst) {
        return INDEX_AGAIN.store(true, Ordering::SeqCst);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let ok = loop {
            INDEX_AGAIN.store(false, Ordering::SeqCst);
            let r = index_run(&app);
            let _ = app.emit("ai-index-progress", ());
            *INDEX_ERR.lock().unwrap_or_else(|e| e.into_inner()) = r.as_ref().err().cloned().unwrap_or_default();
            match r {
                Ok(n) if n == INDEX_CAP || INDEX_AGAIN.load(Ordering::SeqCst) => continue,
                r => break r.is_ok(),
            }
        };
        // The runs only save every INDEX_SAVE: write the rest now, the work before an error included.
        let saved = app.state::<App>().semantic().as_mut().map_or(Ok(()), |c| c.save_if(std::time::Duration::ZERO));
        if let Err(e) = &saved {
            *INDEX_ERR.lock().unwrap_or_else(|e| e.into_inner()) = e.clone();
        }
        let ok = ok && saved.is_ok();
        INDEXING.store(false, Ordering::SeqCst);
        INDEX_PENDING.store(0, Ordering::SeqCst);
        let _ = app.emit("ai-index", ());
        if ok && INDEX_AGAIN.swap(false, Ordering::SeqCst) {
            reindex(&app);
        }
    });
}

/// One run of reindex: the notes minus `ai_exclude`, embedded by semantic_model.
fn index_run(app: &AppHandle) -> R<usize> {
    let s = app.state::<App>();
    let c = s.cfg();
    if !c.ai_semantic {
        return Ok(0);
    }
    let dir = models_dir(app)?;
    let model = semantic_ready(&c, &dir)?;
    let root = c.notes();
    let files: Vec<_> = s.files().into_iter().filter(|f| !retrieve::excluded(&f.path, &root, &c.ai_exclude)).collect();
    let path = index_file(app, &c)?;
    // Held for the whole run: `update` embeds as it goes; questions meanwhile use keywords.
    let mut g = s.semantic();
    let ix = index_in(&mut g, &path, model);
    let r = ix.update(&files, &|ts| embed_texts(&c, &dir, model, false, ts), INDEX_CAP);
    remember_counts(ix.ix.files.len(), ix.ix.files.iter().map(|f| f.chunks.len()).sum());
    INDEX_PENDING.store(ix.ix.pending, Ordering::SeqCst);
    ix.save_if(INDEX_SAVE)?;
    r
}

/// The semantic index as Settings shows it: bytes on disk, notes and sections in it, whether it is
/// being updated and the last run's error ("" = none).
#[tauri::command(async)]
fn ai_index_status(app: AppHandle, s: State<App>) -> R<Value> {
    let c = s.cfg();
    let path = index_file(&app, &c)?;
    // A run holds the lock for whole batches: don't wait for it, show the last counts as running.
    let model = models_dir(&app).ok().and_then(|d| semantic_ready(&c, &d).ok());
    let live = s.semantic_now().zip(model).map(|(mut g, model)| {
        let ix = &index_in(&mut g, &path, model).ix;
        let n = (ix.files.len(), ix.files.iter().map(|f| f.chunks.len()).sum());
        remember_counts(n.0, n.1);
        n
    });
    let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
    let error = INDEX_ERR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let last = (INDEX_NOTES.load(Ordering::SeqCst), INDEX_SECTIONS.load(Ordering::SeqCst));
    let running = INDEXING.load(Ordering::SeqCst);
    let mut v = index_status(live, last, bytes, running, &error);
    v["pending"] = (if running { INDEX_PENDING.load(Ordering::SeqCst) } else { 0 }).into();
    Ok(v)
}

fn remember_counts(notes: usize, sections: usize) {
    INDEX_NOTES.store(notes, Ordering::SeqCst);
    INDEX_SECTIONS.store(sections, Ordering::SeqCst);
}

/// The status JSON: LIVE (notes, sections) when the index could be read, else the LAST seen.
fn index_status(live: Option<(usize, usize)>, last: (usize, usize), bytes: u64, running: bool, error: &str) -> Value {
    let (notes, sections) = live.unwrap_or(last);
    json!({ "bytes": bytes, "notes": notes, "sections": sections, "running": running, "error": error })
}

/// Delete the semantic index and build it again.
#[tauri::command]
fn ai_index_rebuild(app: AppHandle, s: State<App>) -> R<()> {
    if INDEXING.load(Ordering::SeqCst) {
        return Err("The index is being updated; try again when it's done.".into());
    }
    let path = index_file(&app, &s.cfg())?;
    // Dropped before the file goes, so neither a question nor the run brings the old one back.
    let mut g = s.semantic();
    *g = None;
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", path.display())),
        _ => {}
    }
    drop(g);
    reindex(&app);
    Ok(())
}

/// Save the draft BACKEND and MODEL ("" = off) to config.toml, leaving the rest as written.
/// Returns reload_config's warning (or "").
#[tauri::command]
fn ai_set(app: AppHandle, s: State<App>, backend: ai::Backend, model: String) -> R<String> {
    let model = model.trim();
    if backend == ai::Backend::Embedded && !model.is_empty() && !ai::MODELS.iter().any(|m| m.id == model) {
        return Err(format!("unknown built-in model {model}"));
    }
    let text = std::fs::read_to_string(&s.cfg_path).map_err(|e| e.to_string())?;
    let text = config::set_key(&text, "ai_backend", toml::Value::try_from(backend).map_err(|e| e.to_string())?)?;
    let text = config::set_key(&text, "ai_model", model.into())?;
    config::write_atomic(&s.cfg_path, text).map_err(|e| e.to_string())?;
    reload_config(app, s)
}

/// The first day (a START weekday, config `week_start`) of the week containing D.
fn week_start_of(d: NaiveDate, start: chrono::Weekday) -> NaiveDate {
    d - Duration::days(d.weekday().days_since(start).into())
}

/// Inclusive range of the week report: the week starting on START containing PICKED, else the last 7 days ending TODAY.
fn week_range(picked: Option<NaiveDate>, today: NaiveDate, start: chrono::Weekday) -> (NaiveDate, NaiveDate) {
    match picked {
        Some(d) => {
            let first = week_start_of(d, start);
            (first, first + Duration::days(6))
        }
        None => (today - Duration::days(6), today),
    }
}

/// Inclusive range of the month report: the calendar month containing PICKED, else the one containing TODAY.
fn month_range(picked: Option<NaiveDate>, today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = picked.unwrap_or(today).with_day(1).unwrap();
    (first, first.checked_add_months(chrono::Months::new(1)).unwrap() - Duration::days(1))
}

/// Inclusive range of calendar year Y.
fn year_range(y: i32) -> (NaiveDate, NaiveDate) {
    (NaiveDate::from_ymd_opt(y, 1, 1).unwrap(), NaiveDate::from_ymd_opt(y, 12, 31).unwrap())
}

/// The weekly report's layout over FROM..=TO (the weekly and monthly reports, `margin --mcp`'s time_report).
fn range_report(tc: &Tc, profile: &str, from: NaiveDate, to: NaiveDate) -> String {
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    timeclock::weekly_report(&tc.sessions(), &tc.projects(), (&leave, &tc.leave_codes().unwrap_or_default()), &tc.cal, from, to, profile)
}

/// REPORT plus, when BY_TAG, an `* Hours by tag` section over the same FROM..=TO (#1353).
fn with_tag_table(report: String, by_tag: Option<bool>, s: &App, from: NaiveDate, to: NaiveDate) -> String {
    if by_tag != Some(true) {
        return report;
    }
    let tc = s.tc();
    format!("{report}\n\n* Hours by tag\n{}", timeclock::clocktable_by_tag(&tc.sessions(), &session_tags(&s.files(), &tc.projects()), None, from, to))
}

/// Org-formatted report text. KIND: daily | weekly | monthly | holidays | flex | carry | doctor | backup.
#[tauri::command]
fn tc_report(s: State<App>, kind: String, date_input: Option<String>, by_tag: Option<bool>) -> R<String> {
    let tc = s.tc();
    let profile = s.profile();
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    let codes = tc.leave_codes().unwrap_or_default();
    Ok(match kind.as_str() {
        "daily" => timeclock::daily_report(&tc.sessions(), &tc.projects(), (&leave, &codes), &tc.cal, date(date_input.as_deref().unwrap_or(""))?, &profile),
        "weekly" => {
            let (from, to) = week_range(date_input.as_deref().filter(|d| !d.trim().is_empty()).map(date).transpose()?, today(), s.cfg().week_start());
            with_tag_table(range_report(&tc, &profile, from, to), by_tag, &s, from, to)
        }
        "monthly" => {
            let (from, to) = month_range(date_input.as_deref().filter(|d| !d.trim().is_empty()).map(date).transpose()?, today());
            with_tag_table(range_report(&tc, &profile, from, to), by_tag, &s, from, to)
        }
        "holidays" => timeclock::holidays_report(date(date_input.as_deref().unwrap_or(""))?.format("%Y").to_string().parse().unwrap(), &tc.cal),
        "flex" => {
            let t = today();
            let week = week_range(None, t, chrono::Weekday::Mon); // the last 7 days: no week start
            let (total, period, days) = timeclock::flex(&tc.sessions(), &tc.projects(), &leave, &tc.cal, Some(week));
            format!("Flex ({profile}): total {total:+.2} h, last 7 days {period:+.2} h over {days} worked days")
        }
        "carry" => {
            let b = timeclock::carry_balances(&timeclock::prepare_report_sessions(&tc.sessions()), &tc.projects());
            if b.is_empty() { "Nothing carried over by rounding".into() } else { format!("Rounding carry-over: {}", b.iter().map(|(n, h)| format!("{n} {h:+.2} h")).collect::<Vec<_>>().join(", ")) }
        }
        "doctor" => {
            let mut issues = timeclock::doctor(&tc.read_log(), timeclock::now());
            issues.extend(tc.file_issues());
            let body = if issues.is_empty() { "- ✅ No issues found.".to_string() } else { issues.iter().map(|i| format!("- ⚠ {i}")).collect::<Vec<_>>().join("\n") };
            format!("#+TITLE: Timeclock Doctor — {profile}\n\n{body}\n")
        }
        "backup" => format!("#+TITLE: Backup Log\n\n{}\n", backup::log_text()),
        k => return Err(format!("unknown report {k}")),
    })
}

/// Options of a `#+BEGIN: clocktable` header (see clocktable_opts).
#[derive(Debug, PartialEq)]
struct ClockOpts {
    project: Option<String>,
    from: NaiveDate,
    to: NaiveDate,
    /// `:by tag`: hours per tag instead of per project and task (#1350).
    by_tag: bool,
}

/// Options of a `#+BEGIN: clocktable` header (keep `OPTS`/`VALUES` in src/lib/syntax.ts in step) after the name:`:block today|yesterday|thisweek|lastweek|thismonth|lastmonth|thisyear|lastyear|YYYY|YYYY-MM|YYYY-MM-DD` (required),
/// `:project NAME` ("quoted" for spaces) and `:by project|tag`. Any other option is an error, so Emacs-only blocks stay untouched.
fn clocktable_opts(args: &str, today: NaiveDate, start: chrono::Weekday) -> R<ClockOpts> {
    let (mut project, mut range, mut by_tag) = (None, None, false);
    for (key, val) in block_opts("clocktable", args)? {
        let val = val.as_str();
        match key.as_str() {
            ":project" => project = Some(val.to_string()),
            ":by" => {
                by_tag = match val {
                    "tag" => true,
                    "project" => false,
                    b => return Err(format!("clocktable: unknown :by {b} (tag or project)")),
                }
            }
            ":block" => {
                range = Some(match val {
                    "today" => (today, today),
                    "thisweek" => week_range(Some(today), today, start),
                    "thismonth" => month_range(Some(today), today),
                    "yesterday" => (today - Duration::days(1), today - Duration::days(1)),
                    "lastweek" => week_range(Some(today - Duration::days(7)), today, start),
                    "lastmonth" => month_range(today.with_day(1).unwrap().checked_sub_months(chrono::Months::new(1)), today),
                    "thisyear" => year_range(today.year()),
                    "lastyear" => year_range(today.year() - 1),
                    m => {
                        let bad = || format!("clocktable: unknown :block {m}");
                        if m.len() == 4 && m.bytes().all(|b| b.is_ascii_digit()) {
                            year_range(m.parse().ok().filter(|&y| y > 0).ok_or_else(bad)?)
                        } else if let Ok(d) = NaiveDate::parse_from_str(m, "%Y-%m-%d") {
                            (d, d)
                        } else {
                            month_range(Some(NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d").map_err(|_| bad())?), today)
                        }
                    }
                })
            }
            o => return Err(format!("clocktable: unsupported option {o}")),
        }
    }
    let (from, to) = range.ok_or("clocktable: needs :block today|yesterday|thisweek|lastweek|thismonth|lastmonth|thisyear|lastyear|YYYY|YYYY-MM|YYYY-MM-DD")?;
    Ok(ClockOpts { project, from, to, by_tag })
}

/// `:key value` pairs of the dynamic block NAME's header ARGS; a value may be "quoted", with `\"` for a quote.
fn block_opts(name: &str, args: &str) -> R<Vec<(String, String)>> {
    let mut words = vec![];
    let mut it = args.trim().chars().peekable();
    while let Some(c) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut w = String::new();
        if c == '"' {
            loop {
                match it.next().ok_or(format!("{name}: unclosed quote"))? {
                    '\\' if it.next_if_eq(&'"').is_some() => w.push('"'),
                    '"' => break,
                    c => w.push(c),
                }
            }
        } else {
            w.push(c);
            while let Some(c) = it.next_if(|c| !c.is_whitespace()) {
                w.push(c);
            }
        }
        words.push(w);
    }
    words.chunks(2).map(|p| Ok((p[0].clone(), p.get(1).ok_or_else(|| format!("{name}: {} needs a value", p[0]))?.clone()))).collect()
}

/// Options of a `#+BEGIN: tasks` header (#756): `:query "…"` (required, the saved views' grammar), `:limit N`
/// (default 20) and `:sort priority|date|title` (default priority, the views' order). Anything else is an error.
fn tasks_opts(args: &str) -> R<(String, usize, String)> {
    let (mut query, mut limit, mut sort) = (None, 20, "priority".to_string());
    for (key, val) in block_opts("tasks", args)? {
        match key.as_str() {
            ":query" => query = Some(val),
            ":limit" => limit = val.parse().map_err(|_| format!("tasks: :limit takes a number, not {val}"))?,
            ":sort" if ["priority", "date", "title"].contains(&val.as_str()) => sort = val,
            ":sort" => return Err(format!("tasks: :sort takes priority, date or title, not {val}")),
            o => return Err(format!("tasks: unsupported option {o}")),
        }
    }
    Ok((query.filter(|q| !q.trim().is_empty()).ok_or("tasks: needs :query \"…\"")?, limit, sort))
}

/// Body of a tasks block in the note in folder DIR: the first LIMIT of ITEMS (by priority, as org::todos returns
/// them, or SORT date|title), one plain list item each with a `file:…::*Title` link relative to DIR and the task's
/// SCHEDULED / DEADLINE (from FILES) and effort. No checkboxes: ticking one wouldn't close the task.
fn tasks_body(mut items: Vec<org::Item>, files: &[Arc<org::OrgFile>], dir: &Path, limit: usize, sort: &str) -> String {
    match sort {
        "date" => items.sort_by_key(|i| i.date),
        "title" => items.sort_by_key(|i| i.title.to_lowercase()),
        _ => {}
    }
    let mut out = String::new();
    for i in items.iter().take(limit) {
        let h = files.iter().find(|f| f.path == i.path).and_then(|f| f.headlines.iter().find(|h| h.line == i.line));
        let mut info = vec![];
        if let Some(h) = h {
            info.extend(h.scheduled.as_ref().map(|t| format!("SCHEDULED {}", t.date)));
            info.extend(h.deadline.as_ref().map(|t| format!("DEADLINE {}", t.date)));
        }
        info.extend(i.effort.map(|m| format!("effort {}:{:02}", m / 60, m % 60)));
        let title = notes::heading_bare(&i.title);
        let link = if title.is_empty() || title.contains(['[', ']']) { title } else { format!("[[file:{}::*{title}][{title}]]", notes::rel_path(dir, &i.path)) };
        let pre: String = [i.keyword.clone(), i.priority.as_ref().map(|p| format!("[#{p}]"))].into_iter().flatten().map(|w| w + " ").collect();
        out += &format!("- {pre}{link}{}\n", if info.is_empty() { String::new() } else { format!(" ({})", info.join(", ")) });
    }
    if out.is_empty() { "(no matches)\n".into() } else { out }
}

/// Body of the tasks block with header options ARGS in note PATH (#756).
#[tauri::command(async)]
fn tasks_block(s: State<App>, path: PathBuf, args: String) -> R<String> {
    s.check(&path)?;
    let (query, limit, sort) = tasks_opts(&args)?;
    let files = s.files();
    let items = query_todos(&s, &files, &query)?;
    Ok(tasks_body(items, &files, path.parent().unwrap_or(&path), limit, &sort))
}

/// Options of a `#+BEGIN: columnview` header (#809): `:query "…"` (required, the saved views' grammar over all headings),
/// `:cols "ITEM STATUS"` (default ITEM), `:sort COL` (`-COL` descending) and `:limit N` (default 50, at most 500).
/// Anything else (Emacs' `:id`, `:hlines` …) is an error, so such blocks stay untouched.
type ColOpts = (String, Vec<String>, Option<(String, bool)>, usize);
fn columnview_opts(args: &str) -> R<ColOpts> {
    let (mut query, mut cols, mut sort, mut limit) = (None, vec!["ITEM".to_string()], None, 50);
    for (key, val) in block_opts("columnview", args)? {
        match key.as_str() {
            ":query" => query = Some(val),
            ":cols" => cols = val.split_whitespace().map(String::from).collect(),
            ":sort" => {
                let (c, desc) = val.strip_prefix('-').map_or((val.as_str(), false), |c| (c, true));
                if c.is_empty() { return Err("columnview: :sort needs a column".into()) }
                sort = Some((c.to_string(), desc));
            }
            ":limit" => limit = val.parse().ok().filter(|n| (1..=500).contains(n)).ok_or_else(|| format!("columnview: :limit takes a number up to 500, not {val}"))?,
            o => return Err(format!("columnview: unsupported option {o}")),
        }
    }
    if cols.is_empty() { return Err("columnview: :cols needs at least one column".into()) }
    Ok((query.filter(|q| !q.trim().is_empty()).ok_or("columnview: needs :query \"…\"")?, cols, sort, limit))
}

/// Body of a columnview block in the note in folder DIR: an aligned org table with a COLS header and one row per heading
/// of FILES for which KEEP holds (any heading, keyword or not; archived ones skipped), sorted by SORT (numbers and
/// durations as numbers before text, text ignoring case, empty cells last), the first LIMIT. ITEM links to the heading;
/// TODO, TAGS, SCHEDULED, DEADLINE, EFFORT and CLOCKSUM (from SPENT) come from it, any other column is its property.
fn columnview_body(files: &[Arc<org::OrgFile>], keep: impl Fn(&org::OrgFile, &org::Headline) -> bool, cols: &[String], sort: Option<&(String, bool)>, limit: usize, dir: &Path, spent: &dyn Fn(&str, &str) -> Option<u32>) -> String {
    let hm = |m: u32| format!("{}:{:02}", m / 60, m % 60);
    let esc = |s: &str| s.replace(['\n', '\r'], " ").replace('|', "\\vert{}");
    let mut rows: Vec<(Vec<String>, String)> = vec![];
    for f in files {
        let lines = std::cell::OnceCell::new();
        for h in f.headlines.iter().filter(|h| !h.archived() && keep(f, h)) {
            let cell = |c: &str| esc(&match c.to_uppercase().as_str() {
                "ITEM" => {
                    let t = notes::heading_bare(&h.title);
                    match &h.id {
                        _ if t.is_empty() || t.contains(['[', ']', '|']) => t,
                        Some(id) => format!("[[id:{id}][{t}]]"),
                        None => format!("[[file:{}::*{t}][{t}]]", notes::rel_path(dir, &f.path)),
                    }
                }
                "TODO" => h.keyword.clone().unwrap_or_default(),
                "TAGS" if h.tags.is_empty() => String::new(),
                "TAGS" => format!(":{}:", h.tags.join(":")),
                "SCHEDULED" => h.scheduled.as_ref().map(|t| t.date.to_string()).unwrap_or_default(),
                "DEADLINE" => h.deadline.as_ref().map(|t| t.date.to_string()).unwrap_or_default(),
                "EFFORT" => h.effort.map(hm).unwrap_or_default(),
                "CLOCKSUM" => spent(&h.category, &h.title).map(hm).unwrap_or_default(),
                _ => org::heading_prop(lines.get_or_init(|| f.text.lines().map(String::from).collect::<Vec<_>>()), h.line, c).unwrap_or_default(),
            });
            rows.push((cols.iter().map(|c| cell(c)).collect(), sort.map(|(c, _)| if c.eq_ignore_ascii_case("ITEM") { notes::heading_bare(&h.title) } else { cell(c) }).unwrap_or_default()));
        }
    }
    if let Some((_, desc)) = sort {
        let num = |s: &str| s.parse::<f64>().ok().filter(|x| x.is_finite()).or_else(|| org::parse_effort(s).map(f64::from));
        rows.sort_by(|(_, a), (_, b)| match (a.is_empty(), b.is_empty()) {
            (false, false) => {
                let o = match (num(a), num(b)) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (x, y) => y.is_some().cmp(&x.is_some()).then_with(|| a.to_lowercase().cmp(&b.to_lowercase())),
                };
                if *desc { o.reverse() } else { o }
            }
            (x, y) => x.cmp(&y),
        });
    }
    let table: Vec<Vec<String>> = std::iter::once(cols.iter().map(|c| esc(c)).collect()).chain(rows.into_iter().take(limit).map(|r| r.0)).collect();
    let w: Vec<usize> = (0..cols.len()).map(|i| table.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    let row = |r: &[String]| format!("| {} |\n", r.iter().zip(&w).map(|(c, w)| format!("{c:<w$}")).collect::<Vec<_>>().join(" | "));
    let rule = format!("|{}|\n", w.iter().map(|w| "-".repeat(w + 2)).collect::<Vec<_>>().join("+"));
    row(&table[0]) + &rule + &table[1..].iter().map(|r| row(r)).collect::<String>()
}

/// Body of the columnview block with header options ARGS in note PATH (#809).
#[tauri::command(async)]
fn columnview_block(s: State<App>, path: PathBuf, args: String) -> R<String> {
    s.check(&path)?;
    let (query, cols, sort, limit) = columnview_opts(&args)?;
    let (files, kw, f) = (s.files(), s.kw(), spent_lookup(&s));
    let (g, bl) = (f.clone(), org::blocked(&files, &kw));
    let (keep, _) = org::query(&query, today(), &kw, move |h| g(&h.category, &h.title), move |o, h| bl.contains_key(&(o.path.clone(), h.line)))?;
    Ok(columnview_body(&files, keep, &cols, sort.as_ref(), limit, path.parent().unwrap_or(&path), &*f))
}

/// Body of a clocktable block with header options ARGS (#693).
#[tauri::command]
fn tc_clocktable(s: State<App>, args: String) -> R<String> {
    let o = clocktable_opts(&args, today(), s.cfg().week_start())?;
    let tc = s.tc();
    Ok(if o.by_tag {
        timeclock::clocktable_by_tag(&tc.sessions(), &session_tags(&s.files(), &tc.projects()), o.project.as_deref(), o.from, o.to)
    } else {
        timeclock::clocktable(&tc.sessions(), o.project.as_deref(), o.from, o.to)
    })
}

/// Tags (own, ancestors', `#+filetags:`) of a session's task for `:by tag` (#1350): the first task heading in FILES titled
/// like the session description, in the session's project when the heading's category is one of PROJECTS (as spent_on
/// matches). The first match wins, so a duplicated title doesn't count twice. No match: no tags.
fn session_tags(files: &[Arc<org::OrgFile>], projects: &timeclock::Projects) -> impl Fn(&timeclock::Session) -> Vec<String> {
    let norm = |x: &str| x.trim().to_lowercase();
    let known: std::collections::HashSet<String> = projects.keys().map(|p| norm(p)).collect();
    let mut by = std::collections::HashMap::<String, Vec<_>>::new();
    for h in files.iter().flat_map(|f| &f.headlines).filter(|h| h.keyword.is_some()) {
        let c = norm(&h.category);
        by.entry(norm(&h.title)).or_default().push((known.contains(&c).then_some(c), h.tags.iter().chain(&h.inherited).cloned().collect::<Vec<_>>()));
    }
    move |s| {
        let p = norm(&s.project);
        by.get(&norm(&s.desc)).and_then(|v| v.iter().find(|(c, _)| c.as_ref().is_none_or(|c| *c == p))).map(|m| m.1.clone()).unwrap_or_default()
    }
}

#[tauri::command]
fn tc_csv(s: State<App>, start: String, end: String, path: PathBuf) -> R<String> {
    let path = csv_target(path, &config::expand(&s.cfg().export_dir));
    csv_dest(&path, &[s.cfg().data(), s.cfg_path.parent().unwrap().to_path_buf()])?;
    let tc = s.tc();
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    let (csv, off) = timeclock::csv(&tc.sessions(), &tc.load_projects()?, (&leave, &tc.leave_codes()?), &tc.cal, date(&start)?, date(&end)?);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; // the export dir may not exist yet
    }
    config::write_atomic(&path, csv).map_err(|e| e.to_string())?;
    Ok(format!("✅ CSV exported to {} ({off})", path.display()))
}

// ---------------------------------------------------------------- export

/// NAME in export_dir. If it exists, OVERWRITE None refuses with `exists:<path>` (so the
/// frontend can ask), Some(true) reuses it, Some(false) picks a free `name (2).ext`.
fn export_path(s: &App, name: &str, overwrite: Option<bool>) -> R<PathBuf> {
    let dir = config::expand(&s.cfg().export_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(name);
    match overwrite {
        _ if !p.exists() => Ok(p),
        None => Err(format!("exists:{}", p.display())),
        Some(true) => Ok(p),
        Some(false) => Ok(dir.join(export::free_name(name, |n| dir.join(n).exists()))),
    }
}

fn write_export(s: &App, name: &str, body: String, overwrite: Option<bool>) -> R<PathBuf> {
    let p = export_path(s, name, overwrite)?;
    config::write_atomic(&p, body).map_err(|e| e.to_string())?;
    Ok(p)
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or("note".into(), |x| x.to_string_lossy().to_string())
}

/// TEXT (the buffer of PATH) with its `#+TRANSCLUDE:` (#796) and `#+INCLUDE:` (#1618) lines, then its `{{{macro}}}` calls (#1617) expanded.
fn expand(s: &App, path: &Path, text: &str) -> String {
    let (notes, deny) = s.include_roots();
    let local = |t: std::time::SystemTime| chrono::DateTime::<chrono::Local>::from(t).naive_local();
    let file = path.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
    let env = macros::Env { file: &file, now: chrono::Local::now().naive_local(), mtime: std::fs::metadata(path).and_then(|m| m.modified()).ok().map(local) };
    macros::expand(&notes::expand_transclusions(&s.files(), &notes::IncludeRoots { notes: &notes, deny: &deny }, path, text, &|p| s.check(p)), &env)
}

/// Note PATH's bibliography: its `#+BIBLIOGRAPHY:` files in TEXT, else the setting's (#1358); never an error.
fn note_bib(s: &App, path: &Path, text: &str) -> Vec<bib::BibEntry> {
    bib::entries_for_note(text, Some(path), &s.cfg().bibliography_file).unwrap_or_default()
}

/// A per-page bibliography map for multi-page exports (#1471): pages with the same `#+BIBLIOGRAPHY:` files
/// (resolved against the note's folder; none = the setting) share one map.
fn page_bib(s: &App) -> impl Fn(&org::OrgFile) -> std::sync::Arc<std::collections::HashMap<String, bib::BibEntry>> + '_ {
    let memo = std::cell::RefCell::new(std::collections::HashMap::new());
    move |f| memo.borrow_mut().entry(bib::note_bib_paths(&f.text, f.path.parent())).or_insert_with(|| export::bib_map(&note_bib(s, &f.path, &f.text))).clone()
}

/// Export note TEXT (the buffer of PATH) to export_dir. FORMAT: html | md | pdf (HTML that opens the print dialog).
#[tauri::command]
fn export_note(s: State<App>, path: PathBuf, text: String, format: String, overwrite: Option<bool>, diagrams: Option<std::collections::HashMap<String, String>>) -> R<PathBuf> {
    let d = export::parse(&expand(&s, &path, &text), &s.kw()).with_diagrams(diagrams.unwrap_or_default()).with_bib(&note_bib(&s, &path, &text));
    let stem = stem(&path);
    let base = path.parent().unwrap_or(Path::new(""));
    match format.as_str() {
        "md" => write_export(&s, &format!("{stem}.md"), export::markdown(&d, &stem, base, &export::Ids::new()), overwrite),
        f => write_export(&s, &format!("{stem}.html"), export::html(&d, &stem, base, &export::Ids::new(), f == "pdf"), overwrite),
    }
}

/// TEXT (the buffer or selection of PATH) as Markdown, for the clipboard; nothing is written.
#[tauri::command]
fn export_markdown(s: State<App>, path: PathBuf, text: String) -> String {
    export::markdown(&export::parse(&expand(&s, &path, &text), &s.kw()).with_bib(&note_bib(&s, &path, &text)), &stem(&path), path.parent().unwrap_or(Path::new("")), &export::Ids::new())
}

/// TEXT (the buffer or selection of PATH) as an HTML fragment, for the rich-text clipboard; nothing is written.
#[tauri::command]
fn export_html_fragment(s: State<App>, path: PathBuf, text: String, diagrams: Option<std::collections::HashMap<String, String>>) -> String {
    export::html_body(&export::parse(&expand(&s, &path, &text), &s.kw()).with_diagrams(diagrams.unwrap_or_default()).with_bib(&note_bib(&s, &path, &text)), &stem(&path), path.parent().unwrap_or(Path::new("")), &export::Ids::new())
}

/// Export note TEXT (the buffer of PATH) and the notes it reaches by id: links within DEPTH hops
/// as FORMAT (html | md) pages in `<export_dir>/<stem>/`, id: links between them made relative,
/// pages of an earlier export no longer included moved into `old/`; pdf: one `<stem> (linked).html` print page. Returns PATH's page.
#[tauri::command(async)]
fn export_linked(s: State<App>, path: PathBuf, text: String, depth: usize, format: String, overwrite: Option<bool>, diagrams: Option<std::collections::HashMap<String, String>>) -> R<PathBuf> {
    let diagrams = diagrams.unwrap_or_default();
    let (kw, bib_of) = (s.kw(), page_bib(&s));
    let root = org::parse(&path, &text, &kw);
    let files = s.files();
    let files: Vec<&org::OrgFile> = files.iter().map(|f| &**f).collect();
    let ext = if format == "md" { "md" } else { "html" };
    let (pages, ids) = export::bundle(&files, &root, depth, ext);
    let texts: Vec<String> = pages.iter().map(|(f, _)| expand(&s, &f.path, &f.text)).collect();
    if format == "pdf" {
        return write_export(&s, &format!("{} (linked).html", stem(&path)), export::combined(&pages, &texts, &ids, &kw, &diagrams, &bib_of), overwrite);
    }
    let dir = export_path(&s, &stem(&path), overwrite)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let names: Vec<String> = pages.iter().map(|(_, n)| n.clone()).collect();
    let existing: Vec<String> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    for n in export::stale(&existing, &names, ext) {
        let old = dir.join("old");
        std::fs::create_dir_all(&old).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(old.join(&n)); // Windows' rename won't replace
        std::fs::rename(dir.join(&n), old.join(&n)).map_err(|e| e.to_string())?;
    }
    for ((f, name), text) in pages.iter().zip(&texts) {
        let (d, title, base) = (export::parse(text, &kw).with_diagrams(diagrams.clone()).with_bib_map(bib_of(f)), stem(&f.path), f.path.parent().unwrap_or(Path::new("")));
        let body = if ext == "md" { export::markdown(&d, &title, base, &ids) } else { export::html(&d, &title, base, &ids, false) };
        config::write_atomic(&dir.join(name), body).map_err(|e| e.to_string())?;
    }
    Ok(dir.join(&pages[0].1))
}

/// The site folder DIR (`publish_dir`) is set, absolute, has no `..` and isn't inside the notes, data or config folders.
fn publish_dest(dir: &Path, forbidden: &[PathBuf]) -> R<()> {
    if dir.as_os_str().is_empty() {
        return Err("Set a publish folder first (Settings → Folders)".into());
    }
    if !dir.is_absolute() || dir.components().any(|c| c == Component::ParentDir) || forbidden.iter().any(|r| dir.starts_with(r)) {
        return Err(format!("{} must be an absolute folder outside the notes, data and config folders", dir.display()));
    }
    Ok(())
}

/// Publish the notes tagged `publish_tag` as a static site in `publish_dir` (see export::publish, #1037).
/// Returns its index page and the number of notes.
#[tauri::command(async)]
fn publish_site(s: State<App>) -> R<(PathBuf, usize)> {
    let c = s.cfg();
    let dir = config::expand(&c.publish_dir);
    publish_dest(&dir, &[c.notes(), c.data(), s.cfg_path.parent().unwrap().to_path_buf()])?;
    let files = s.files();
    let files: Vec<&org::OrgFile> = files.iter().map(|f| &**f).collect();
    let n = export::publish(&dir, &c.notes(), &files, &c.publish_tag, &s.kw(), page_bib(&s), |f| expand(&s, &f.path, &f.text))?;
    Ok((dir.join("index.html"), n))
}

/// The time report for START..END as an HTML page in export_dir; PRINT opens the print dialog.
#[tauri::command]
fn export_report(s: State<App>, start: String, end: String, print: bool, overwrite: Option<bool>) -> R<PathBuf> {
    let tc = s.tc();
    let (start, end) = (date(&start)?, date(&end)?);
    let leave: Vec<_> = tc.leave().into_iter().map(|x| x.1).collect();
    let org = timeclock::weekly_report(&tc.sessions(), &tc.load_projects()?, (&leave, &tc.leave_codes()?), &tc.cal, start, end, &s.profile());
    let html = export::html(&export::parse(&org, &s.kw()), "Time report", Path::new(""), &export::Ids::new(), print);
    write_export(&s, &format!("time_report_{}_{start}_{end}.html", s.profile().to_lowercase()), html, overwrite)
}

/// Open an exported file with its default app (only files in export_dir or a folder in it, or in publish_dir).
#[tauri::command]
fn export_open(app: AppHandle, s: State<App>, path: PathBuf) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    let (dir, site) = (config::expand(&s.cfg().export_dir), config::expand(&s.cfg().publish_dir));
    let parent = path.parent();
    let site = !site.as_os_str().is_empty() && parent == Some(site.as_path());
    if path.components().any(|c| c == std::path::Component::ParentDir) || !(site || parent == Some(dir.as_path()) || parent.and_then(Path::parent) == Some(dir.as_path())) {
        return Err(format!("{} is not in the export folder", path.display()));
    }
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn tc_switch_profile(s: State<App>, name: String) -> R<String> {
    if !s.cfg().profiles.contains(&name) {
        return Err(format!("unknown profile {name}"));
    }
    if name == s.profile() {
        return Ok(format!("Already on {name}"));
    }
    if s.tc().locked(|tc| tc.clock_out(&format!("Auto-clockout (Switched to {name} profile)")))? {
        s.backup();
    }
    *s.profile.lock().unwrap() = name.clone();
    let _ = std::fs::create_dir_all(s.cfg().data());
    std::fs::write(s.profile_file(), &name).map_err(|e| e.to_string())?;
    Ok(format!("🔄 Profile switched to: {name}"))
}

#[tauri::command]
fn tc_import(s: State<App>, dir: String) -> R<String> {
    let n = s.tc().locked(|tc| tc.import_emacs(&config::expand(&dir), &s.profile()))?;
    Ok(format!("Imported {n} events into {}", s.profile()))
}

#[tauri::command(async)]
fn backup_now(s: State<App>) -> String {
    s.backup();
    backup::last_failure().map_or("☁ Backup done.".into(), |f| format!("⚠ Backup failed: {f}"))
}

/// Rewrite the calendar feed if it's enabled and changed (unchanged, so no watcher loop).
fn write_calendar(app: &AppHandle) {
    let s = app.state::<App>();
    let c = s.cfg();
    if c.calendar_file.is_empty() {
        return;
    }
    let path = config::expand(&c.calendar_file);
    let text = ics::feed(&s.files(), &s.kw());
    if std::fs::read_to_string(&path).ok().as_deref() != Some(&text) {
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("calendar {}: {e}", path.display());
        }
    }
}

/// Quick capture: show the new-task form, telling the frontend whether the window was hidden.
pub(crate) fn capture(app: &AppHandle) {
    let hidden = app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true));
    tray::show(app);
    let _ = app.emit("capture", json!({ "hidden": hidden }));
}

/// Existing files named in ARGS (after the program name), as absolute paths with `..`/`.` folded
/// away as text (check_in compares as written, so no canonicalize) and an optional `:LINE` suffix;
/// relative ones resolve against CWD. Flags are skipped.
fn open_args(args: &[String], cwd: &Path) -> Vec<(PathBuf, Option<u32>)> {
    let norm = |a: &str| {
        let mut o = PathBuf::new();
        for c in cwd.join(a).components() {
            match c {
                Component::ParentDir => drop(o.pop()),
                Component::CurDir => {}
                c => o.push(c),
            }
        }
        o
    };
    args.iter().skip(1).filter(|a| !a.starts_with('-')).filter_map(|a| {
        let p = norm(a);
        if p.is_file() {
            return Some((p, None));
        }
        let (f, l) = a.rsplit_once(':')?;
        let p = norm(f);
        p.is_file().then(|| (p, l.parse().ok()))
    }).collect()
}

/// The files in ARGS for the frontend; ones outside the allowed dirs are flagged `ok: false`.
fn open_paths(app: &AppHandle, args: &[String], cwd: &Path) -> Vec<Value> {
    let s = app.state::<App>();
    open_args(args, cwd).into_iter().map(|(p, line)| json!({ "path": p, "line": line, "ok": s.check(&p).is_ok() })).collect()
}

/// A `margin://` link (#1630): `open?file=REL[&line=N]` (N 1-based) or `open?id=ID`.
#[derive(Debug, PartialEq)]
enum Deep {
    File(String, Option<u32>),
    Id(String),
    /// `capture?[template=KEY][&url=][&title=][&body=]` (#1631): the capture flow with a prefill.
    Capture { template: Option<String>, url: String, title: String, body: String },
}

/// Longest prefill field kept from a link (bytes, cut at a char boundary).
const DEEP_CAP: usize = 8192;

/// Percent-decodes S (`+` stays a plus); a stray `%` or a non-UTF-8 result is an error.
fn pct_decode(s: &str) -> R<String> {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            let h = b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit)).ok_or_else(|| format!("bad %-escape in {s}"))?;
            o.push(u8::from_str_radix(std::str::from_utf8(h).unwrap(), 16).unwrap());
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(o).map_err(|_| format!("bad %-escape in {s}"))
}

fn parse_deeplink(url: &str) -> R<Deep> {
    let rest = url.strip_prefix("margin://").ok_or_else(|| format!("not a margin:// link: {url}"))?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (route, q) = rest.split_once('?').unwrap_or((rest, ""));
    let route = route.trim_end_matches('/');
    if route == "capture" {
        let (mut template, mut url, mut title, mut body) = (None, String::new(), String::new(), String::new());
        for kv in q.split('&').filter(|s| !s.is_empty()) {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            let mut v = pct_decode(v)?.replace("\r\n", "\n");
            v.truncate((0..=DEEP_CAP).rev().find(|&i| v.is_char_boundary(i)).unwrap_or(0));
            match k {
                "template" if !v.is_empty() => template = Some(v),
                "url" => url = v,
                "title" => title = v,
                "body" => body = v,
                _ => {}
            }
        }
        return Ok(Deep::Capture { template, url, title, body });
    }
    if route != "open" {
        return Err(format!("unknown margin:// link: {route}"));
    }
    let (mut file, mut line, mut id) = (None, None, None);
    for kv in q.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let v = pct_decode(v)?;
        match k {
            "file" => file = Some(v),
            "line" => line = Some(v.parse::<u32>().map_err(|_| format!("bad line in margin:// link: {v}"))?),
            "id" => id = Some(v),
            _ => {}
        }
    }
    match (file, id) {
        (Some(f), None) if !f.is_empty() => Ok(Deep::File(f, line)),
        (None, Some(i)) if !i.is_empty() => Ok(Deep::Id(i)),
        _ => Err("margin://open needs file= or id=".into()),
    }
}

/// D for the frontend's openPaths: `{id}` (resolved there like an `id:` link), or an existing note
/// under NOTES; `file` is relative to NOTES, never absolute and never with `..`.
fn deeplink_target(notes: &Path, d: Deep) -> R<Value> {
    let (f, line) = match d {
        Deep::Id(id) => return Ok(json!({ "id": id })),
        Deep::Capture { template, url, title, body } => return Ok(json!({ "capture": { "template": template, "url": url, "title": title, "body": body } })),
        Deep::File(f, line) => (f, line),
    };
    let rel = Path::new(&f);
    if rel.has_root() || rel.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir)) {
        return Err(format!("margin:// links open notes by their path in the notes folder, not {f}"));
    }
    let p = rel.components().fold(notes.to_path_buf(), |p, c| if let Component::Normal(c) = c { p.join(c) } else { p });
    in_notes(notes, &p)?;
    if !p.is_file() {
        return Err(format!("No note {f}"));
    }
    Ok(json!({ "path": p, "line": line.map(|l| l.saturating_sub(1)), "ok": true }))
}

/// Targets that arrived before the frontend pulled take_open_paths; None once it has.
static PENDING_OPEN: Mutex<Option<Vec<Value>>> = Mutex::new(Some(vec![]));

/// Opens margin:// URLS: shows the window and hands the targets (a bad link is `{error}`) to the
/// frontend, or keeps them for take_open_paths on a cold start.
fn open_deeplinks(app: &AppHandle, urls: &[String]) {
    if urls.is_empty() {
        return;
    }
    let notes = app.state::<App>().cfg().notes();
    let v: Vec<Value> = urls.iter().map(|u| parse_deeplink(u).and_then(|d| deeplink_target(&notes, d)).unwrap_or_else(|e| json!({ "error": e }))).collect();
    tray::show(app);
    match PENDING_OPEN.lock().unwrap().as_mut() {
        Some(q) => q.extend(v),
        None => drop(app.emit("open-path", v)),
    }
}

/// Files named on the command line of the first launch and margin:// links that came before the
/// frontend was ready, once (the frontend pulls them on mount).
#[tauri::command]
fn take_open_paths(app: AppHandle) -> Vec<Value> {
    let Some(q) = PENDING_OPEN.lock().unwrap().take() else { return vec![] };
    let args: Vec<String> = std::env::args().collect();
    let mut v = std::env::current_dir().map(|d| open_paths(&app, &args, &d)).unwrap_or_default();
    v.extend(q);
    v
}

/// `margin --mcp`: the read-only MCP server on stdin/stdout (#929), without starting the app.
pub fn mcp() {
    let (Some(cfg), Some(local)) = (mcp::config_path(), mcp::local_data_dir()) else { return eprintln!("margin --mcp: can't find the config folder") };
    mcp::serve(&mcp::Ctx::new(cfg, local));
}

/// The command that starts this binary as an MCP server, for the settings snippet (an AppImage
/// itself, not its temporary mount).
#[tauri::command]
fn mcp_command() -> R<String> {
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).map_or_else(std::env::current_exe, Ok).map_err(|e| e.to_string())?;
    Ok(format!("claude mcp add margin -- \"{}\" --mcp", exe.display()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // A second launch hands over to the running app; `margin --capture` is the
        // quick-capture hook for desktops where global shortcuts don't work (Wayland).
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let files = open_paths(app, &args, Path::new(&cwd));
            if args.iter().any(|a| a == "--capture") {
                capture(app)
            } else {
                tray::show(app)
            }
            if !files.is_empty() {
                let _ = app.emit("open-path", files);
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            let cfg_path = app.path().app_config_dir()?.join("config.toml");
            let (cfg, cfg_error) = match Config::load_or_create(&cfg_path) {
                Ok(c) => (c, None),
                Err(e) => {
                    eprintln!("{e}; using defaults");
                    (Config::default(), Some(e))
                }
            };
            let profile = saved_profile(&cfg);
            org::set_week_start(cfg.week_start());
            app.manage(App { cfg_path, cfg: Mutex::new(cfg), cfg_error: Mutex::new(cfg_error), profile: Mutex::new(profile), cache: Default::default(), watcher: Mutex::new(None), semantic: Mutex::new(None), crypt: Mutex::new(None) });
            watch(app.handle());
            {
                // margin:// links: macOS sends them as events (cold start too); Linux/Windows pass them
                // as the only argument, which the plugin read before this listener existed.
                use tauri_plugin_deep_link::DeepLinkExt;
                let h = app.handle().clone();
                app.deep_link().on_open_url(move |e| open_deeplinks(&h, &e.urls().iter().map(|u| u.to_string()).collect::<Vec<_>>()));
                #[cfg(not(target_os = "macos"))]
                if let Ok(Some(u)) = app.deep_link().get_current() {
                    open_deeplinks(app.handle(), &u.iter().map(|u| u.to_string()).collect::<Vec<_>>());
                }
                // An AppImage gets no .desktop MimeType when "installed", so register the scheme at runtime.
                #[cfg(target_os = "linux")]
                if std::env::var_os("APPIMAGE").is_some() {
                    if let Err(e) = app.deep_link().register_all() {
                        eprintln!("margin:// scheme: {e}");
                    }
                }
            }
            {
                let c = app.state::<App>().cfg();
                apply_spellcheck(app.handle(), c.spellcheck, &c.spellcheck_languages);
            }
            write_calendar(app.handle());
            tray::setup(app.handle())?;
            #[cfg(target_os = "macos")]
            quit::app_menu(app.handle())?;
            app.handle().plugin(tauri_plugin_notification::init())?;
            remind::start(app.handle());
            let h = app.handle().clone();
            backup::start(move || h.state::<App>().cfg().data());
            #[cfg(desktop)]
            {
                idle::start(app.handle());
                watcher::start(app.handle());
                use tauri_plugin_global_shortcut::ShortcutState;
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new()
                        .with_handler(|app, _, ev| {
                            if ev.state == ShortcutState::Pressed {
                                capture(app)
                            }
                        })
                        .build(),
                )?;
                if let Err(e) = rebind_capture(app.handle(), "", &app.state::<App>().cfg().capture_shortcut) {
                    eprintln!("{e}");
                }
            }
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let WindowEvent::Focused(true) = ev {
                backup::sync_soon(w.app_handle().state::<App>().cfg().data()); // pick up another machine's time
            }
            if let WindowEvent::CloseRequested { api, .. } = ev {
                let app = w.app_handle();
                if app.state::<App>().cfg().close_to_tray && tray::tracking(app) {
                    api.prevent_close();
                    let _ = w.hide();
                    idle::forget(app); // hidden to the tray: forget the passphrase and the decrypted tabs
                } else if !quit::confirmed() {
                    // A real close: the webview holding unsaved edits goes with it, so ask first (#281).
                    api.prevent_close();
                    quit::ask(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            watcher::gnome_extension, watcher::screen_recording, remind::remind_snooze,
            config, config_recreate, tutorial, list_init_scripts, write_init_types, list_looks, read_look, update_check, reload_config, save_view, setup, save_config, list_files, read_file, file_exists, write_file, attach_file, attach_bytes, md_import, highlights_import, task_import, path_complete, unused_attachments, trash_attachments,
            agenda, overdue_scheduled, todos, habit_overview, search_todos, org_heading, org_edit, org_sort, org_planning, read_date, date_stamp, read_past_date, org_context,
            take_open_paths, org_targets, org_tags, drill_cards, metric_trend, org_refile, org_refile_many, org_archive_many, org_refile_same, org_refile_same_many, org_refile_copy, org_refile_copy_same, org_clone, note_extract, note_duplicate, crypt_lock, crypt_unlock, crypt_rekey, crypt_relock, crypt_remove, crypt_forget, idle::idle_has_source, org_archive, org_archive_done, capture_insert, ledger_add, ledger_month, ledger_week, ledger_month_review, ledger_year, ledger_projects, ledger_csv, ledger_import_preview, ledger_import, ledger_accept, ledger_accept_all, ledger_recurring, ledger_recurring_file, ledger_recurring_mark, capture_path, meeting_events, meeting_note, capture_templates, note_templates, template_prompts, capture_template, task_entry, date_preview, tc_dashboard, tc_project_hours, expected_hours_for,
            notes_new, note_titles, notes_nodes, notes_backlinks, retitle_candidates, retitle_links, rename_note, move_note, merge_note, trash_note, trashed_notes, restore_note, notes_search, notes_occur, notes_graph, notes_orphans, notes_broken_links, notes_web_links, notes_crypt_unlocked, org_stuck, org_goals, notes_recent, notes_stale, note_history, note_version, transclude_text, include_text, notes_tags, notes_tagged, tag_rename, tag_renames, notes_replace, tag_rename_undo, retag_queries, person_view, people_last, waiting_for, inbox_count, inbox_entries, notes_unlinked, notes_ensure_id, notes_heading_id, org_blockers, org_blocked_at,
            tc_status, tc_leave_time, tc_projects, tc_invoice, tc_save_project, tc_suggestions, tc_in, tc_out, tc_idle, tc_out_at, tc_break, tc_resume, tc_in_last, tc_adjust,
            tc_sessions_on, tc_rhythm, tc_activity, activity_counts, tc_edit_session, tc_add_session, tc_rename_task, tc_leave_add, tc_leave_remove, tc_leave_codes, tc_save_leave_code,activity_suggestions, activity_dismiss, activity_learn, activity_rules_list, activity_rules_delete, ai_note_prompt, ai_day_prompt, ai_draft, ai_retrieve, ai_excluded, mcp_command, ai_chat, ai_draft_cancel, ai_models, ai_embed_local, ai_set, ai_download, ai_download_cancel, ai_model_delete, ai_index_status, ai_index_rebuild, semantic_search, ai_related, tc_report, tc_clocktable, tasks_block, columnview_block, tc_csv, tc_switch_profile, tc_import, backup_now,
            export_note, export_markdown, export_html_fragment, export_linked, publish_site, export_report, export_open, quit::quit_reply, weblink::fetch_title, weblink::link_status, fetch_feeds, feeds_opml, mark_feeds_seen, feeds_last, babel::babel_run, babel::babel_tangle, babel::babel_file, babel::babel_write_file,bib::bib_entries
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, ev| {
            // Replaces kill-emacs-hook: commit on exit.
            match ev {
                RunEvent::ExitRequested { code, api, .. } if !quit::exit_allowed(code, quit::confirmed()) => {
                    api.prevent_exit();
                    quit::ask(app)
                }
                RunEvent::ExitRequested { .. } => {
                    watcher::flush(&app.state::<App>().cfg().data().join("activity"));
                    app.state::<App>().backup()
                }
                RunEvent::Exit => ai::unload(),
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => tray::show(app), // dock icon click after hiding to tray
                _ => {}
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn looks() {
        for n in ["mine", "my look", "x.y"] {
            assert!(super::look_ok(n), "{n}");
        }
        for n in ["", "..", "../x", "a/b", "a\\b", ".hidden", "c:x"] {
            assert!(!super::look_ok(n), "{n}");
        }
        let d = std::env::temp_dir().join(format!("margin-looks-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub.css")).unwrap();
        for f in ["zed.css", "mine.css", "retro.css", "emacs.css", "classic.css", "notes.txt", ".hidden.css"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        assert_eq!(super::looks_in(&d), ["mine", "zed"]);
        assert!(super::looks_in(&d.join("missing")).is_empty());
        std::fs::write(d.join("b.js"), "2").unwrap();
        std::fs::write(d.join("a.js"), "1").unwrap();
        std::fs::write(d.join("a.ts"), "3").unwrap();
        std::fs::write(d.join("margin.d.ts"), "").unwrap();
        let v = super::init_scripts_in(&d);
        let names: Vec<_> = v.iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert_eq!((names, v[2]["text"].as_str()), (vec!["a.js", "a.ts", "b.js"], Some("2")));
        assert!(super::init_scripts_in(&d.join("missing")).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn path_complete() {
        use super::path_completions as pc;
        let d = std::env::temp_dir().join(format!("margin-path-complete-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Todo")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        for f in ["todo.txt", "tasks.csv", ".hidden"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let (p, s) = (format!("{}/", d.display()), std::path::MAIN_SEPARATOR);
        assert_eq!(pc(&format!("{p}to"), false), [format!("{p}Todo{s}"), format!("{p}todo.txt")]);
        assert_eq!(pc(&p, false), [format!("{p}Todo{s}"), format!("{p}tasks.csv"), format!("{p}todo.txt")]);
        assert_eq!(pc(&p, true), [format!("{p}Todo{s}")]);
        assert_eq!(pc(&format!("{p}."), false), [format!("{p}.git{s}"), format!("{p}.hidden")]);
        assert!(pc(&format!("{p}missing/x"), false).is_empty());
        assert!(pc("todo", false).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
        if let Some(home) = std::env::home_dir().filter(|h| h.is_dir()) {
            let all = pc("~", false);
            assert!(all.iter().all(|x| x.starts_with("~/")), "{all:?}");
            assert_eq!(all.len(), std::fs::read_dir(home).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count().min(200));
        }
    }

    #[test]
    fn init_types_written_once() {
        let d = std::env::temp_dir().join(format!("margin-init-types-{}", std::process::id())).join("init");
        assert!(super::write_init_types_in(&d, "a").unwrap());
        assert!(!super::write_init_types_in(&d, "b").unwrap());
        assert_eq!(std::fs::read_to_string(d.join("margin.d.ts")).unwrap(), "a");
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }

    use super::*;

    #[test]
    fn note_templates_scan_org_files_sorted() {
        let d = std::env::temp_dir().join(format!("margin-note-tpl-{}", std::process::id()));
        let t = d.join("notes");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("project.org"), "#+title: Project\n* Goal\n%?\n").unwrap();
        std::fs::write(t.join("book.org"), "* Highlights\n").unwrap();
        std::fs::write(t.join("readme.txt"), "not a template").unwrap();
        let v = template_files(Some(t));
        assert_eq!(v.iter().map(|t| (t.name.as_str(), t.body.as_str())).collect::<Vec<_>>(), [("book", "* Highlights\n"), ("Project", "* Goal\n%?\n")]);
        assert!(template_files(Some(d.join("missing"))).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn new_note_from_template_returns_cursor_line() {
        let d = std::env::temp_dir().join(format!("margin-note-new-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let body = org::expand_template("* Goal %^{Goal}\n* Next\n- \n%?\n* Log\n", timeclock::now(), "", ("", ""), |p| format!("<{p}>"));
        let n = new_note_at_cursor(&d, "Proj".into(), &body).unwrap();
        let text = std::fs::read_to_string(&n.path).unwrap();
        assert!(text.ends_with("#+title: Proj\n\n* Goal <Goal>\n* Next\n- \n\n* Log\n"), "{text}");
        assert_eq!(text.lines().nth(n.line), Some(""));
        assert_eq!(text.lines().nth(n.line - 1), Some("- "));
        assert_eq!(new_note_at_cursor(&d, "Plain".into(), "").unwrap().line, 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn crypt_lock_writes_only_ciphertext() {
        let d = std::env::temp_dir().join(format!("margin-crypt-lock-{}", std::process::id()));
        let (local, notes) = (d.join("local"), d.join("notes"));
        std::fs::create_dir_all(&notes).unwrap();
        let f = notes.join("v.org");
        let kw = org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into()] };
        let orig = "* Open\nfine\n* Vault\nsecret words\n";
        std::fs::write(&f, orig).unwrap();
        // The disk moved on since the tab last saw it: nothing is written.
        assert_eq!(crypt_lock_in(&local, &f, orig, 2, "older", "pw", &kw).unwrap_err(), "changed-on-disk");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), orig);
        assert!(!crypt::backup_path(&local, &f).exists());
        let (new, bk) = crypt_lock_in(&local, &f, orig, 2, orig, "pw", &kw).unwrap();
        let disk = std::fs::read_to_string(&f).unwrap();
        assert_eq!(disk, new);
        assert!(!disk.contains("secret") && disk.contains("* Vault :crypt:\n-----BEGIN MARGIN ENCRYPTED-----"));
        // The pre-encryption copy is outside the notes folder, and unlocking the disk text gets the body back.
        let bk = bk.unwrap();
        assert!(bk.starts_with(&local) && !bk.starts_with(&notes));
        assert_eq!(std::fs::read_to_string(&bk).unwrap(), orig);
        assert_eq!(crypt::unlock(&disk, 2, "pw").unwrap(), "secret words\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crypt_rekey_keeps_file_on_wrong_pass() {
        let d = std::env::temp_dir().join(format!("margin-crypt-rekey-{}", std::process::id()));
        let (local, notes) = (d.join("local"), d.join("notes"));
        std::fs::create_dir_all(&notes).unwrap();
        let f = notes.join("v.org");
        let kw = org::Kw { todo: vec![], done: vec![] };
        let orig = "* Vault\nsecret words\n";
        std::fs::write(&f, orig).unwrap();
        let (locked, _) = crypt_lock_in(&local, &f, orig, 0, orig, "old", &kw).unwrap();
        assert_eq!(crypt_rekey_in(&f, &locked, 0, &locked, "bad", "new").unwrap_err(), "wrong passphrase or tampered block");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), locked);
        assert_eq!(crypt_rekey_in(&f, &locked, 0, "older", "old", "new").unwrap_err(), "changed-on-disk");
        let (out, bk) = crypt_rekey_in(&f, &locked, 0, &locked, "old", "new").unwrap();
        assert!(bk.is_none());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), out);
        assert_eq!(crypt::unlock(&out, 0, "new").unwrap(), "secret words\n");
        assert!(crypt::unlock(&out, 0, "old").is_err());
        // Rekeying a file with no backup yet must not put ciphertext in the slot.
        let (f2, pre) = (notes.join("w.org"), "* A\nfirst\n* B\nsecond\n");
        std::fs::write(&f2, pre).unwrap();
        let (l2, _) = crypt_lock_in(&d.join("other"), &f2, pre, 0, pre, "old", &kw).unwrap();
        std::fs::write(&f2, &l2).unwrap();
        let (r2, bk2) = crypt_rekey_in(&f2, &l2, 0, &l2, "old", "new").unwrap();
        assert!(bk2.is_none() && !crypt::backup_path(&local, &f2).exists());
        let (_, bk3) = crypt_lock_in(&local, &f2, &r2, r2.lines().position(|l| l == "* B").unwrap(), &r2, "p", &kw).unwrap();
        assert!(bk3.is_some());
        assert_eq!(std::fs::read_to_string(crypt::backup_path(&local, &f2)).unwrap(), r2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crypt_relock_writes_only_ciphertext() {
        let d = std::env::temp_dir().join(format!("margin-crypt-relock-{}", std::process::id()));
        let (local, notes) = (d.join("local"), d.join("notes"));
        std::fs::create_dir_all(&notes).unwrap();
        let f = notes.join("v.org");
        let orig = "* Vault\nsecret words\n* Open\nplain\n";
        std::fs::write(&f, orig).unwrap();
        let (locked, _) = crypt_lock_in(&local, &f, orig, 0, orig, "pw", &org::Kw { todo: vec![], done: vec![] }).unwrap();
        let bk = std::fs::read_to_string(crypt::backup_path(&local, &f)).unwrap();
        // Changed on disk, a stale PREV or a wrong pass: the file stays as it was.
        assert_eq!(crypt_relock_in(&f, &locked, 0, "older", "secret words\n", "edited\n", "pw").unwrap_err(), "changed-on-disk");
        assert!(crypt_relock_in(&f, &locked, 0, &locked, "other\n", "edited\n", "pw").is_err());
        assert!(crypt_relock_in(&f, &locked, 0, &locked, "secret words\n", "edited\n", "bad").is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), locked);
        let out = crypt_relock_in(&f, &locked, 0, &locked, "secret words\n", "edited words\n", "pw").unwrap();
        let disk = std::fs::read_to_string(&f).unwrap();
        assert!(disk == out && !disk.contains("edited") && !disk.contains("secret") && disk.ends_with("* Open\nplain\n"));
        assert_eq!(crypt::unlock(&disk, 0, "pw").unwrap(), "edited words\n");
        assert_eq!(std::fs::read_to_string(crypt::backup_path(&local, &f)).unwrap(), bk); // the backup slot is untouched
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crypt_remove_writes_plaintext_back() {
        let d = std::env::temp_dir().join(format!("margin-crypt-remove-{}", std::process::id()));
        let notes = d.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        let f = notes.join("v.org");
        let kw = org::Kw { todo: vec![], done: vec![] };
        let orig = "* Vault :work:\nsecret words\n* Open\nplain\n";
        std::fs::write(&f, orig).unwrap();
        let (locked, _) = crypt_lock_in(&d.join("local"), &f, orig, 0, orig, "pw", &kw).unwrap();
        // A wrong passphrase or a note changed on disk: the file stays byte-identical.
        assert_eq!(crypt_remove_in(&f, &locked, 0, &locked, "bad", &kw).unwrap_err(), "wrong passphrase or tampered block");
        assert_eq!(crypt_remove_in(&f, &locked, 0, "older", "pw", &kw).unwrap_err(), "changed-on-disk");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), locked);
        let out = crypt_remove_in(&f, &locked, 0, &locked, "pw", &kw).unwrap();
        assert_eq!((out.as_str(), std::fs::read_to_string(&f).unwrap().as_str()), (orig, orig));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn crypt_pass_cache() {
        let slot: PassSlot = Mutex::new(None);
        assert_eq!(crypt_pass(&slot, None, 10).unwrap_err(), "passphrase-needed");
        assert_eq!(crypt_pass(&slot, Some("a".into()), 10).unwrap(), "a");
        assert!(crypt_pass(&slot, None, 10).is_err()); // only a pass that worked is remembered
        crypt_remember(&slot, "a".into());
        assert_eq!(crypt_pass(&slot, Some(String::new()), 10).unwrap(), "a");
        // Unused past the idle threshold: dropped.
        *slot.lock().unwrap() = Some(("a".into(), std::time::Instant::now() - std::time::Duration::from_secs(601)));
        assert!(crypt_pass(&slot, None, 10).is_err());
        assert!(slot.lock().unwrap().is_none());
    }

    #[test]
    fn index_status_falls_back_to_last_counts_while_busy() {
        let slot = Mutex::new(());
        let _held = slot.lock().unwrap();
        // Busy slot: no wait, the last counts and running come through.
        let live = slot.try_lock().ok().map(|_| (1, 2));
        let v = index_status(live, (7, 40), 99, true, "");
        assert_eq!((v["notes"].as_u64(), v["sections"].as_u64(), v["running"].as_bool()), (Some(7), Some(40), Some(true)));
        assert_eq!(index_status(Some((1, 2)), (7, 40), 99, false, "e")["sections"], 2);
    }

    #[test]
    fn semantic_model_says_why_not() {
        let mut c = Config::default();
        assert!(semantic_model(&c).unwrap_err().contains("is off"));
        c.ai_semantic = true;
        assert_eq!(semantic_model(&c), Ok("nomic-embed-text"));
        assert_eq!(embed_backend(&c), ai::Backend::Ollama);
        // Ollama chat with the built-in embedder (#1148).
        c.ai_embed_model = format!(" {} ", ai::EMBED_MODELS[0].id);
        assert_eq!((semantic_model(&c), embed_backend(&c)), (Ok(ai::EMBED_MODELS[0].id), ai::Backend::Embedded));
        c.ai_embed_model = " ".into();
        assert!(semantic_model(&c).unwrap_err().contains("embedding model"));
        // The built-in drafts backend ignores ai_embed_model.
        c.ai_backend = ai::Backend::Embedded;
        assert_eq!((semantic_model(&c), embed_backend(&c)), (Ok(ai::EMBED_MODELS[0].id), ai::Backend::Embedded));
        c.ai_embed_model = "nomic-embed-text".into();
        assert_eq!(semantic_model(&c), Ok(ai::EMBED_MODELS[0].id));
    }

    #[test]
    fn semantic_ready_needs_the_builtin_model() {
        let dir = Path::new("/nonexistent");
        let mut c = Config { ai_semantic: true, ..Config::default() };
        assert_eq!(semantic_ready(&c, dir), Ok("nomic-embed-text"));
        let not_here = |c: &Config| {
            let err = semantic_ready(c, dir).unwrap_err();
            assert!(err.contains(if ai::RUNS { "Semantic index" } else { "can't run" }), "{err}");
        };
        c.ai_embed_model = ai::EMBED_MODELS[0].id.into();
        not_here(&c);
        c.ai_embed_model = "nomic-embed-text".into();
        c.ai_backend = ai::Backend::Embedded;
        not_here(&c);
    }

    #[test]
    fn retag_queries_maps_each_query() {
        let q = vec!["tag:Old due:<7d".into(), "-tag:old".into(), "tag:other".into()];
        assert_eq!(retag_queries(q, "old".into(), "new".into()), vec![Some("tag:new due:<7d".into()), Some("-tag:new".into()), None]);
    }

    #[test]
    fn person_view_lists_open_tagged_tasks_and_mentions() {
        let kw = org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into()] };
        let doc = "#+title: W\n* Project :@anna:\n** TODO Inherited\n* TODO Call @Anna\n* TODO Mail bob@anna.se\n* DONE Paid @anna\nnotes for @anna\n";
        let files = [Arc::new(org::parse(Path::new("/n/w.org"), doc, &kw))];
        let (tasks, notes) = person(&files, Path::new("/n"), &kw, "Anna");
        let mut t: Vec<_> = tasks.iter().map(|i| i.title.as_str()).collect();
        t.sort();
        assert_eq!(t, ["Call @Anna", "Inherited"]);
        assert_eq!(notes.iter().map(|m| m.line).collect::<Vec<_>>(), [1, 6]);
        assert_eq!(person(&files, Path::new("/n"), &kw, "@").0.len(), 0);
    }

    #[test]
    fn last_contacts_takes_latest_of_journal_notes_done_tasks_and_payments() {
        let kw = org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into()] };
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let f = |p: &str, t: &str| Arc::new(org::parse(Path::new(p), t, &kw));
        let files = [
            f("/n/daily/2026-09-19.org", "Lunch with @Anna and @bo.\n* TODO Call @bo\n"),
            f("/n/work.org", "* Project :@anna:\n* DONE Sent deck to @Bo\nCLOSED: [2026-10-01 Thu 10:00]\n* TODO Open @cy\nmail cy@anna.se\n"),
            f("/n/old.org", "* DONE Ancient\nCLOSED: [2026-01-01 Thu]\n:PROPERTIES:\n:END:\n"),
            f("/n/.trash/t.org", "@anna in the trash\n"),
        ];
        // Daily files by name, the rest by "mtime": work.org last changed 2026-08-01.
        let day = |o: &org::OrgFile| if o.path.starts_with("/n/daily") { Some((d("2026-09-19"), "journal")) } else { Some((d("2026-08-01"), "note")) };
        let names: Vec<String> = ["anna", "@Bo", "cy", "dan", "ed"].map(String::from).into();
        let c = last_contacts(&files, Path::new("/n"), &kw, &names, day, &[("ed".into(), d("2026-07-07")), ("Anna".into(), d("2026-05-05"))]);
        assert_eq!(c.get("anna"), Some(&(d("2026-09-19"), "journal")));
        assert_eq!(c.get("bo"), Some(&(d("2026-10-01"), "task")));
        assert_eq!(c.get("ed"), Some(&(d("2026-07-07"), "ledger")));
        assert_eq!((c.get("cy"), c.get("dan")), (None, None)); // only an open task and an email address; never mentioned
        assert!(last_contacts(&files, Path::new("/n"), &kw, &["@".into()], day, &[]).is_empty());
        // A later mtime never beats a dated source; without one it is the fallback, but a heading tag alone is no contact.
        let late = |o: &org::OrgFile| if o.path.starts_with("/n/daily") { Some((d("2026-09-19"), "journal")) } else { Some((d("2026-11-01"), "note")) };
        let names: Vec<String> = ["anna", "bo", "fay", "gus"].map(String::from).into();
        let more = [files[0].clone(), files[1].clone(), f("/n/m.org", "Met @fay today\n* Notes :@gus:\n")];
        let c = last_contacts(&more, Path::new("/n"), &kw, &names, late, &[]);
        assert_eq!(c.get("anna"), Some(&(d("2026-09-19"), "journal")));
        assert_eq!(c.get("bo"), Some(&(d("2026-10-01"), "task")));
        assert_eq!(c.get("fay"), Some(&(d("2026-11-01"), "note")));
        assert_eq!(c.get("gus"), None);
    }

    #[test]
    fn activity_tally_counts_closed_notes_and_habits() {
        let kw = org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into()] };
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let doc = "* DONE A\nCLOSED: [2026-03-02 Mon 10:00]\n* DONE B\nCLOSED: [2026-03-02 Mon 18:00]\n* DONE C\nCLOSED: [2026-03-03 Tue]\n\
                   * DONE Old\nCLOSED: [2024-12-31 Tue]\n\
                   * TODO H\nSCHEDULED: <2026-03-04 Wed .+1d>\n:PROPERTIES:\n:STYLE: habit\n:END:\n:LOGBOOK:\n\
                   - State \"DONE\"       from \"TODO\"       [2026-03-02 Mon 08:00]\n- State \"DONE\"       from \"TODO\"       [2026-03-02 Mon 20:00]\n\
                   - State \"DONE\"       from \"TODO\"       [2026-03-03 Tue]\n:END:\n\
                   * TODO Repeat\nSCHEDULED: <2026-03-04 Wed .+1d>\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-03-02 Mon]\n:END:\n";
        let files = [Arc::new(org::parse(Path::new("/n/a.org"), doc, &kw)), Arc::new(org::parse(Path::new("/n/b.org"), "x\n", &kw)),
                     Arc::new(org::parse(Path::new("/n/.trash/t.org"), "* DONE T\nCLOSED: [2026-03-02 Mon]\n", &kw))];
        let c = activity_tally(&files, |_| Some(d("2026-03-02")), d("2025-01-01"), d("2026-12-31"));
        assert_eq!(c.closed, DayCounts::from([(d("2026-03-02"), 2), (d("2026-03-03"), 1)]));
        assert_eq!(c.notes, DayCounts::from([(d("2026-03-02"), 2)]));
        assert_eq!(c.habits, DayCounts::from([(d("2026-03-02"), 1), (d("2026-03-03"), 1)]));
        assert!(activity_tally(&files, |_| None, d("2025-01-01"), d("2025-12-31")).closed.is_empty());
    }

    #[test]
    fn month_range_covers_calendar_month() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(month_range(Some(d(2024, 2, 10)), d(2024, 3, 5)), (d(2024, 2, 1), d(2024, 2, 29))); // leap Feb
        assert_eq!(month_range(Some(d(2025, 12, 31)), d(2026, 1, 1)), (d(2025, 12, 1), d(2025, 12, 31))); // Dec rollover
        assert_eq!(month_range(None, d(2026, 10, 21)), (d(2026, 10, 1), d(2026, 10, 31)));
    }

    #[test]
    fn recent_notes_newest_first_limited_without_trash() {
        let root = Path::new("/n");
        let it = |p: &str, t| (PathBuf::from(p), String::new(), t);
        let v = vec![it("/n/a.org", 10), it("/n/.trash/x.org", 99), it("/n/daily/2026-10-20.org", 30), it("/n/b.org", 20)];
        let times = |v: Vec<(PathBuf, String, u64)>| v.into_iter().map(|i| i.2).collect::<Vec<_>>();
        assert_eq!(times(recent_by_mtime(v.clone(), root, 50)), [30, 20, 10]);
        assert_eq!(times(recent_by_mtime(v, root, 2)), [30, 20]);
    }

    #[test]
    fn stale_notes_oldest_first_skipping_young_and_archives() {
        let it = |p: &str, t| (PathBuf::from(p), String::new(), t);
        let day = 86400;
        let v = vec![it("/n/a.org", 10 * day), it("/n/b.org", 5 * day), it("/n/new.org", 99 * day), it("/n/x.org_archive", day), it("/n/skip.org", day), it("/n/c.org", 20 * day)];
        let r = stale_by_mtime(v.clone(), |p| p.ends_with("skip.org"), 100 * day, 30, 50);
        assert_eq!(r.iter().map(|i| i.2 / day).collect::<Vec<_>>(), [5, 10, 20]);
        assert_eq!(stale_by_mtime(v.clone(), |_| false, 100 * day, 30, 2).len(), 2);
        assert_eq!(stale_by_mtime(v, |_| false, 100 * day, 0, 50).len(), 5); // 0 days: everything but archives
    }

    #[test]
    fn clocktable_options() {
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let t = d(10, 22); // a Thursday
        let clocktable_opts_mon = |a: &str, t| clocktable_opts(a, t, chrono::Weekday::Mon);
        let o = |project: Option<&str>, from, to, by_tag| Ok(ClockOpts { project: project.map(Into::into), from, to, by_tag });
        assert_eq!(clocktable_opts(":block thisweek", t, chrono::Weekday::Sun), o(None, d(10, 18), d(10, 24), false));
        assert_eq!(clocktable_opts_mon(":block today", t), o(None, t, t, false));
        assert_eq!(clocktable_opts_mon(":block thisweek", t), o(None, d(10, 19), d(10, 25), false));
        assert_eq!(clocktable_opts_mon(" :project \"Big Co\"  :block thismonth ", t), o(Some("Big Co"), d(10, 1), d(10, 31), false));
        assert_eq!(clocktable_opts_mon(":block 2026-02 :project Acme", t), o(Some("Acme"), d(2, 1), d(2, 28), false));
        assert_eq!(clocktable_opts_mon(":block yesterday", t), o(None, d(10, 21), d(10, 21), false));
        assert_eq!(clocktable_opts_mon(":block lastweek", t), o(None, d(10, 12), d(10, 18), false));
        assert_eq!(clocktable_opts(":block lastweek", t, chrono::Weekday::Sun), o(None, d(10, 11), d(10, 17), false));
        assert_eq!(clocktable_opts_mon(":block lastmonth", t), o(None, d(9, 1), d(9, 30), false));
        assert_eq!(clocktable_opts_mon(":block lastmonth", d(1, 5)), o(None, NaiveDate::from_ymd_opt(2025, 12, 1).unwrap(), NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(), false));
        assert_eq!(clocktable_opts_mon(":block lastmonth", d(3, 31)), o(None, d(2, 1), d(2, 28), false));
        assert_eq!(clocktable_opts_mon(":block thisyear", t), o(None, d(1, 1), d(12, 31), false));
        assert_eq!(clocktable_opts_mon(":block lastyear", t), o(None, NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(), NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(), false));
        assert_eq!(clocktable_opts_mon(":block 2024", t), o(None, NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(), NaiveDate::from_ymd_opt(2024, 12, 31).unwrap(), false));
        assert_eq!(clocktable_opts_mon(":block 2024-02", t), o(None, NaiveDate::from_ymd_opt(2024, 2, 1).unwrap(), NaiveDate::from_ymd_opt(2024, 2, 29).unwrap(), false));
        assert_eq!(clocktable_opts_mon(":block 2026-03-09", t), o(None, d(3, 9), d(3, 9), false));
        assert_eq!(clocktable_opts_mon(":block today :by tag", t), o(None, t, t, true));
        assert_eq!(clocktable_opts_mon(":by project :block today", t), o(None, t, t, false));
        for bad in [":scope file :block thismonth", ":block 0000", ":block 2026-02-30", ":block 2026-13", ":project Acme", ":block", ":project \"Acme :block today", "", ":block today :by nonsense", ":block today :by"] {
            assert!(clocktable_opts_mon(bad, t).is_err(), "{bad}");
        }
    }

    #[test]
    fn session_tags_match_task_titles_like_spent_on() {
        let files = [
            Arc::new(org::parse(Path::new("/n/acme.org"), "#+category: Acme\n#+filetags: :work:\n* Ops :ops:\n** TODO Fix login :deep:\n* TODO Standup :meeting:\n* Fix login\n", &kw())),
            Arc::new(org::parse(Path::new("/n/misc.org"), "* TODO Fix login :other:\n* TODO Read :learn:\n", &kw())),
        ];
        let projects = timeclock::Projects::from([("acme".into(), Project::new("A")), ("Beta".into(), Project::new("B"))]);
        let tags = session_tags(&files, &projects);
        let s = |p: &str, desc: &str| timeclock::Session { date: NaiveDate::MIN, project: p.into(), desc: desc.into(), hours: 1.0, start: chrono::NaiveTime::MIN, end: chrono::NaiveTime::MIN, line: None };
        let mut own = tags(&s("Acme", " fix LOGIN"));
        own.sort();
        assert_eq!(own, ["deep", "ops", "work"]); // own, parent and filetags; first match wins
        assert_eq!(tags(&s("Beta", "Fix login")), ["other"]); // Acme's task belongs to Acme; misc.org's isn't a project
        assert_eq!(tags(&s("Beta", "read")), ["learn"]);
        assert!(tags(&s("Acme", "ONGOING")).is_empty());
    }

    #[test]
    fn tasks_block_options() {
        let o = |q: &str, l, s: &str| Ok((q.to_string(), l, s.to_string()));
        assert_eq!(tasks_opts(":query \"tag:work due:<7d\""), o("tag:work due:<7d", 20, "priority"));
        assert_eq!(tasks_opts(" :limit 5  :query \"tag:\\\"my tag\\\"\" :sort date"), o("tag:\"my tag\"", 5, "date"));
        assert_eq!(tasks_opts(":sort title :query todo:NEXT"), o("todo:NEXT", 20, "title"));
        for bad in [":limit 5", ":query \"\"", ":query x :limit many", ":query x :sort size", ":query x :scope file", ":query \"x", ":query", ""] {
            assert!(tasks_opts(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn tasks_block_body() {
        let k = kw();
        let file = |p: &str, t: &str| Arc::new(org::parse(Path::new(p), t, &k));
        let files = vec![
            file("/n/projects/acme.org", "* TODO [#A] Ship it [1/2] :work:\nDEADLINE: <2026-10-30 Fri>\n:PROPERTIES:\n:EFFORT: 1:30\n:END:\n* TODO Odd [x] title\n"),
            file("/n/inbox.org", "* TODO Call Bo :work:\nSCHEDULED: <2026-10-25 Sun>\n* DONE Old :work:\n"),
        ];
        let items = |q: &str| {
            let (keep, done) = org::query(q, NaiveDate::from_ymd_opt(2026, 10, 24).unwrap(), &k, |_| None, |_, _| false).unwrap();
            org::todos(&files, &k, done, keep, NaiveDate::from_ymd_opt(2026, 10, 24).unwrap())
        };
        let dir = Path::new("/n/daily");
        assert_eq!(
            tasks_body(items("tag:work"), &files, dir, 20, "priority"),
            "- TODO [#A] [[file:../projects/acme.org::*Ship it][Ship it]] (DEADLINE 2026-10-30, effort 1:30)\n- TODO [[file:../inbox.org::*Call Bo][Call Bo]] (SCHEDULED 2026-10-25)\n"
        );
        assert_eq!(tasks_body(items("tag:work"), &files, dir, 1, "date"), "- TODO [[file:../inbox.org::*Call Bo][Call Bo]] (SCHEDULED 2026-10-25)\n");
        assert_eq!(tasks_body(items("odd"), &files, Path::new("/n/projects"), 20, "title"), "- TODO Odd [x] title\n"); // brackets: no link
        assert_eq!(tasks_body(items("tag:nope"), &files, dir, 20, "priority"), "(no matches)\n");
    }

    #[test]
    fn columnview_options() {
        let o = |q: &str, c: &[&str], s: Option<(&str, bool)>, l| Ok((q.to_string(), c.iter().map(|c| c.to_string()).collect(), s.map(|(c, d)| (c.to_string(), d)), l));
        assert_eq!(columnview_opts(":query tag:book"), o("tag:book", &["ITEM"], None, 50));
        assert_eq!(columnview_opts(":query \"tag:book\" :cols \"ITEM STATUS  RATING\" :sort -RATING :limit 5"), o("tag:book", &["ITEM", "STATUS", "RATING"], Some(("RATING", true)), 5));
        assert_eq!(columnview_opts(":sort ITEM :query x"), o("x", &["ITEM"], Some(("ITEM", false)), 50));
        for bad in [":cols ITEM", ":query \"\"", ":query x :cols \"\"", ":query x :limit 0", ":query x :limit 501", ":query x :sort -", ":query x :id local", ":query"] {
            assert!(columnview_opts(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn columnview_table() {
        let k = kw();
        let file = |p: &str, t: &str| Arc::new(org::parse(Path::new(p), t, &k));
        let files = vec![
            file("/n/books.org", "* Books\n** Dune :book:\n:PROPERTIES:\n:STATUS: read\n:RATING: 5\n:ID: b-1\n:END:\n** Emma :book:\n:PROPERTIES:\n:status: reading\n:RATING: 10\n:END:\n\
                                  ** TODO A|B :book:\nDEADLINE: <2026-10-30 Fri>\n:PROPERTIES:\n:EFFORT: 1:30\n:END:\n** Old :book:ARCHIVE:\n"),
            file("/n/misc.org", "* Zed :book:\n* Other\n"),
        ];
        let body = |q: &str, cols: &[&str], sort: Option<(&str, bool)>, limit| {
            let (keep, _) = org::query(q, NaiveDate::from_ymd_opt(2026, 10, 24).unwrap(), &k, |_| None, |_, _| false).unwrap();
            let cols: Vec<String> = cols.iter().map(|c| c.to_string()).collect();
            let spent = |_: &str, t: &str| (t == "Dune").then_some(75);
            columnview_body(&files, keep, &cols, sort.map(|(c, d)| (c.to_string(), d)).as_ref(), limit, Path::new("/n/daily"), &spent)
        };
        // Keyword-less tagged headings with properties match (not just tasks); property names ignore case.
        assert_eq!(
            body("tag:book", &["ITEM", "status", "RATING", "TODO", "TAGS", "DEADLINE", "EFFORT", "CLOCKSUM"], None, 50),
            "| ITEM                               | status  | RATING | TODO | TAGS   | DEADLINE   | EFFORT | CLOCKSUM |\n\
             |------------------------------------+---------+--------+------+--------+------------+--------+----------|\n\
             | [[id:b-1][Dune]]                   | read    | 5      |      | :book: |            |        | 1:15     |\n\
             | [[file:../books.org::*Emma][Emma]] | reading | 10     |      | :book: |            |        |          |\n\
             | A\\vert{}B                          |         |        | TODO | :book: | 2026-10-30 | 1:30   |          |\n\
             | [[file:../misc.org::*Zed][Zed]]    |         |        |      | :book: |            |        |          |\n"
        );
        // Numeric sort (10 after 5), descending, empty cells last; then the limit.
        assert_eq!(body("tag:book", &["ITEM", "RATING"], Some(("RATING", true)), 3).lines().skip(2).map(|l| l.split('|').nth(2).unwrap().trim().to_string()).collect::<Vec<_>>(), ["10", "5", ""]);
        assert_eq!(body("tag:book", &["ITEM"], Some(("ITEM", false)), 50).lines().skip(2).map(|l| l.split('|').nth(1).unwrap().trim().to_string()).collect::<Vec<_>>(), ["A\\vert{}B", "[[id:b-1][Dune]]", "[[file:../books.org::*Emma][Emma]]", "[[file:../misc.org::*Zed][Zed]]"]);
        assert_eq!(body("tag:nope", &["ITEM"], None, 50), "| ITEM |\n|------|\n");
    }

    #[test]
    fn week_range_is_seven_inclusive_days() {
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let week_range = |p, t| week_range(p, t, chrono::Weekday::Mon);
        assert_eq!(week_range(None, d(10, 20)), (d(10, 14), d(10, 20))); // 7 days, not 8
        assert_eq!(week_range(Some(d(10, 15)), d(10, 20)), (d(10, 12), d(10, 18))); // Thu -> Mon..Sun
        assert_eq!(week_range(Some(d(10, 18)), d(10, 20)), (d(10, 12), d(10, 18))); // Sunday
        assert_eq!(week_range(Some(d(10, 12)), d(10, 20)), (d(10, 12), d(10, 18))); // Monday
    }

    #[test]
    fn week_start_of_each_start_day() {
        use chrono::Weekday::{Mon, Sat, Sun};
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // Thu 2026-10-15 and each start day's own first day.
        assert_eq!(week_start_of(d(2026, 10, 15), Mon), d(2026, 10, 12));
        assert_eq!(week_start_of(d(2026, 10, 15), Sun), d(2026, 10, 11));
        assert_eq!(week_start_of(d(2026, 10, 15), Sat), d(2026, 10, 10));
        assert_eq!(week_start_of(d(2026, 10, 11), Sun), d(2026, 10, 11)); // the start day itself
        assert_eq!(week_start_of(d(2026, 10, 16), Sat), d(2026, 10, 10)); // Friday: the day before it starts again
        // Across a year boundary: Fri 2027-01-01.
        assert_eq!(week_start_of(d(2027, 1, 1), Mon), d(2026, 12, 28));
        assert_eq!(week_start_of(d(2027, 1, 1), Sun), d(2026, 12, 27));
        assert_eq!(week_start_of(d(2027, 1, 1), Sat), d(2026, 12, 26));
        assert_eq!(week_range(Some(d(2027, 1, 1)), d(2027, 1, 1), Sun), (d(2026, 12, 27), d(2027, 1, 2)));
    }

    #[test]
    fn system_spell_langs_from_locale() {
        assert_eq!(system_spell_langs(&["sv_SE.UTF-8", "sv_SE", "sv", "C"]), ["sv_SE"]);
        assert_eq!(system_spell_langs(&["de_DE@euro", "en_US.UTF-8"]), ["de_DE", "en_US"]);
        assert_eq!(system_spell_langs(&["C"]), ["en_US"]);
    }

    #[test]
    fn save_refuses_to_overwrite_an_external_edit() {
        assert!(may_overwrite(Some("a\n"), Some("a\n"), "b\n")); // unchanged since we saw it
        assert!(!may_overwrite(Some("theirs\n"), Some("a\n"), "b\n"));
        assert!(may_overwrite(Some("b\n"), Some("a\n"), "b\n")); // already holds our text
        assert!(may_overwrite(Some("a\r\nb\r\n"), Some("a\nb\n"), "c\n")); // CRLF file
        assert!(may_overwrite(None, Some("a\n"), "b\n")); // missing: a new note
        assert!(may_overwrite(Some("theirs\n"), None, "b\n")); // :w forces
    }

    #[test]
    fn rename_never_drops_a_concurrent_save() {
        let kw = org::Kw { todo: vec![], done: vec![] };
        for i in 0..20 {
            let dir = std::env::temp_dir().join(format!("margin-race-{}-{i}", notes::gen_id()));
            std::fs::create_dir_all(&dir).unwrap();
            let (a, b) = (dir.join("a.org"), dir.join("b.org"));
            let old = "see [[file:a.org][A]]\n";
            std::fs::write(&a, "a\n").unwrap();
            std::fs::write(&b, old).unwrap();
            let files = vec![Arc::new(org::parse(&b, old, &kw))];
            let go = std::sync::Barrier::new(2);
            let (renamed, saved) = std::thread::scope(|t| {
                let r = t.spawn(|| {
                    go.wait();
                    let _lock = note_writes();
                    notes::rename(&files, &a, "c.org")
                });
                let w = t.spawn(|| {
                    go.wait();
                    write_checked(&b, format!("{old}typed\n"), Some(old))
                });
                (r.join().unwrap(), w.join().unwrap())
            });
            renamed.unwrap();
            let disk = std::fs::read_to_string(&b).unwrap();
            assert!(disk.contains("file:c.org"), "{disk}");
            // The save either landed first (and the rename kept it) or was refused, never overwritten.
            match saved {
                Ok(()) => assert!(disk.contains("typed"), "{disk}"),
                Err(e) => assert_eq!(e, "changed-on-disk"),
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    fn kw() -> org::Kw {
        org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into()] }
    }

    #[test]
    fn inbox_entries_skip_done_nested_and_archived() {
        let t = "* TODO a\n** TODO nested\n* DONE b\n* plain note\n* TODO old :ARCHIVE:\n* NEXT c\n* TODO later :someday:\n";
        let f = org::parse(Path::new("inbox.org"), t, &kw());
        assert_eq!(open_entries(&f, &kw()).map(|h| (h.title.as_str(), h.line)).collect::<Vec<_>>(), [("a", 0), ("plain note", 3), ("NEXT c", 5)]);
        assert_eq!(open_entries(&org::parse(Path::new("inbox.org"), "", &kw()), &kw()).count(), 0);
    }

    fn edit(text: &str, op: &str, v: Option<&str>) -> R<String> {
        let now = "2026-01-08T09:00:00".parse::<NaiveDateTime>().unwrap();
        org_edit_op(text, 0, op, v.map(String::from), &kw(), now, false)
    }

    #[test]
    fn child_op_adds_last_child_and_rejects_empty() {
        assert_eq!(edit("* TODO a\n** b\n", "child", Some("x")).unwrap(), "* TODO a\n** b\n** TODO x\n");
        assert!(edit("* TODO a\n", "child", Some("  ")).is_err());
    }

    #[test]
    fn waiting_op_sets_and_keyword_change_clears_it() {
        let kw = org::Kw { todo: vec!["TODO".into(), "WAIT".into()], done: vec!["DONE".into()] };
        let now = "2026-01-08T09:00:00".parse::<NaiveDateTime>().unwrap();
        let ed = |t: &str, line, op, v: &str| org_edit_op(t, line, op, Some(v.into()), &kw, now, true).unwrap();
        // From a body line, and from DONE: CLOSED goes, so the heading must not be lost.
        let t = ed("* DONE Ask\nCLOSED: [2026-01-01 Thu]\nbody\n* TODO Next\n", 2, "waiting", "@anna");
        assert_eq!(t, "* WAIT Ask\n:PROPERTIES:\n:WAITING_ON: @anna\n:WAITING_SINCE: [2026-01-08 Thu]\n:END:\nbody\n* TODO Next\n");
        // Changing whom it waits on keeps the date; a blank who drops WAITING_ON only.
        let old = t.replace("2026-01-08 Thu", "2026-01-01 Thu");
        assert_eq!(ed(&old, 0, "waiting", " "), "* WAIT Ask\n:PROPERTIES:\n:WAITING_SINCE: [2026-01-01 Thu]\n:END:\nbody\n* TODO Next\n");
        // Leaving WAIT (keyword or cycle, cursor on a body line) drops both; staying keeps them.
        assert_eq!(ed(&t, 4, "keyword", "TODO"), "* TODO Ask\nbody\n* TODO Next\n");
        assert!(ed(&t, 4, "cycle", "1").starts_with("* DONE Ask\nCLOSED: [2026-01-08 Thu 09:00]\nbody"));
        assert_eq!(ed(&t, 0, "keyword", "WAIT"), t);
        // Without a WAIT keyword it is an error, not an edit.
        assert!(org_edit_op("* TODO a\n", 0, "waiting", None, &self::kw(), now, false).is_err());
    }

    #[test]
    fn waiting_on_matches_the_person() {
        let kw = org::Kw { todo: vec!["TODO".into(), "WAIT".into()], done: vec!["DONE".into()] };
        let p = |who: &str| format!(":PROPERTIES:\n:WAITING_ON: {who}\n:END:\n");
        let doc = format!("* WAIT a\n{}* WAIT b\n{}* WAIT c\n{}* WAIT d\n{}* DONE e\n{}", p("@Anna"), p("anna"), p("contract from @anna (legal)"), p("annabel"), p("@anna"));
        let files = [Arc::new(org::parse(Path::new("/n/w.org"), &doc, &kw))];
        let t: Vec<_> = waiting_on(&files, &kw, "@anna").into_iter().map(|w| w.item.title).collect();
        assert_eq!(t, ["a", "b", "c"]);
    }

    #[test]
    fn org_edit_ops() {
        assert_eq!(edit("* Task\n", "cycle", Some("1")).unwrap(), "* TODO Task\n");
        assert_eq!(edit("* TODO Task\n", "cycle", Some(" 1 ")).unwrap(), "* DONE Task\n");
        assert_eq!(edit("* TODO Task\n", "cycle", Some("-1")).unwrap(), "* Task\n");
        assert_eq!(edit("* Task\n", "keyword", Some("TODO")).unwrap(), "* TODO Task\n");
        assert_eq!(edit("* TODO Task\n", "keyword", Some("")).unwrap(), "* Task\n");
        assert_eq!(edit("* TODO Task\n", "keyword", None).unwrap(), "* Task\n");
        assert_eq!(edit("* Task\n", "priority", Some("b")).unwrap(), "* [#B] Task\n");
        assert_eq!(edit("* [#B] Task\n", "priority", None).unwrap(), "* Task\n");
        assert_eq!(edit("* Task\n", "priority-cycle", Some("1")).unwrap(), "* [#C] Task\n"); // none -> C -> B -> A -> none
        assert_eq!(edit("* [#B] Task\n", "priority-cycle", Some("1")).unwrap(), "* [#A] Task\n");
        assert_eq!(edit("* [#A] Task\n", "priority-cycle", Some("1")).unwrap(), "* Task\n");
        assert_eq!(edit("* [#A] Task\n", "priority-cycle", Some("-1")).unwrap(), "* [#B] Task\n");
        assert_eq!(edit("* Task\n", "tags", Some("a:b")).unwrap(), "* Task :a:b:\n");
        // An empty value reaches set_tags as one empty tag, which it drops: clears the tags.
        assert_eq!(edit("* Task :a:\n", "tags", Some("")).unwrap(), "* Task\n");
        assert_eq!(edit("* Task :a:\n", "tags", None).unwrap(), "* Task\n");
        assert_eq!(edit("* TODO [#B] Task :a:\n", "title", Some("New")).unwrap(), "* TODO [#B] New :a:\n");
        assert!(edit("* Task\n", "title", Some(" ")).is_err());
        assert_eq!(edit("* Task\n", "note", Some("hi")).unwrap(), "* Task\n- Note taken on [2026-01-08 Thu 09:00] \\\\\n  hi\n");
        assert!(edit("* Task\n", "note", Some(" ")).is_err());
        assert_eq!(edit("* Task\n", "blocker", Some("x1 Two words")).unwrap(), "* Task\n:PROPERTIES:\n:BLOCKER: [[id:x1][Two words]]\n:END:\n");
        assert_eq!(edit("* Task\n:PROPERTIES:\n:BLOCKER: [[id:x1][Two words]] x2\n:END:\n", "unblocker", Some("x1")).unwrap(), "* Task\n:PROPERTIES:\n:BLOCKER: x2\n:END:\n");
        assert_eq!(edit("* Task\n:PROPERTIES:\n:BLOCKER: x2\n:END:\n", "unblocker", Some("x2")).unwrap(), "* Task\n");
        assert_eq!(edit("* Task\n", "ordered", None).unwrap(), "* Task\n:PROPERTIES:\n:ORDERED: t\n:END:\n");
        let sched = "* Task\nSCHEDULED: <2026-01-08 Thu>\n";
        assert_eq!(edit(sched, "shift", Some("SCHEDULED 3")).unwrap(), "* Task\nSCHEDULED: <2026-01-11 Sun>\n");
        assert_eq!(edit(sched, "shift", Some("SCHEDULED -1")).unwrap(), "* Task\nSCHEDULED: <2026-01-07 Wed>\n");
        assert_eq!(edit(sched, "shift", Some("scheduled 3")).unwrap(), sched); // the kind is case-sensitive
        assert_eq!(edit(sched, "shift", Some("DEADLINE 3")).unwrap(), sched); // no such date: untouched
        // move sets an absolute date (org-read-date input), keeping time and repeater (#599).
        let old = "* Task\nSCHEDULED: <2026-01-02 Fri 09:00 +1w>\n";
        assert_eq!(edit(old, "move", Some("SCHEDULED tomorrow")).unwrap(), "* Task\nSCHEDULED: <2026-01-09 Fri 09:00 +1w>\n");
        assert_eq!(edit(old, "move", Some("SCHEDULED today")).unwrap(), "* Task\nSCHEDULED: <2026-01-08 Thu 09:00 +1w>\n");
        let e = "* Task\n:PROPERTIES:\n:EFFORT: 2:00\n:END:\n";
        assert_eq!(edit("* Task\n", "effort", Some("2h")).unwrap(), e);
        assert_eq!(edit(e, "effort", Some("")).unwrap(), "* Task\n");
        assert_eq!(edit("* T\n", "effort", Some("soon")).unwrap_err(), "Not a duration: soon (try 0:30, 2h or 45min)");
        let d = edit(e, "prop", Some("DRILL_DUE 2026-01-09\nDRILL_EASE  2.5 \n")).unwrap();
        assert_eq!(d, "* Task\n:PROPERTIES:\n:EFFORT: 2:00\n:DRILL_DUE: 2026-01-09\n:DRILL_EASE: 2.5\n:END:\n");
        assert_eq!(edit(&d, "prop", Some("DRILL_DUE\nDRILL_EASE")).unwrap(), e);
        assert!(edit(e, "prop", Some("A:B 1")).is_err());
    }

    #[test]
    fn org_edit_errors() {
        assert_eq!(edit("* T\n", "cycle", Some("x")).unwrap_err(), "bad number: x");
        assert_eq!(edit("* T\n", "priority-cycle", None).unwrap_err(), "bad number: ");
        assert_eq!(edit("* T\n", "shift", Some("scheduled")).unwrap_err(), "shift needs \"KIND DAYS\"");
        assert_eq!(edit("* T\n", "shift", None).unwrap_err(), "shift needs \"KIND DAYS\"");
        assert_eq!(edit("* T\n", "shift", Some("SCHEDULED two")).unwrap_err(), "bad day count");
        assert_eq!(edit("* T\n", "move", Some("SCHEDULED")).unwrap_err(), "move needs \"KIND DATE\"");
        assert!(edit("* T\n", "move", Some("SCHEDULED blah")).is_err());
        assert_eq!(edit("* T\n", "file-prop", Some("mood")).unwrap_err(), "file-prop needs \"KEY=VALUE\"");
        assert_eq!(edit("* T\n", "nope", None).unwrap_err(), "unknown org op nope");
    }

    #[test]
    fn org_context_falls_back_to_the_file() {
        let text = "#+title: Doc\n#+category: Work\npreamble\n* A\n** B\ntext\n* C\n";
        let f = org::parse(Path::new("doc.org"), text, &kw());
        let c = |l| context_of(&f, l);
        assert_eq!(c(2), json!({ "category": "Work", "title": "Doc" })); // before the first heading
        assert_eq!(c(3), json!({ "category": "Work", "title": "A" }));
        assert_eq!(c(5), json!({ "category": "Work", "title": "B" })); // under B
        assert_eq!(c(6), json!({ "category": "Work", "title": "C" }));
    }

    #[test]
    fn refile_and_archive_pass_errors_through() {
        let src = "* A\n* B\n";
        assert_eq!(org_refile(src.into(), 0, "* X\n".into(), None).unwrap(), ["* B\n".to_string(), "* X\n* A\n".to_string()]);
        assert_eq!(org_refile("text\n".into(), 0, "".into(), None).unwrap_err(), "not on a heading");
        assert_eq!(org_refile(src.into(), 0, "plain\n".into(), Some(0)).unwrap_err(), "refile target is not a heading");
        assert_eq!(org_refile_same("* A\n** B\n".into(), 0, Some(1)).unwrap_err(), "can't refile a subtree under itself");
        assert_eq!(org_refile_same("text\n".into(), 0, None).unwrap_err(), "not on a heading");
        assert_eq!(org_refile_same(src.into(), 0, Some(1)).unwrap(), "* B\n** A\n");
        assert!(org_archive("text\n".into(), 0, "".into(), "a.org".into()).is_err());
        let [left, arch] = org_archive(src.into(), 1, "".into(), "a.org".into()).unwrap();
        assert_eq!(left, "* A\n");
        assert!(arch.contains("Archived entries from file a.org") && arch.contains(":ARCHIVE_FILE: a.org") && arch.contains("* B"), "{arch}");
    }

    #[test]
    fn bad_meeting_pattern_and_calendar_only_warn() {
        let c: Config = toml::from_str("activity_meetings = [\"(\", \"standup\"]\nactivity_calendar = \"x.ics\"").unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let (m, cal, w) = meetings_and_calendar(&c, d, |_| Err("activity_calendar (URL): offline".into()));
        assert_eq!((m.len(), cal.len(), w.len()), (1, 0, 2));
        assert!(w[0].starts_with("activity_meetings:") && w[1].starts_with("activity_calendar"));
    }

    #[test]
    fn several_calendars_merge_and_one_failing_only_warns() {
        let ev = |h: u32, s: &str| format!("BEGIN:VEVENT\nDTSTART:20260105T{h:02}0000\nDTEND:20260105T{:02}0000\nSUMMARY:{s}\nEND:VEVENT\n", h + 1);
        let d = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let cfg = |v: &str| -> Config { toml::from_str(&format!("activity_calendar = {v:?}")).unwrap() };
        let c = cfg("work.ics\n\n# personal:\nhttps://p.example/s3cret.ics\n  work.ics \nhttps://p.example/bad/s3cret");
        assert_eq!(calendar_sources(&c), ["work.ics", "https://p.example/s3cret.ics", "https://p.example/bad/s3cret"], "blank, comment and repeated lines skipped");
        let mut calls = 0;
        let (evs, w) = calendar_on(&c, d, |p| {
            calls += 1;
            match p {
                "work.ics" => Ok(ev(14, "Review") + &ev(9, "Standup")),
                p if p.contains("bad") => Err("activity_calendar (URL): HTTP 404".into()),
                _ => Ok(ev(11, "Dentist") + &ev(9, "Standup")),
            }
        });
        assert_eq!(calls, 3);
        assert_eq!(evs.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), ["Standup", "Dentist", "Review"], "sorted by start, the shared event once");
        assert_eq!(w, ["activity_calendar #3 (URL): HTTP 404"]);
        assert!(!w[0].contains("s3cret") && !w[0].contains("p.example"));
        let (evs, w) = calendar_on(&cfg("x.ics"), d, |_| Err("activity_calendar (URL): offline".into()));
        assert_eq!((evs.len(), w), (0, vec!["activity_calendar (URL): offline".to_string()]), "one source: unnumbered");
        assert_eq!(calendar_on(&cfg(" \n# off"), d, |_| unreachable!()), (vec![], vec![]));
    }

    #[test]
    fn free_calendar_events_never_name_a_suggestion() {
        let c: Config = toml::from_str("activity_calendar = \"x.ics\"").unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let ev = |s: &str, transp: &str| format!("BEGIN:VEVENT\nDTSTART:20260105T090000\nDTEND:20260105T100000\n{transp}SUMMARY:{s}\nEND:VEVENT\n");
        let (_, cal, _) = meetings_and_calendar(&c, d, |_| Ok(ev("Broadcast", "TRANSP:TRANSPARENT\n") + &ev("Sync", "")));
        assert_eq!(cal.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), ["Sync"]);
        // A tracked 09:00-09:45 block under only the free event isn't named by it.
        let sp = activity::Span { start: d.and_hms_opt(9, 0, 0).unwrap(), end: d.and_hms_opt(9, 45, 0).unwrap(), app: "Code".into(), title: "lib.rs".into(), url: String::new(), editor: false };
        let named = |text: String| {
            let (_, cal, _) = meetings_and_calendar(&c, d, |_| Ok(text.clone()));
            activity::suggest(std::slice::from_ref(&sp), &[], &[], &[], activity::Known { calendar: &cal, ..Default::default() }, d).into_iter().map(|s| s.meeting).collect::<Vec<_>>()
        };
        assert_eq!(named(ev("Broadcast", "TRANSP:TRANSPARENT\n")), [None]);
        assert_eq!(named(ev("Broadcast", "")), [Some("Broadcast".into())]);
    }

    #[test]
    fn meeting_note_name_body_and_idempotence() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let day = |i| meeting_day(i, d);
        assert_eq!((day(None), day(Some(" "))), (Ok(d), Ok(d)));
        assert_eq!((day(Some("+1")), day(Some("fri")), day(Some("2026-11-12"))), (Ok(d + Duration::days(1)), Ok(NaiveDate::from_ymd_opt(2026, 11, 13).unwrap()), Ok(NaiveDate::from_ymd_opt(2026, 11, 12).unwrap())));
        assert!(day(Some("nonsense")).is_err());
        assert_eq!(meeting_name(d, "../x"), "2026-11-10 x.org");
        assert_eq!(meeting_name(d, "  "), "2026-11-10 Meeting.org");
        assert_eq!(meeting_name(d, "a/b: c\\d\n?"), "2026-11-10 a b c d.org");
        assert_eq!(meeting_name(d, &"y".repeat(200)).len(), "2026-11-10 .org".len() + 80);
        let notes = Path::new("/n");
        assert_eq!(notes.join("meetings").join(meeting_name(d, "../../etc")).parent(), Some(notes.join("meetings").as_path()));
        assert_eq!(person_handle("anna.svensson@example.com"), "anna_svensson");
        assert_eq!((person_handle("Anna Svensson"), person_handle("mailto:bo@x.se"), person_handle(" ")), ("Anna_Svensson".into(), "bo".into(), "".into()));
        let t = |h, m| d.and_hms_opt(h, m, 0).unwrap();
        let ppl = vec!["Anna Svensson".to_string(), "anna svensson".into(), "bo@x.se".into(), "".into()];
        assert_eq!(meeting_body(t(10, 0), Some(t(10, 30)), &ppl), "[2026-11-10 Tue 10:00-10:30]\nAttendees: @Anna_Svensson @bo\n\n* Notes\n\n* Action items\n");
        assert_eq!(meeting_body(t(9, 5), None, &[]), "[2026-11-10 Tue 09:05]\n\n* Notes\n\n* Action items\n");
        assert!(meeting_body(t(23, 0), Some(t(23, 0) + Duration::hours(2)), &[]).starts_with("[2026-11-10 Tue 23:00]--[2026-11-11 Wed 01:00]\n"));
        let dir = std::env::temp_dir().join(format!("margin-meeting-{}", notes::gen_id()));
        let p = dir.join("meetings").join(meeting_name(d, "Sync"));
        assert!(write_meeting(&p, " Sync\n", "body\n").unwrap());
        let first = std::fs::read_to_string(&p).unwrap();
        assert!(first.contains("#+title: Sync\n\nbody\n"), "{first}");
        assert!(!write_meeting(&p, "Sync", "other\n").unwrap());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), first);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_changes_split_out() {
        let (cfg, roots) = (PathBuf::from("/c/config.toml"), [PathBuf::from("/n"), PathBuf::from("/d")]);
        let p = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        let changes = p(&["/n/b.org", "/c/.config.toml.margin-tmp", "/c/config.toml", "/n/a.org", "/n/.git/x", "/d/w/log", "/n/a.org"]);
        assert_eq!(split_changes(changes, &cfg, &cfg, &roots), (true, p(&["/d/w/log", "/n/a.org", "/n/b.org"])));
        assert_eq!(split_changes(p(&["/c/tutorial.org", "/n/a.org"]), &cfg, &cfg, &roots), (false, p(&["/n/a.org"])));
        // A symlinked config.toml: the target's events count too.
        let real = PathBuf::from("/dots/config.toml");
        assert_eq!(split_changes(p(&["/dots/config.toml"]), &cfg, &real, &roots), (true, vec![]));
        // Noise under the notes is dropped; open non-.org files, folders and data files stay.
        let noisy = p(&["/n/images/a.png", "/n/#a.org#", "/n/.#a.org", "/n/images/.trash/x.png", "/n/sub", "/n/notes.txt", "/n/v1.2", "/n/n.org", "/d/.hidden", "/n/.git/y"]);
        assert_eq!(split_changes(noisy, &cfg, &cfg, &roots), (false, p(&["/d/.hidden", "/n/images/a.png", "/n/n.org", "/n/notes.txt", "/n/sub", "/n/v1.2"])));
        // A notes folder under a dot folder still works.
        assert_eq!(split_changes(p(&["/h/.cfg/n/a.org"]), &cfg, &cfg, &[PathBuf::from("/h/.cfg/n")]), (false, p(&["/h/.cfg/n/a.org"])));
    }

    #[test]
    fn only_notes_changes_skip_the_refresh() {
        let root = std::env::temp_dir().join(format!("margin-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Projects.old")).unwrap();
        for f in ["img.png", "a.org"] {
            std::fs::write(root.join(f), "").unwrap();
        }
        let r = |s: &str| needs_refresh(&root.join(s), &root);
        assert!(r("a.org") && r("Projects.old") && r("2026.10") && r("a.png.gone"));
        assert!(!r("img.png"));
        assert!(needs_refresh(Path::new("/d/timelog.jsonl"), &root));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn nightly_versions_order_between_releases() {
        // nightly.yml names builds <next patch>-nightly.<yyyymmddhhmm>; the updater compares semver.
        let v = |s: &str| semver::Version::parse(s).unwrap();
        assert!(v("0.2.2") < v("0.2.3-nightly.202610110300"));
        assert!(v("0.2.3-nightly.202610110300") < v("0.2.3-nightly.202610120300"));
        assert!(v("0.2.3-nightly.202612312359") < v("0.2.3"));
    }

    #[test]
    fn trash_to_keeps_subpath_and_numbers_clashes() {
        let root = std::env::temp_dir().join(format!("margin-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |p: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, p.to_str().unwrap()).unwrap();
            p
        };
        let a = put("sub/a.org");
        assert_eq!(trash_to(&root, &a).unwrap(), root.join(".trash/sub/a.org"));
        assert!(!a.exists());
        let a = put("sub/a.org");
        assert_eq!(trash_to(&root, &a).unwrap(), root.join(".trash/sub/a.org.1"));
        assert_eq!(std::fs::read_to_string(root.join(".trash/sub/a.org.1")).unwrap(), a.to_str().unwrap());
        // Outside ROOT, already in .trash, `..` in the path, a folder, a missing file: refused.
        let out = std::env::temp_dir().join(format!("margin-trash-out-{}.org", std::process::id()));
        std::fs::write(&out, "").unwrap();
        put("x.org");
        for bad in [out.clone(), root.join(".trash/sub/a.org"), root.join("sub/../x.org"), root.join("sub"), root.join("nope.org")] {
            assert!(trash_to(&root, &bad).is_err(), "{}", bad.display());
        }
        assert!(out.exists());
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_puts_a_trashed_note_back() {
        let root = std::env::temp_dir().join(format!("margin-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |p: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, p.to_str().unwrap()).unwrap();
            p
        };
        let t = |p: &str| root.join(".trash").join(p);
        assert_eq!(restore_target(&root, &t("sub/a.org")).unwrap(), root.join("sub/a.org"));
        assert_eq!(restore_target(&root, &t("sub/a.org.12")).unwrap(), root.join("sub/a.org"));
        assert_eq!(restore_target(&root, &t("v1.2.org")).unwrap(), root.join("v1.2.org"));
        // A tag rename's copy goes back in place (and is refused while the note exists), not to a stray folder.
        assert_eq!(restore_target(&root, &t("tag-rename-20260101-120000/sub/a.org")).unwrap(), root.join("sub/a.org"));
        assert_eq!(restore_target(&root, &t("tag-rename-undo-20260101-120000-2/a.org")).unwrap(), root.join("a.org"));
        assert_eq!(restore_target(&root, &t("tag-rename-x.org")).unwrap(), root.join("tag-rename-x.org"));
        for bad in [root.join("sub/a.org"), t("../a.org"), t("a.txt"), t("a.org.x"), root.join(".trash")] {
            assert!(restore_target(&root, &bad).is_err(), "{}", bad.display());
        }
        // Trash twice, list, restore the numbered copy; restoring over an existing note is refused.
        let a = put("sub/a.org");
        let one = trash_to(&root, &a).unwrap();
        let a = put("sub/a.org");
        let two = trash_to(&root, &a).unwrap();
        put(".trash/readme.txt");
        let listed: Vec<PathBuf> = trashed_in(&root).into_iter().map(|(p, _)| p).collect();
        assert_eq!(listed.len(), 2);
        assert!(listed.contains(&one) && listed.contains(&two));
        assert_eq!(restore_to(&root, &two).unwrap(), root.join("sub/a.org"));
        assert!(!two.exists());
        assert!(restore_to(&root, &one).unwrap_err().contains("already exists"));
        assert!(one.exists());
        std::fs::remove_file(root.join("sub/a.org")).unwrap();
        assert_eq!(restore_to(&root, &one).unwrap(), root.join("sub/a.org"));
        assert!(restore_to(&root, &one).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retag_files_skips_notes_without_the_tag() {
        let root = std::env::temp_dir().join(format!("margin-retag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let kw = org::Kw { todo: vec![], done: vec![] };
        // CACHED is what the index holds; DISK what's on disk (the plain note gained the tag after indexing).
        let note = |rel: &str, cached: &str, disk: &str| {
            let p = root.join(rel);
            std::fs::write(&p, disk).unwrap();
            Arc::new(org::parse(&p, cached, &kw))
        };
        let files = [note("sub/a.org", "* A :Work:\n", "* A :Work:\n"), note("b.org", "* B\n", "* B :work:\n")];
        let mut r = TagRename::default();
        retag_files(&files, &root, "work", "job", &[], None, &mut r);
        assert_eq!((r.places, r.notes, r.copies), (1, 1, None));
        assert_eq!(std::fs::read_to_string(root.join("sub/a.org")).unwrap(), "* A :Work:\n");
        let copies = root.join(".trash/tag-rename-x");
        let mut r = TagRename::default();
        retag_files(&files, &root, "work", "job", &[], Some(&copies), &mut r);
        assert_eq!((r.places, r.notes, r.copies.as_deref()), (1, 1, Some(copies.as_path())));
        assert_eq!(std::fs::read_to_string(root.join("sub/a.org")).unwrap(), "* A :job:\n");
        assert_eq!(std::fs::read_to_string(copies.join("sub/a.org")).unwrap(), "* A :Work:\n");
        assert_eq!(std::fs::read_to_string(root.join("b.org")).unwrap(), "* B :work:\n");
        assert!(!copies.join("b.org").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn text_replace_previews_applies_accepted_hits_and_undoes() {
        let root = std::env::temp_dir().join(format!("margin-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let kw = org::Kw { todo: vec![], done: vec![] };
        let note = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::write(&p, text).unwrap();
            Arc::new(org::parse(&p, text, &kw))
        };
        let a = "Acme Corp\r\nacme again\n";
        let files = [note("sub/a.org", a), note("b.org", "Call Acme\nAcme\n"), note("c.org", "Acme open\n"), note("d.org", "none\n")];
        let (re, read) = (notes::literal("acme", false, false), |p: &str| std::fs::read_to_string(root.join(p)).unwrap());
        let c = root.join("c.org");
        let p = replace_preview(&files, &Rep { re: &re, repl: "Initech", links: true }, std::slice::from_ref(&c), usize::MAX);
        assert_eq!((p.hits.len(), p.lines, p.notes, p.skipped.as_slice()), (4, 4, 2, std::slice::from_ref(&c)));
        // Accept all but b.org's line 2; b.org's line 1 is edited after the preview.
        let accept: Vec<Accept> = p.hits.iter().filter(|h| !(h.0.ends_with("b.org") && h.1 == 1)).map(|h| (h.0.clone(), h.1, h.2.clone())).collect();
        std::fs::write(root.join("b.org"), "Call Acme now\nAcme\n").unwrap();
        let copies = unique_dir(&root.join(".trash/tag-rename-1")).unwrap();
        let mut r = replace_files(&files, &root, &Rep { re: &re, repl: "Initech", links: true }, &[], Some(&accept), &copies);
        assert_eq!((r.lines, r.notes, r.stale.clone(), r.errors.len()), (2, 1, vec![format!("{}:1", root.join("b.org").display())], 0));
        assert_eq!((read("sub/a.org"), read("b.org")), ("Initech Corp\r\nInitech again\n".into(), "Call Acme now\nAcme\n".into()));
        assert_eq!(std::fs::read_to_string(copies.join("sub/a.org")).unwrap(), a);
        let m = RenameManifest { kind: "text".into(), old: "acme".into(), new: "Initech".into(), files: std::mem::take(&mut r.written) };
        write_manifest(&copies, m, &mut r.errors);
        let undos = rename_undos(&root);
        assert_eq!((undos.len(), undos[0].kind.as_str(), undos[0].notes), (1, "text", 1));
        assert_eq!(undo_retag(&root, &copies, &[]).unwrap().restored, vec![root.join("sub/a.org")]);
        assert_eq!(read("sub/a.org"), a);
        let old: RenameManifest = serde_json::from_str(r#"{"old":"a","new":"b","files":[]}"#).unwrap();
        assert_eq!(old.kind, "tag", "manifests from before #872 are tag renames");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn text_replace_has_no_line_cap() {
        let root = std::env::temp_dir().join(format!("margin-replace-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let kw = org::Kw { todo: vec![], done: vec![] };
        let text = |i| if i == 5 { "none\n".to_string() } else { "cat\nnone\n".repeat(100) };
        let files: Vec<_> = (0..6)
            .map(|i| {
                let p = root.join(format!("n{i}.org"));
                std::fs::write(&p, text(i)).unwrap();
                Arc::new(org::parse(&p, &text(i), &kw))
            })
            .collect();
        let re = notes::literal("cat", true, false);
        let rep = Rep { re: &re, repl: "dog", links: false };
        // The full preview and an explicit apply of all of it (n0–n1), as before #902.
        let p = replace_preview(&files[..2], &rep, &[], usize::MAX);
        assert_eq!((p.hits.len(), p.lines, p.notes), (200, 200, 2));
        let accept: Vec<Accept> = p.hits.iter().map(|h| (h.0.clone(), h.1, h.2.clone())).collect();
        let copies = unique_dir(&root.join(".trash/tag-rename-1")).unwrap();
        let r = replace_files(&files[..2], &root, &rep, &[], Some(&accept), &copies);
        assert_eq!((r.lines, r.notes, r.stale.len(), r.errors.len()), (200, 2, 0, 0));
        // A limited preview over n2–n5 lists 150 hits but counts all 300 in 3 notes; n4 is skipped (unsaved).
        let (rest, skip) = (&files[2..], [root.join("n4.org")]);
        let p = replace_preview(rest, &rep, &skip, 150);
        assert_eq!((p.hits.len(), p.lines, p.notes, p.skipped.as_slice()), (150, 200, 2, skip.as_slice()));
        // "all" writes the same as the explicit list, honours SKIP and only touches notes with hits.
        let copies = unique_dir(&root.join(".trash/tag-rename-2")).unwrap();
        let r = replace_files(rest, &root, &rep, &skip, None, &copies);
        assert_eq!((r.lines, r.notes, r.stale.len(), r.errors.len(), r.skipped.as_slice()), (200, 2, 0, 0, skip.as_slice()));
        let read = |i| std::fs::read_to_string(root.join(format!("n{i}.org"))).unwrap();
        assert_eq!([read(0), read(1), read(2)], [read(3), read(3), read(3)]);
        assert_eq!((read(3), read(4), read(5)), ("dog\nnone\n".repeat(100), text(4), text(5)));
        assert!(!copies.join("n5.org").exists() && copies.join("n3.org").exists());
        let apply = |j| serde_json::from_str::<Apply>(j).ok();
        assert!(matches!(apply(r#""all""#), Some(Apply::All(_))) && matches!(apply(r#"[["a.org",0,"x"]]"#), Some(Apply::Hits(h)) if h.len() == 1));
        assert!(apply(r#""most""#).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tag_rename_undo_restores_unchanged_notes_only() {
        let root = std::env::temp_dir().join(format!("margin-retag-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Two renames in one second get their own folders.
        let base = root.join(".trash/tag-rename-20260101-120000");
        let (d1, d2) = (unique_dir(&base).unwrap(), unique_dir(&base).unwrap());
        assert_eq!((d1.as_path(), d2.clone()), (base.as_path(), root.join(".trash/tag-rename-20260101-120000-2")));
        std::fs::remove_dir(&d1).unwrap();
        let kw = org::Kw { todo: vec![], done: vec![] };
        let note = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            Arc::new(org::parse(&p, text, &kw))
        };
        let files = [note("sub/a.org", "* A :work:\n"), note("b.org", "* B :work:\n"), note("c.org", "* C :work:\n"), note("d.org", "* D\n")];
        let mut r = TagRename::default();
        retag_files(&files, &root, "work", "job", &[], Some(&d1), &mut r);
        let m = RenameManifest { kind: tag_kind(), old: "work".into(), new: "job".into(), files: std::mem::take(&mut r.written) };
        write_manifest(&d1, m, &mut r.errors);
        assert!(r.errors.is_empty());
        let undos = rename_undos(&root);
        assert_eq!(undos.len(), 1);
        assert_eq!((undos[0].folder.as_path(), undos[0].kind.as_str(), undos[0].old.as_str(), undos[0].new.as_str(), undos[0].notes), (d1.as_path(), "tag", "work", "job", 3));
        // An apply that wrote nothing leaves no folder behind.
        write_manifest(&d2, RenameManifest { kind: tag_kind(), old: "x".into(), new: "y".into(), files: vec![] }, &mut vec![]);
        assert!(!d2.exists());
        // b.org was edited since, c.org has unsaved edits: both are left alone.
        std::fs::write(root.join("b.org"), "* B :job:\nmore\n").unwrap();
        assert!(undo_retag(&root, &root.join(".trash/elsewhere"), &[]).is_err());
        let u = undo_retag(&root, &d1, &[root.join("c.org")]).unwrap();
        assert_eq!((u.restored, u.errors.len()), (vec![root.join("sub/a.org")], 0));
        assert_eq!(u.conflicts, vec![root.join("b.org"), root.join("c.org")]);
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(&root.join("sub/a.org")), "* A :work:\n");
        assert_eq!(read(&u.undo.unwrap().join("sub/a.org")), "* A :job:\n"); // the undo is itself undoable
        assert_eq!(read(&root.join("b.org")), "* B :job:\nmore\n");
        assert_eq!(read(&root.join("c.org")), "* C :job:\n");
        // Done: no longer listed, and a second undo finds nothing.
        assert!(d1.join("manifest.undone.json").exists() && rename_undos(&root).is_empty());
        assert!(undo_retag(&root, &d1, &[]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn keys(v: &Value) -> Vec<&str> {
        let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        k.sort();
        k
    }

    fn dash_fixture(today: &str, status: (Option<(NaiveDateTime, String, String)>, Option<String>)) -> DashIn {
        use timeclock::{Leave, Session};
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        let t = chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let ses = |date, project: &str, desc: &str, hours| Session { date: d(date), project: project.into(), desc: desc.into(), hours, start: t, end: t, line: None };
        let off = |date, kind: &str| Leave { from: d(date), to: d(date), kind: kind.into(), hours: None, rest: false, note: String::new() };
        DashIn {
            today: d(today),
            today_hours: 1.5, // the running clock, more than the 1.0 the log holds for 01-08
            sessions: vec![
                ses("2025-12-29", "Acme", "old", 9.0), // last week: flex_total only
                ses("2026-01-05", "Acme", "a", 3.2),
                ses("2026-01-05", "", "x", 1.0),
                ses("2026-01-06", "Acme", "red", 1.0), // Epiphany
                ses("2026-01-07", "Beta", "b", 2.0),
                ses("2026-01-08", "Acme", "c", 1.0),
            ],
            projects: [("Acme".to_string(), Project::new("A-1"))].into(),
            leave: vec![(0, off("2026-01-09", "Vacation")), (1, off("2026-01-06", "Vab"))],
            cal: timeclock::Calendar::new(8.0, &[]),
            status,
            profile: "Work".into(),
            profiles: vec!["Work".into(), "Home".into()],
            leave_time: "7h 00m left today (not clocked in).".into(),
            backup_error: Some("disk full".into()),
            week_start: chrono::Weekday::Mon,
        }
    }

    #[test]
    fn dashboard_projects_month() {
        let mut fx = dash_fixture("2026-01-08", (None, None));
        let s = fx.sessions[1].clone(); // Acme, 2026-01-05, 3.2
        fx.sessions.push(timeclock::Session { date: "2026-01-02".parse().unwrap(), hours: 2.0, ..s.clone() }); // this month, last week
        fx.sessions.push(timeclock::Session { date: "2026-01-02".parse().unwrap(), project: "Gamma".into(), hours: 1.5, ..s.clone() }); // only last week
        fx.sessions.push(timeclock::Session { date: "2025-12-30".parse().unwrap(), project: "Delta".into(), hours: 1.0, ..s }); // only last month
        fx.projects.insert("Acme".into(), Project { rate: Some(100.0), currency: "EUR".into(), rounding: None, ..Project::new("A-1") });
        let v = dashboard(fx);
        let acme = &v["projects"][0];
        assert_eq!(acme["project"], json!("Acme"));
        assert_eq!((acme["rate"].as_f64(), &acme["currency"], acme["earned"].as_f64()), (Some(100.0), &json!("EUR"), Some(720.0))); // this month's billable
        assert!((acme["worked"].as_f64().unwrap() - 5.2).abs() < 1e-9 && (acme["month"].as_f64().unwrap() - 7.2).abs() < 1e-9, "{acme}"); // not December's 9.0
        let gamma = v["projects"].as_array().unwrap().iter().find(|p| p["project"] == "Gamma").expect("Gamma listed for its month");
        assert_eq!((gamma["worked"].as_f64(), gamma["month"].as_f64()), (Some(0.0), Some(1.5)));
        assert!(gamma["earned"].is_null() && gamma["rate"].is_null(), "{gamma}");
        assert!(!v["projects"].as_array().unwrap().iter().any(|p| p["project"] == "Delta"), "last month's project listed");
    }

    #[test]
    fn expected_after_leave_subtracts_leave() {
        let fx = dash_fixture("2026-01-08", (None, None));
        let leave: Vec<_> = fx.leave.iter().map(|x| x.1.clone()).collect();
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        // Thu 8h, Fri vacation 0h, Sat/Sun off, Tue 6th red day with Vab leave still 0.
        let ds = [d("2026-01-08"), d("2026-01-09"), d("2026-01-10"), d("2026-01-11"), d("2026-01-06")];
        assert_eq!(expected_after_leave(&ds, &fx.cal, &leave, |_| 0.0), [8.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(expected_after_leave(&ds[..1], &fx.cal, &[], |_| 0.0), [8.0]); // without the leave list nothing changes
    }

    #[test]
    fn project_hours_sums_a_range_against_expected() {
        let fx = dash_fixture("2026-01-08", (None, None));
        let leave: Vec<_> = fx.leave.iter().map(|x| x.1.clone()).collect();
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        let v = project_hours(&fx.sessions, &fx.cal, &leave, (d("2026-01-01"), d("2026-01-08")), (d("2026-01-08"), 1.5));
        let ps: Vec<(String, f64)> = v["projects"].as_array().unwrap().iter().map(|p| (p["project"].as_str().unwrap().into(), (p["worked"].as_f64().unwrap() * 10.0).round() / 10.0)).collect();
        assert_eq!(ps, [("Acme".into(), 5.2), ("Beta".into(), 2.0), ("Other".into(), 1.0)]); // not December's Acme 9.0
        assert!((v["total"].as_f64().unwrap() - 8.2).abs() < 1e-9, "{v}");
        // Thu 1st (New Year's Day) and Tue 6th red days, the weekend off: Fri 2nd, Mon 5th, Wed 7th, Thu 8th.
        assert_eq!(v["expected"].as_f64(), Some(32.0));
    }

    #[test]
    fn dashboard_builds_the_week() {
        let v = dashboard(dash_fixture("2026-01-08", (None, None)));
        // The frontend contract (Time.svelte).
        assert_eq!(keys(&v), ["backup_error", "flex_total", "flex_week", "leave", "leave_time", "on_break", "profile", "profiles", "project", "projects", "since", "task", "today", "today_hours", "week"]);
        assert_eq!(keys(&v["week"][0]), ["date", "expected", "hours", "leave", "leave_hours"]);
        assert_eq!(keys(&v["projects"][0]), ["billable", "budget_hours", "budget_period", "code", "currency", "earned", "month", "project", "rate", "worked"]);
        let day = |i: usize, k: &str| v["week"][i][k].clone();
        let dates: Vec<_> = (0..7).map(|i| day(i, "date")).collect();
        assert_eq!(dates, (5..=11).map(|n| json!(format!("2026-01-{n:02}"))).collect::<Vec<_>>());
        let f = |x: Value| x.as_f64().unwrap();
        assert!((f(day(0, "hours")) - 4.2).abs() < 1e-9);
        assert_eq!((f(day(1, "expected")), day(1, "leave"), f(day(1, "leave_hours"))), (0.0, json!(""), 0.0)); // red day: no leave taken
        assert_eq!((f(day(3, "hours")), f(day(3, "expected"))), (1.5, 8.0)); // today: today_hours, not the log
        assert_eq!((f(day(4, "expected")), day(4, "leave"), f(day(4, "leave_hours"))), (0.0, json!("Vacation"), 8.0));
        assert_eq!((f(day(5, "expected")), f(day(6, "expected"))), (0.0, 0.0));
        // Worked descending; billable rounds with the carry across sessions (3.2 → 3.0, then 1.2 → 1.0 twice).
        let p: Vec<_> = v["projects"].as_array().unwrap().iter().map(|p| (p["project"].as_str().unwrap(), p["code"].as_str().unwrap(), f(p["worked"].clone()), f(p["billable"].clone()))).collect();
        assert_eq!(p.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), [("Acme", "A-1"), ("Beta", "Beta"), ("Other", "Other")]);
        assert!((p[0].2 - 5.2).abs() < 1e-9 && p[0].3 == 5.0 && p[1].3 == 2.0 && p[2].3 == 1.0, "{p:?}");
        // Flex by hand on the rounded days: 12-29 +1, 01-05 4-8, 01-06 +1 (red), 01-07 2-8, 01-08 1-8.
        assert_eq!((v["flex_total"].clone(), v["flex_week"].clone()), (json!(-15.0), json!(-16.0)));
        let fx = dash_fixture("2026-01-08", (None, None));
        let leave: Vec<_> = fx.leave.iter().map(|x| x.1.clone()).collect();
        let (total, week, _) = timeclock::flex(&fx.sessions, &fx.projects, &leave, &fx.cal, Some((fx.today - Duration::days(3), fx.today)));
        assert_eq!((f(v["flex_total"].clone()), f(v["flex_week"].clone())), (total, week));
        let today: Vec<_> = v["today"].as_array().unwrap().iter().map(|s| s["desc"].clone()).collect();
        assert_eq!(today, [json!("c")]);
        assert_eq!((v["profile"].clone(), v["profiles"].clone(), v["backup_error"].clone()), (json!("Work"), json!(["Work", "Home"]), json!("disk full")));
        assert_eq!(v["leave_time"], json!("7h 00m left today (not clocked in)."));
        assert_eq!(v["leave"][0], json!([0, { "from": "2026-01-09", "to": "2026-01-09", "kind": "Vacation" }]));
        assert_eq!((v["project"].clone(), v["on_break"].clone()), (Value::Null, Value::Null));
    }

    #[test]
    fn dashboard_week_runs_monday_to_sunday() {
        for (t, today_col) in [("2026-01-05", 0), ("2026-01-11", 6)] {
            let v = dashboard(dash_fixture(t, (None, None)));
            assert_eq!((v["week"][0]["date"].clone(), v["week"][6]["date"].clone()), (json!("2026-01-05"), json!("2026-01-11")), "{t}");
            assert_eq!(v["week"][today_col]["hours"], json!(1.5), "{t}");
        }
        // Monday: the week's flex is that one day; Sunday: the whole week.
        assert_eq!(dashboard(dash_fixture("2026-01-05", (None, None)))["flex_week"], json!(-4.0));
        assert_eq!(dashboard(dash_fixture("2026-01-11", (None, None)))["flex_week"], json!(-16.0));
        // week_start = "sunday": Sun 01-11 opens a new week (01-11..01-17), so its flex is that empty day, not the Monday week's -16.
        let v = dashboard(DashIn { week_start: chrono::Weekday::Sun, ..dash_fixture("2026-01-11", (None, None)) });
        assert_eq!((v["week"][0]["date"].clone(), v["week"][6]["date"].clone(), v["week"][0]["hours"].clone()), (json!("2026-01-11"), json!("2026-01-17"), json!(1.5)));
        assert_eq!(v["flex_week"], json!(0.0));
    }

    #[test]
    fn dashboard_and_status_show_the_clock() {
        let since = "2026-01-08T09:00:00".parse::<NaiveDateTime>().unwrap();
        let v = dashboard(dash_fixture("2026-01-08", (Some((since, "Acme".into(), "c".into())), None)));
        assert_eq!((v["project"].clone(), v["since"].clone(), v["task"].clone(), v["on_break"].clone()), (json!("Acme"), json!("2026-01-08T09:00:00"), json!("c"), Value::Null));
        let v = dashboard(dash_fixture("2026-01-08", (None, Some("Lunch".into()))));
        assert_eq!((v["project"].clone(), v["since"].clone(), v["on_break"].clone()), (Value::Null, Value::Null, json!("Lunch")));

        let v = status_json("Work", (Some((since, "Acme".into(), "c".into())), None, 1.5), None);
        assert_eq!(keys(&v), ["backup_error", "on_break", "profile", "project", "since", "task", "today"]);
        assert_eq!(v, json!({ "profile": "Work", "project": "Acme", "since": "2026-01-08T09:00:00", "task": "c", "on_break": null, "today": "1h 30m", "backup_error": null }));
        let v = status_json("Home", (None, Some("Lunch".into()), 0.25), Some("disk full".into()));
        assert_eq!(v, json!({ "profile": "Home", "project": null, "since": null, "task": null, "on_break": "Lunch", "today": "15m", "backup_error": "disk full" }));
    }

    fn iso(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn mon() -> NaiveDate {
        iso("2026-10-12")
    }

    #[test]
    fn dates_read_relative_to_a_given_today() {
        let t = mon();
        let n = t.and_hms_opt(9, 30, 0).unwrap();
        assert_eq!(date_at("+1d", t), Ok(iso("2026-10-13")));
        assert_eq!(date_at("fri", t), Ok(iso("2026-10-16")));
        assert_eq!(date_at("2026-12-24", t), Ok(iso("2026-12-24")));
        assert_eq!(date_at("", t), Ok(t)); // blank is today here, unlike opt_date_at
        assert_eq!(date_at("soon", t), Err("can't parse date: soon".into()));
        assert_eq!((opt_date_at("", n), opt_date_at("  ", n)), (Ok(None), Ok(None)));
        assert_eq!(opt_date_at("+1d 14:00", n), Ok(Some((iso("2026-10-13"), Some("14:00".into()), None, None))));
        assert_eq!(opt_date_at("soon", n), Err("can't read date \"soon\"".into()));
        assert_eq!(date_stamp_at("fri +1w", n).unwrap(), "<2026-10-16 Fri +1w>");
        assert_eq!(date_stamp_at("fri -3d", n).unwrap(), "<2026-10-16 Fri -3d>");
        assert_eq!(date_stamp_at("fri 14:00-15:30", n).unwrap(), "<2026-10-16 Fri 14:00-15:30>");
        assert_eq!(date_stamp_at("", n).unwrap(), "<2026-10-12 Mon>");
        assert!(date_stamp_at("soon", n).is_err());
        assert_eq!(date_preview_at(" ", n, false), "");
        assert_eq!(date_preview_at("fri", n, false), "Friday 16 October 2026");
        assert_eq!(date_preview_at("fri 14:00", n, false), "Friday 16 October 2026, 14:00");
        assert_eq!(date_preview_at("soon", n, false), "✗ can't read this date");
        assert_eq!(date_preview_at("fri 2pm", n, false), "Friday 16 October 2026, 14:00");
        assert_eq!(date_preview_at("fri 2px", n, false), "✗ can't read this date");
        assert_eq!(date_preview_at("fri +1w", n, false), "Friday 16 October 2026, every week");
        assert_eq!(date_preview_at("fri 9:00 ++2d", n, false), "Friday 16 October 2026, 09:00, every 2 days, catching up");
        assert_eq!(date_preview_at("today .+1m", n, false), "Monday 12 October 2026, 1 month after done");
        assert_eq!(date_preview_at("fri -3d", n, false), "Friday 16 October 2026, warn 3 days before");
        assert_eq!(date_preview_at("fri -3d", n, true), "Friday 16 October 2026, show 3 days later");
        assert_eq!(date_preview_at("fri 9:00 +1w -1w", n, false), "Friday 16 October 2026, 09:00, every week, warn 1 week before");
        assert_eq!(date_preview_at("in 2 hours", n, false), "Monday 12 October 2026, 11:30"); // #1627
        assert_eq!(date_stamp_at("in 15 hours", n).unwrap(), "<2026-10-13 Tue 00:30>");
        assert_eq!(date_at("in 2 hours", t), Err("can't parse date: in 2 hours".into())); // date-only
    }

    #[test]
    fn task_text_and_planning() {
        let (t, todo) = (mon(), vec!["NEXT".to_string(), "TODO".into()]);
        let n = t.and_hms_opt(9, 30, 0).unwrap();
        assert_eq!(task_text(&todo, "  ", None, vec![], "", "", n), Err("the task needs a title".into()));
        assert_eq!(task_text(&todo, "Call", Some(""), vec![], "", "", n), Ok("* NEXT Call\n".into())); // first keyword, empty priority dropped
        assert_eq!(task_text(&[], "Call", Some("A"), vec!["home".into()], "+1d", "fri 09:00", n), Ok("* [#A] Call :home:\nSCHEDULED: <2026-10-13 Tue> DEADLINE: <2026-10-16 Fri 09:00>\n".into()));
        assert_eq!(task_text(&[], "Water", None, vec![], "fri +1w", "", n), Ok("* Water\nSCHEDULED: <2026-10-16 Fri +1w>\n".into()));
        assert_eq!(task_text(&[], "Pay", None, vec![], "", "fri +1m -3d", n), Ok("* Pay\nDEADLINE: <2026-10-16 Fri +1m -3d>\n".into()));
        assert_eq!(task_text(&todo, "Call", None, vec![], "", "soon", n), Err("can't read date \"soon\"".into()));
        let set = "* TODO A\nDEADLINE: <2026-10-13 Tue>\n";
        assert_eq!(planning_at("* TODO A\n", 0, "DEADLINE", "+1d", n), Ok(set.into()));
        assert_eq!(planning_at(set, 0, "DEADLINE", " rm ", n), Ok("* TODO A\n".into()));
        assert_eq!(planning_at(set, 0, "DEADLINE", "soon", n), Err("can't parse date".into()));
        assert_eq!(planning_at(set, 0, "DEADLINE", "in 30 min", n), Ok("* TODO A\nDEADLINE: <2026-10-12 Mon 10:00>\n".into()));
        assert_eq!(task_text(&[], "Call", None, vec![], "in 1h", "", n), Ok("* Call\nSCHEDULED: <2026-10-12 Mon 10:30>\n".into()));
        // `norepeat` drops the repeater (#474); alone it keeps date, time and warning cookie.
        let rep = "* TODO A\nSCHEDULED: <2026-10-05 Mon 09:00 .+1w/2w -3d>\n";
        assert_eq!(planning_at(rep, 0, "SCHEDULED", "norepeat", n), Ok("* TODO A\nSCHEDULED: <2026-10-05 Mon 09:00 -3d>\n".into()));
        assert_eq!(planning_at(rep, 0, "SCHEDULED", "fri norepeat", n), Ok("* TODO A\nSCHEDULED: <2026-10-16 Fri -3d>\n".into()));
        assert_eq!(planning_at(set, 0, "DEADLINE", "norepeat", n), Ok(set.into())); // nothing to drop
        assert_eq!(planning_at("* TODO A\n", 0, "DEADLINE", "norepeat", n), Ok("* TODO A\n".into()));
        assert!(org::read_date("norepeat", t).is_none()); // other date prompts still reject it
        // Drop on a repeating stuck task (#1067): norepeat first, then the cancel keyword really cancels.
        let kw = org::Kw { todo: vec!["TODO".into()], done: vec!["DONE".into(), "CANCELLED".into()] };
        let r = planning_at("* TODO A\nSCHEDULED: <2026-10-05 Mon +1w>\n", 0, "SCHEDULED", "norepeat", n).unwrap();
        let r = org::set_keyword(&r, 0, &kw, Some("CANCELLED"), t.and_hms_opt(9, 0, 0).unwrap(), true);
        assert!(r.starts_with("* CANCELLED A") && !r.contains("+1w") && !r.contains("LAST_REPEAT"), "{r}");
    }

    #[test]
    fn open_args_resolves_lexically_and_skips_junk() {
        let d = std::env::temp_dir().join(format!("margin-open-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.org"), "").unwrap();
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let r = open_args(&a(&["margin", "--capture", "a.org:42", "sub/../a.org", "./a.org", "nope.org", "a.org:x"]), &d);
        assert_eq!(r, vec![(d.join("a.org"), Some(42)), (d.join("a.org"), None), (d.join("a.org"), None), (d.join("a.org"), None)]);
        assert!(r.iter().all(|(p, _)| !p.components().any(|c| c == Component::ParentDir)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn deeplinks_open_notes_by_file_or_id_and_nothing_else() {
        use Deep::*;
        assert_eq!(parse_deeplink("margin://open?file=sub%2Fa%20b.org&line=3"), Ok(File("sub/a b.org".into(), Some(3))));
        assert_eq!(parse_deeplink("margin://open/?id=4f2a-%C3%A5#x"), Ok(Id("4f2a-å".into())));
        assert_eq!(parse_deeplink("margin://open?file=c++.org"), Ok(File("c++.org".into(), None)));
        assert_eq!(parse_deeplink("margin://capture?template=r&url=https%3A%2F%2Fa.b&title=T%20x&body=l1%0D%0Al2"),
            Ok(Capture { template: Some("r".into()), url: "https://a.b".into(), title: "T x".into(), body: "l1\nl2".into() }));
        assert_eq!(parse_deeplink("margin://capture"), Ok(Capture { template: None, url: "".into(), title: "".into(), body: "".into() }));
        let Ok(Capture { body, .. }) = parse_deeplink(&format!("margin://capture?body={}", "å".repeat(9000))) else { panic!() };
        assert_eq!(body.len(), 8192);
        assert!(parse_deeplink("margin://capture?body=%zz").is_err());
        for bad in ["margin://open?file=a%2", "margin://open?file=a%zz", "margin://open?file=%FF", "margin://open?file=a&line=x", "margin://open", "margin://open?file=", "margin://open?file=a&id=b", "https://open?file=a"] {
            assert!(parse_deeplink(bad).is_err(), "{bad}");
        }
        let d = std::env::temp_dir().join(format!("margin-deep-{}", std::process::id()));
        let notes = d.join("notes");
        std::fs::create_dir_all(notes.join("sub")).unwrap();
        std::fs::create_dir_all(d.join("data")).unwrap();
        std::fs::write(notes.join("sub/a.org"), "").unwrap();
        std::fs::write(d.join("data/time.log"), "").unwrap();
        let t = |f: &str, l| deeplink_target(&notes, File(f.into(), l));
        assert_eq!(t("sub/a.org", Some(3)), Ok(json!({ "path": notes.join("sub/a.org"), "line": 2, "ok": true })));
        assert_eq!(t("./sub/a.org", None), Ok(json!({ "path": notes.join("sub/a.org"), "line": null, "ok": true })));
        for bad in ["../data/time.log", "sub/../../data/time.log", d.join("data/time.log").to_str().unwrap(), notes.join("sub/a.org").to_str().unwrap(), "nope.org", "sub"] {
            assert!(t(bad, None).is_err(), "{bad}");
        }
        assert_eq!(deeplink_target(&notes, Id("x".into())), Ok(json!({ "id": "x" })));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn capture_file_fills_the_pattern_under_notes() {
        let (n, now) = (Path::new("/n"), mon().and_hms_opt(14, 30, 0).unwrap());
        assert_eq!(capture_file(n, "daily/%Y-%m-%d.org", None, now), Ok(PathBuf::from("/n/daily/2026-10-12.org")));
        assert_eq!(capture_file(n, "daily/%Y-%m-%d.org", Some("+1d"), now), Ok(PathBuf::from("/n/daily/2026-10-13.org")));
        assert_eq!(capture_file(n, "%a-%H%M.org", Some("fri"), now), Ok(PathBuf::from("/n/Fri-1430.org"))); // now's time kept
        assert_eq!(capture_file(n, "%Q.org", None, now), Err("bad date format in %Q.org".into()));
        assert_eq!(capture_file(n, "x.org", Some("soon"), now), Err("can't parse date: soon".into()));
    }

    #[test]
    fn journal_template_fills_new_notes_for_their_day() {
        let dir = std::env::temp_dir().join(format!("margin-jt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("d.org");
        crate::notes::write_note(&p, "d").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
        append_journal_template(&p, "* Plan %t %^{x}%?", day).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.ends_with("* Plan <2026-03-04 Wed> \n"), "{t:?}");
        append_journal_template(&p, "  ", day).unwrap(); // empty template: untouched
        assert_eq!(std::fs::read_to_string(&p).unwrap(), t);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn journal_template_prefers_weekday_file() {
        let dir = std::env::temp_dir().join(format!("margin-jtw-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("templates/journal")).unwrap();
        std::fs::write(dir.join("templates/journal/mon.org"), "* Monday plan").unwrap();
        std::fs::write(dir.join("templates/journal/tue.org"), "  \n").unwrap();
        let mut c = config::Config { notes_dir: dir.to_string_lossy().into(), journal_template: "* Default".into(), ..Default::default() };
        let d = |n| NaiveDate::from_ymd_opt(2026, 3, n).unwrap(); // 2026-03-02 is a Monday
        assert_eq!(journal_template_for(&c, d(2)), "* Monday plan");
        assert_eq!(journal_template_for(&c, d(3)), "* Default"); // blank file
        assert_eq!(journal_template_for(&c, d(4)), "* Default"); // missing file
        c.templates_dir = "".into();
        assert_eq!(journal_template_for(&c, d(2)), "* Default"); // no templates folder
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn daily_paths_are_direct_children_of_the_daily_dir() {
        let n = Path::new("/n/notes");
        assert!(is_daily_path(n, "daily", Path::new("/n/notes/daily/2026-03-04.org")));
        assert!(is_daily_path(n, "journal/daily/", Path::new("/n/notes/journal/daily/x.org")));
        assert!(!is_daily_path(n, "daily", Path::new("/n/notes/daily/sub/x.org")));
        assert!(!is_daily_path(n, "daily", Path::new("/n/notes/x.org")));
        assert!(!is_daily_path(n, "", Path::new("/n/notes/x.org")));
        assert!(!is_daily_path(n, "/", Path::new("/n/notes/x.org")));
    }

    #[test]
    fn guard_keeps_paths_under_the_roots() {
        let roots = [PathBuf::from("/n/notes"), PathBuf::from("/d"), PathBuf::from("/c")];
        for ok in ["/n/notes/a.org", "/n/notes/sub/b.org", "/n/notes", "/d/work/timelog", "/c/config.toml"] {
            assert_eq!(check_in(&roots, Path::new(ok)), Ok(()), "{ok}");
        }
        // `..` even when it would land inside; prefixes count per component (notes2 isn't notes); relative paths.
        for bad in ["/etc/passwd", "/n/notes/../notes/a.org", "/n/notes/sub/../b.org", "/n/notes2/a.org", "/n/a.org", "n/notes/a.org", "a.org", ""] {
            assert_eq!(check_in(&roots, Path::new(bad)), Err(format!("{bad} is outside the notes/data/config dirs")), "{bad}");
        }
        // Renames are scoped to the notes folder, though check_in allows data and config.
        let notes = Path::new("/n/notes");
        assert_eq!(in_notes(notes, Path::new("/n/notes/sub/a.org")), Ok(()));
        for p in ["/d/work/timelog", "/c/config.toml", "/n/notes2/a.org"] {
            assert_eq!(in_notes(notes, Path::new(p)), Err(format!("{p} isn't in the notes folder")));
        }
        assert!(check_in(&roots, Path::new("/d/work/timelog")).is_ok() && check_in(&roots, Path::new("/c/config.toml")).is_ok());
    }

    #[test]
    fn csv_target_resolves_relative_names_into_export_dir() {
        let d = Path::new("/home/u/Desktop");
        assert_eq!(csv_target("r.csv".into(), d), d.join("r.csv"));
        assert_eq!(csv_target("/x/r.csv".into(), d), PathBuf::from("/x/r.csv"));
        assert!(csv_dest(&csv_target("../r.csv".into(), d), &[]).is_err());
    }

    #[test]
    fn publish_dest_stays_out_of_the_app_folders() {
        let t = std::env::temp_dir();
        let roots = [t.join("notes"), t.join("timeclock")];
        assert!(publish_dest(&t.join("site"), &roots).is_ok());
        for bad in [PathBuf::new(), "site".into(), t.join("notes/site"), t.join("timeclock"), t.join("x/../notes/site")] {
            assert!(publish_dest(&bad, &roots).is_err(), "{}", bad.display());
        }
    }

    #[test]
    fn csv_dest_allows_any_absolute_csv_outside_data_and_config() {
        let t = std::env::temp_dir();
        let (data, cfg) = (t.join("d"), t.join("c"));
        let forbidden = [data.clone(), cfg.clone()];
        for ok in [t.join("Desktop/time_work.csv"), t.join("new/dir/x.CSV"), t.join("d2/x.csv")] {
            assert_eq!(csv_dest(&ok, &forbidden), Ok(()), "{}", ok.display());
        }
        for bad in [PathBuf::from("time.csv"), t.join("Desktop/../x.csv"), t.join("x.org"), t.join("x"), cfg.join("config.toml"), data.join("x.csv"), cfg.join("x.csv")] {
            assert!(csv_dest(&bad, &forbidden).is_err(), "{}", bad.display());
        }
    }

    /// Pins today's behaviour: the paths are compared as written, symlinks are not resolved.
    #[cfg(unix)]
    #[test]
    fn guard_compares_paths_as_written() {
        let dir = std::env::temp_dir().join(format!("margin-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (notes, outside) = (dir.join("notes"), dir.join("outside"));
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&notes, dir.join("link")).unwrap();
        std::os::unix::fs::symlink(&outside, notes.join("out")).unwrap();
        let roots = [notes.clone()];
        assert!(check_in(&roots, &dir.join("link/a.org")).is_err()); // the notes folder by another name
        assert!(check_in(&roots, &notes.join("out/a.org")).is_ok()); // a link inside pointing out
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_checked_refuses_unreadable_file() {
        let dir = std::env::temp_dir().join(format!("margin-unreadable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bad.org");
        std::fs::write(&f, [0xE5, 0x0A]).unwrap();
        let e = write_checked(&f, "new\n".into(), Some("")).unwrap_err();
        assert!(e.starts_with("unreadable") && e != "changed-on-disk", "{e}");
        assert_eq!(std::fs::read(&f).unwrap(), [0xE5, 0x0A]);
        write_checked(&dir.join("new.org"), "x\n".into(), Some("")).unwrap(); // missing: still created
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_or_empty_and_ensure_id() {
        let dir = std::env::temp_dir().join(format!("margin-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.org"), "x\n").unwrap();
        assert_eq!(read_or_empty(&dir.join("a.org")), Ok("x\n".into()));
        assert_eq!(read_or_empty(&dir.join("missing.org")), Ok(String::new()));
        assert!(read_or_empty(&dir).is_err()); // a folder
        let _ = std::fs::remove_dir_all(&dir);
        let (text, id) = notes_ensure_id("* A\n".into());
        assert!(text.contains(&id));
        assert_eq!(notes_ensure_id(text.clone()), (text, id));
    }

    #[test]
    fn attach_in_numbers_clashes_retries_races_and_rolls_back() {
        let notes = std::env::temp_dir().join(format!("margin-attach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&notes);
        let note = notes.join("n.org");
        let put = |dst: &Path| std::fs::write(dst, "x");
        let exists = |p: &Path| p.exists();
        let at = |taken: &dyn Fn(&Path) -> bool, w: &dyn Fn(&Path) -> std::io::Result<()>| {
            attach_in(&notes, "att", "", &note, "a.png", taken, w)
        };
        assert_eq!(at(&exists, &put).unwrap(), "att/n/a.png");
        assert_eq!(at(&exists, &put).unwrap(), "att/n/a-1.png");
        // Stale `taken` says free for an existing file once: create_new fails and the loop asks again.
        let calls = std::cell::Cell::new(0);
        let stale = |p: &Path| {
            calls.set(calls.get() + 1);
            calls.get() > 1 && p.exists()
        };
        assert_eq!(at(&stale, &put).unwrap(), "att/n/a-2.png");
        // A failing write removes the reserved file and reports it.
        let err = at(&exists, &|_| Err(std::io::Error::other("disk full"))).unwrap_err();
        assert!(err.contains("disk full"), "{err}");
        assert!(!notes.join("att/n/a-3.png").exists());
        let _ = std::fs::remove_dir_all(&notes);
    }

    #[test]
    fn attachment_files_skips_trash_and_unused_ignores_linked() {
        let root = std::env::temp_dir().join(format!("margin-attfiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for f in ["att/a/x.png", "att/a/y.png", "att/b/deep/z.png", "att/.trash/a/old.png"] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "").unwrap();
        }
        let att = root.join("att");
        let mut files = attachment_files(&att);
        files.sort();
        assert_eq!(files, [att.join("a/x.png"), att.join("a/y.png"), att.join("b/deep/z.png")]);
        let (n1, n2) = (root.join("one.org"), root.join("two.org"));
        let notes = [(n1.as_path(), "see [[file:att/a/x.png]]"), (n2.as_path(), "[[att/b/deep/z.png][pic]]")];
        assert_eq!(attach::unused(&notes, &files), [att.join("a/y.png")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn image_dirs_and_trash_roots() {
        let root = std::env::temp_dir().join(format!("margin-imgdirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["images", "work/images", "work/images/.trash", ".hidden/images", "att", "imagesx"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let mut dirs = image_dirs(&root, "images");
        dirs.sort();
        assert_eq!(dirs, [root.join("images"), root.join("work/images")]);
        assert!(image_dirs(&root, "").is_empty());
        let att = root.join("att");
        let tr = |f: &str| trash_root(&root, &att, "images", &root.join(f));
        assert_eq!(tr("att/n/a.png").unwrap(), att);
        assert_eq!(tr("work/images/a.png").unwrap(), root.join("work/images"));
        assert_eq!(tr("images/a.png").unwrap(), root.join("images"));
        assert!(tr("work/a.png").is_err());
        assert!(trash_root(&root, &att, "images", Path::new("/images/a.png")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn cfg(notes: &Path, data: &Path, profiles: &str) -> Config {
        toml::from_str(&format!("notes_dir = {:?}\ndata_dir = {:?}\nprofiles = [{profiles}]", notes, data)).unwrap()
    }

    #[test]
    fn setup_clocks_out_in_old_folder_and_warns_about_orphans() {
        let dir = std::env::temp_dir().join(format!("margin-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (n1, d1, n2, d2) = (dir.join("n1"), dir.join("d1"), dir.join("n2"), dir.join("d2"));
        let old = cfg(&n1, &d1, "\"Work\", \"Home\"");
        let tc = Tc { dir: d1.join("work"), diary: n1.join("dagbok-work.org"), cal: timeclock::Calendar::new(8.0, &[]) };
        tc.clock_in("Acme", "", None).unwrap();
        // Same folders, profile kept: nothing happens.
        assert!(!clock_out_before_setup(&tc, &old, &cfg(&n1, &d1, "\"Work\""), "Work").unwrap());
        assert!(tc.current().is_some());
        // An empty profile list (hand-edited) is no constraint either; a folder change still closes.
        assert!(!clock_out_before_setup(&tc, &old, &cfg(&n1, &d1, ""), "Work").unwrap());
        assert!(tc.current().is_some());
        // Data dir changes: the old log is closed.
        let new = cfg(&n2, &d2, "\"Work\"");
        assert!(clock_out_before_setup(&tc, &old, &new, "Work").unwrap());
        assert!(tc.current().is_none());
        // Old folders hold files, new ones are empty: warned; unchanged folders: not.
        std::fs::create_dir_all(&n2).unwrap();
        std::fs::create_dir_all(&d2).unwrap();
        let w = orphan_warning(&old, &new);
        assert!(w.contains(n1.to_str().unwrap()) && w.contains(d1.to_str().unwrap()), "{w}");
        assert_eq!(orphan_warning(&old, &old), "");
        // Dropping the open profile closes it too, and empty old folders warn about nothing.
        tc.clock_in("Acme", "", None).unwrap();
        assert!(clock_out_before_setup(&tc, &old, &cfg(&n1, &d1, "\"Home\""), "Work").unwrap());
        assert!(tc.current().is_none());
        let (n3, d3) = (dir.join("n3"), dir.join("d3")); // fresh defaults: created but empty
        std::fs::create_dir_all(&n3).unwrap();
        std::fs::create_dir_all(&d3).unwrap();
        assert_eq!(orphan_warning(&cfg(&n3, &d3, "\"Work\""), &old), "");
        // Dropped profile keeps its log folder.
        let w = orphan_warning(&old, &cfg(&n1, &d1, "\"Home\""));
        assert!(w.contains(d1.join("work").to_str().unwrap()), "{w}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
