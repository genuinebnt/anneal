//! The Vim tutor's content (`content/vim`): tracks of sections of lessons, each lesson a list of reps.
//!
//! A teaching track (`kind = "teaches"`) holds lessons; a practice track (`kind = "practice"`, such as Vim Jungle) holds
//! levels in the same format, with a `phase`, the ghost's speed and the lessons that open each level (`requires`). A rep starts from a
//! file and a cursor and is done when the text equals `expect` or the cursor reaches `target`, in Normal mode. The format
//! is described in `content/vim/README.md`; `tools/vim/verify.py` checks every rep in Neovim and
//! `tools/vim/verify_engine.mjs` runs every one through the browser's Neovim (compiled to WebAssembly) the same way.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::Issue;

/// How long the ghost thinks before its first key, and how long it takes a key, unless a level says otherwise.
pub const GHOST_PAUSE: f64 = 0.6;
pub const GHOST_KEY: f64 = 0.2;

/// Everything under `content/vim`.
#[derive(Debug, Default)]
pub struct VimCatalog {
    /// In folder order.
    pub tracks: Vec<VimTrack>,
    /// The owner's LazyVim keys (`profiles/mine.json`), as read out of their Neovim.
    pub profile: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VimTrack {
    pub id: String,
    pub title: String,
    /// `teaches`, `practice`, `tips`, `coding`, `test`.
    pub kind: String,
    pub summary: String,
    /// `browser` or `neovim`: where the track's reps can run.
    pub engine: String,
    /// Shown in the app. Unpublished tracks are kept out of every list and of practice.
    pub published: bool,
    /// For a practice track, the teaching track it practises.
    pub practice_for: Option<String>,
    pub sections: Vec<VimSection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VimSection {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub lessons: Vec<VimLesson>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VimLesson {
    /// `<track>/<number>`, e.g. `vim-basics/17`. Progress is stored under it.
    pub id: String,
    pub title: String,
    /// `learn`, `practice`, `golf`, `test`, `tip`, or a practice track's `level`.
    pub kind: String,
    pub new_keys: Vec<String>,
    /// How many reps at the start show the keys (the keyboard guide follows it).
    pub guided: u32,
    pub why: String,
    pub config_note: Option<String>,
    /// False for a lesson that gives no stars (it is done once every rep is).
    pub stars: bool,
    /// A practice level's phase: `blocked`, `serial`, `mixed` or `ghost`.
    pub phase: Option<String>,
    /// The ghost's thinking time before its first key and its time a key, in seconds.
    pub ghost_pause: f64,
    pub ghost_per_key: f64,
    /// Lessons that must be passed before this level opens (practice tracks).
    pub requires: Vec<String>,
    /// A practice level's patterns (named like Vim Basics' `new_keys`), and every key its pars may use.
    pub drills: Vec<String>,
    pub keys: Vec<String>,
    /// The generator's seed for a practice level.
    pub seed: Option<u64>,
    pub reps: Vec<VimRep>,
}

/// Where a rep ends: a whole file, a cursor position, or (for a rep that runs only in Neovim) what its goal says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepEnd {
    Text(String),
    Cursor([u32; 2]),
    Goal,
}

#[derive(Debug, Clone, Serialize)]
pub struct VimRep {
    /// `<lesson id>#<n>`, `n` from 1.
    pub id: String,
    pub goal: String,
    pub start: String,
    /// Line and column, both from 1; the column counts bytes, as Neovim does.
    pub cursor: [u32; 2],
    pub end: RepEnd,
    /// The par route in the lesson notation: commands, and typed text in double quotes.
    pub par: String,
    /// Checked in Neovim, and so run and scored in the browser's Neovim (false: a rep to do in your own Neovim).
    pub verify: bool,
    /// Whether the rep counts toward stars.
    pub stars: bool,
    /// The set-up a rep runs on (content/vim/README.md, "Files, marks and windows"): `file`, `files`, `alternate`,
    /// `marks`, `windows`. A rep with any of them runs on real files, as `tools/vim/verify.py` runs it; `None` for a
    /// rep in a scratch buffer.
    pub fixtures: Option<serde_json::Value>,
    /// What else is checked at the end: `expect_files`, `end_file`, `end_alternate`, `layout`, `end_window`, `tabs`,
    /// `top_line`, `equal`.
    pub checks: Option<serde_json::Value>,
    /// The result depends on the screen's height (a key such as `H` or `Ctrl-d`, a window resized or evened out, a check
    /// of scrolling or of even splits), so the rep runs on the checker's 24 rows; every other rep fits the pane at the
    /// learner's font (tools/vim/verify_engine.mjs checks every rep at a small pane against native Neovim).
    pub screen: bool,
    /// The result depends on the screen's width too (windows side by side in a rep whose keys or checks depend on the
    /// screen), so it runs on the checker's 160 columns as well; every other rep fits the pane at the learner's font.
    pub wide: bool,
    /// How the rep's time is shared among its keys ([`key_shares`]).
    pub shares: Vec<(String, f64)>,
    /// The buffer's file name, when the rep names one.
    pub file: Option<String>,
    /// A practice rep's pattern, and where its snippet comes from (`path:line`).
    pub drill: Option<String>,
    pub source: Option<String>,
    /// The keys the par route exercises, normalised (`3w` is `w`, `f(` is `f`); see [`command_keys`].
    pub keys: Vec<String>,
}

#[derive(Deserialize)]
struct TrackFile {
    id: Option<String>,
    title: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    summary: String,
    #[serde(default = "browser")]
    engine: String,
    #[serde(default)]
    published: bool,
    #[serde(default)]
    practice_for: Option<String>,
}

fn browser() -> String {
    "browser".into()
}

#[derive(Deserialize)]
struct SectionFile {
    id: Option<String>,
    title: String,
    #[serde(default)]
    summary: String,
}

#[derive(Deserialize)]
struct LessonFile {
    id: Option<String>,
    title: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    new_keys: Vec<String>,
    #[serde(default)]
    guided: u32,
    #[serde(default)]
    why: String,
    config_note: Option<String>,
    #[serde(default = "yes")]
    stars: bool,
    phase: Option<String>,
    ghost_pause: Option<f64>,
    ghost_per_key: Option<f64>,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    drills: Vec<String>,
    #[serde(default)]
    keys: Vec<String>,
    seed: Option<u64>,
    #[serde(default)]
    rep: Vec<RepFile>,
}

#[derive(Deserialize)]
struct RepFile {
    goal: String,
    start: String,
    cursor: [u32; 2],
    expect: Option<String>,
    target: Option<[u32; 2]>,
    par: String,
    #[serde(default = "yes")]
    verify: bool,
    #[serde(default = "yes")]
    stars: bool,
    /// A practice rep's pattern, and the file and line its snippet was cut from.
    drill: Option<String>,
    source: Option<String>,
    /// The buffer's file name: the rep runs on that file, as `tools/vim/verify.py` runs it.
    file: Option<String>,
    /// Set-up and checks on files, marks and windows: other files, the alternate file, marks, windows, and what is
    /// checked about them at the end (content/vim/README.md, "Files, marks and windows").
    files: Option<toml::Value>,
    alternate: Option<toml::Value>,
    marks: Option<toml::Value>,
    windows: Option<toml::Value>,
    expect_files: Option<toml::Value>,
    end_file: Option<toml::Value>,
    end_alternate: Option<toml::Value>,
    layout: Option<toml::Value>,
    end_window: Option<toml::Value>,
    tabs: Option<toml::Value>,
    top_line: Option<toml::Value>,
    equal: Option<toml::Value>,
}

impl RepFile {
    /// The rep's set-up on files, marks and windows, as JSON, or `None` when it runs in a scratch buffer. The file is
    /// `scratch.txt` when the rep names none, as `tools/vim/verify.py` names it.
    fn fixtures(&self) -> Option<serde_json::Value> {
        let set = [("files", &self.files), ("alternate", &self.alternate), ("marks", &self.marks), ("windows", &self.windows)];
        if self.file.is_none() && set.iter().all(|(_, v)| v.is_none()) {
            return None;
        }
        let mut out = serde_json::Map::new();
        out.insert("file".into(), self.file.clone().unwrap_or_else(|| "scratch.txt".into()).into());
        for (k, v) in set {
            if let Some(v) = v {
                // one window command may be written as a string
                let v = match (k, v) {
                    ("windows", toml::Value::String(s)) => serde_json::json!([s]),
                    _ => serde_json::to_value(v).unwrap_or_default(),
                };
                out.insert(k.into(), v);
            }
        }
        Some(out.into())
    }

    /// The end checks besides `expect` and `target`, as JSON, or `None`.
    fn checks(&self) -> Option<serde_json::Value> {
        let all = [
            ("expect_files", &self.expect_files),
            ("end_file", &self.end_file),
            ("end_alternate", &self.end_alternate),
            ("layout", &self.layout),
            ("end_window", &self.end_window),
            ("tabs", &self.tabs),
            ("top_line", &self.top_line),
            ("equal", &self.equal),
        ];
        let out: serde_json::Map<String, serde_json::Value> = all.into_iter().filter_map(|(k, v)| v.as_ref().map(|v| (k.to_owned(), serde_json::to_value(v).unwrap_or_default()))).collect();
        (!out.is_empty()).then(|| out.into())
    }
}

fn yes() -> bool {
    true
}

fn sorted(dir: &Path, want_dirs: bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir() == want_dirs).collect();
    // `100-test.toml` comes after `99-…`: order by the leading number, then by name
    out.sort_by_key(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        let n: u64 = name.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(u64::MAX);
        (n, name)
    });
    out
}

fn read<T: for<'de> Deserialize<'de>>(path: &Path, issues: &mut Vec<Issue>) -> Option<T> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            issues.push(Issue { path: path.to_path_buf(), message: e.to_string() });
            return None;
        }
    };
    match toml::from_str(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            issues.push(Issue { path: path.to_path_buf(), message: e.message().to_owned() });
            None
        }
    }
}

/// The lines of a file, without its final newline (the comparison `verify.py` makes).
pub fn lines_of(text: &str) -> Vec<&str> {
    text.strip_suffix('\n').unwrap_or(text).split('\n').collect()
}

/// Loads `<root>/vim`. A missing folder is an empty catalog; every problem with a file is an issue, and that file is left out.
pub(crate) fn load(root: &Path, issues: &mut Vec<Issue>) -> VimCatalog {
    let dir = root.join("vim");
    let profile = std::fs::read_to_string(dir.join("profiles").join("mine.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    let mut tracks = Vec::new();
    for tdir in sorted(&dir.join("tracks"), true) {
        let Some(meta) = read::<TrackFile>(&tdir.join("_track.toml"), issues) else { continue };
        let tid = meta.id.unwrap_or_else(|| name_of(&tdir));
        let lessons_in = |dir: &Path, issues: &mut Vec<Issue>| {
            let mut lessons = Vec::new();
            for path in sorted(dir, false) {
                if path.extension().is_none_or(|x| x != "toml") || path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('_')) {
                    continue;
                }
                let Some(lf) = read::<LessonFile>(&path, issues) else { continue };
                match lesson(&tid, &path, lf) {
                    Ok(l) => lessons.push(l),
                    Err(message) => issues.push(Issue { path, message }),
                }
            }
            lessons
        };
        let mut sections = Vec::new();
        // a track without sections (Get there) keeps its levels beside `_track.toml`: one section of them
        let loose = lessons_in(&tdir, issues);
        if !loose.is_empty() {
            sections.push(VimSection { id: "levels".into(), title: "Levels".into(), summary: String::new(), lessons: loose });
        }
        for sdir in sorted(&tdir, true) {
            let Some(sm) = read::<SectionFile>(&sdir.join("_section.toml"), issues) else { continue };
            let lessons = lessons_in(&sdir, issues);
            sections.push(VimSection { id: sm.id.unwrap_or_else(|| name_of(&sdir)), title: sm.title, summary: sm.summary, lessons });
        }
        tracks.push(VimTrack {
            id: tid,
            title: meta.title,
            kind: meta.kind,
            summary: meta.summary,
            engine: meta.engine,
            published: meta.published,
            practice_for: meta.practice_for,
            sections,
        });
    }
    let cat = VimCatalog { tracks, profile };
    check(&dir, &cat, issues);
    cat
}

fn name_of(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned()
}

fn lesson(track: &str, path: &Path, f: LessonFile) -> Result<VimLesson, String> {
    let id = f.id.unwrap_or_else(|| {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        format!("{track}/{}", stem.split('-').next().unwrap_or(stem))
    });
    if f.rep.is_empty() {
        return Err(format!("{id} has no reps"));
    }
    let ghost_per_key = f.ghost_per_key.unwrap_or(GHOST_KEY);
    let ghost_pause = f.ghost_pause.unwrap_or(GHOST_PAUSE);
    if !(0.01..=5.0).contains(&ghost_per_key) || !(0.0..=10.0).contains(&ghost_pause) {
        return Err(format!("{id}: the ghost's times must be 0.01 to 5 s a key and 0 to 10 s before the first"));
    }
    let mut reps = Vec::new();
    for (i, r) in f.rep.into_iter().enumerate() {
        let rid = format!("{id}#{}", i + 1);
        let fixtures = r.fixtures();
        let checks = r.checks();
        let end = match (r.expect.clone(), r.target) {
            (Some(text), None) => RepEnd::Text(text),
            (None, Some(at)) => RepEnd::Cursor(at),
            (Some(_), Some(_)) => return Err(format!("{rid} has both expect and target")),
            (None, None) if !r.verify || checks.is_some() => RepEnd::Goal,
            (None, None) => return Err(format!("{rid} has neither expect nor target")),
        };
        let lines = lines_of(&r.start);
        let fits = |[line, col]: [u32; 2]| line >= 1 && col >= 1 && lines.get(line as usize - 1).is_some_and(|l| col as usize <= l.len().max(1));
        // a start column past the end of its line is where Neovim puts the cursor anyway: on the last character
        let on_a_line = |[line, col]: [u32; 2]| line >= 1 && col >= 1 && (line as usize) <= lines.len();
        if !on_a_line(r.cursor) {
            return Err(format!("{rid}: the cursor {:?} is outside the start text", r.cursor));
        }
        if let RepEnd::Cursor(at) = end
            && !fits(at)
        {
            return Err(format!("{rid}: the target {at:?} is outside the text"));
        }
        if r.par.trim().is_empty() {
            return Err(format!("{rid} has no par"));
        }
        let keys = command_keys(&r.par);
        let resized = |c: &str| c.contains("res") || ["<C-w>_", "<C-w>+", "<C-w>-", "<C-w>=", "<C-w>|"].iter().any(|k| c.contains(k));
        let windows_resized = match &r.windows {
            Some(toml::Value::String(c)) => resized(c),
            Some(toml::Value::Array(cs)) => cs.iter().any(|c| c.as_str().is_some_and(resized)),
            _ => false,
        };
        let screen = uses_screen(&r.par) || r.top_line.is_some() || r.equal.is_some() || windows_resized || resized(&r.par);
        let wide = side_by_side(&r) && (uses_screen(&r.par) || r.top_line.is_some());
        reps.push(VimRep {
            fixtures,
            checks,
            screen,
            wide,
            shares: key_shares(&r.par),
            file: r.file,
            drill: r.drill,
            source: r.source,
            id: rid,
            goal: r.goal,
            start: r.start,
            cursor: r.cursor,
            end,
            par: r.par,
            verify: r.verify,
            stars: r.stars,
            keys,
        });
    }
    Ok(VimLesson {
        id,
        title: f.title,
        kind: f.kind,
        new_keys: f.new_keys,
        guided: f.guided,
        why: f.why.trim().to_owned(),
        config_note: f.config_note,
        stars: f.stars,
        phase: f.phase,
        ghost_pause,
        ghost_per_key,
        requires: f.requires,
        drills: f.drills,
        keys: f.keys,
        seed: f.seed,
        reps,
    })
}

/// Ids are unique, and a level's `requires` names lessons that exist.
fn check(dir: &Path, cat: &VimCatalog, issues: &mut Vec<Issue>) {
    let mut seen = HashSet::new();
    for t in &cat.tracks {
        if !seen.insert(format!("track {}", t.id)) {
            issues.push(Issue { path: dir.join("tracks").join(&t.id), message: format!("track id {} is used twice", t.id) });
        }
    }
    let lessons: HashMap<&str, &VimLesson> = cat.lessons().map(|(_, _, l)| (l.id.as_str(), l)).collect();
    let mut ids = HashSet::new();
    for (t, _, l) in cat.lessons() {
        if !ids.insert(l.id.as_str()) {
            issues.push(Issue { path: dir.join("tracks").join(&t.id), message: format!("lesson id {} is used twice", l.id) });
        }
        for u in &l.requires {
            if !lessons.contains_key(u.as_str()) {
                issues.push(Issue { path: dir.join("tracks").join(&t.id), message: format!("{} opens after {u}, which does not exist", l.id) });
            }
        }
    }
}

impl VimCatalog {
    /// Every lesson with its track and section, in order.
    pub fn lessons(&self) -> impl Iterator<Item = (&VimTrack, &VimSection, &VimLesson)> {
        self.tracks.iter().flat_map(|t| t.sections.iter().flat_map(move |s| s.lessons.iter().map(move |l| (t, s, l))))
    }

    pub fn lesson(&self, id: &str) -> Option<(&VimTrack, &VimSection, &VimLesson)> {
        self.lessons().find(|(_, _, l)| l.id == id)
    }

    /// The lesson a rep id (`<lesson>#<n>`) belongs to, and the rep.
    pub fn rep(&self, id: &str) -> Option<(&VimLesson, &VimRep)> {
        let (lesson, _) = id.rsplit_once('#')?;
        let (_, _, l) = self.lesson(lesson)?;
        l.reps.iter().find(|r| r.id == id).map(|r| (l, r))
    }
}

/// The par string's parts, split as `tools/vim/verify.py` splits them: commands as typed, and text typed in Insert mode or on
/// the command line in double quotes (`\"` for a quote). Returns `(token, is_text)` pairs.
pub fn par_tokens(par: &str) -> Vec<(String, bool)> {
    let chars: Vec<char> = par.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        // `"…"` up to the next unescaped quote, else a run of non-space characters
        let closing = (chars[i] == '"').then(|| {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '"' {
                j += if chars[j] == '\\' && j + 1 < chars.len() { 2 } else { 1 };
            }
            (j < chars.len()).then_some(j)
        });
        if let Some(Some(end)) = closing {
            let inner: String = chars[i + 1..end].iter().collect();
            out.push((inner.replace("\\\"", "\"").replace("\\\\", "\\"), true));
            i = end + 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        // a register prefix outside quotes is written `\"2p`
        out.push((chars[start..i].iter().collect::<String>().replace("\\\"", "\""), false));
    }
    out
}

/// Commands that take one character after them (`f(`, `ma`, `'a`, `qa`, `@a`, `r_`).
const CHAR_ARG: &[char] = &['f', 'F', 't', 'T', 'r', 'm', '\'', '`', 'q', '@'];

/// The keys a par route exercises, for the per-key practice statistics: each command once, counts dropped (`3w` is `w`,
/// `d3w` is `dw`), the character after `f t F T r m ' \` q @` dropped (`f(` is `f`, `dt)` is `dt`), a named register
/// reduced to its kind (`"ayy` is `"a` and `yy`), and the command line and search as `:` `/` `?`.
pub fn command_keys(par: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (tok, text) in par_tokens(par) {
        if text {
            continue;
        }
        for k in token_keys(&tok) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// The keys one command token exercises (see [`command_keys`]): none, one, or a register and a command.
fn token_keys(tok: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut t: &str = tok;
    // a register first
    if let Some(rest) = t.strip_prefix('"')
        && let Some(r) = rest.chars().next()
    {
        out.push(match r {
            'a'..='z' | 'A'..='Z' => "\"a".into(),
            '0'..='9' => "\"0".into(),
            other => format!("\"{other}"),
        });
        t = &rest[r.len_utf8()..];
    }
    // a count first (`0` alone is a motion)
    let t = match t.strip_prefix(|c: char| c.is_ascii_digit() && c != '0') {
        Some(rest) => rest.trim_start_matches(|c: char| c.is_ascii_digit()),
        None => t,
    };
    if t.is_empty() {
        return out;
    }
    if t.starts_with(':') {
        out.push(":".into());
        return out;
    }
    if t.starts_with('/') || t.starts_with('?') {
        out.push(t[..1].to_owned());
        return out;
    }
    if t.starts_with('<') {
        out.push(t.to_owned());
        return out;
    }
    // an operator, maybe a count, then a motion: drop the count
    let mut chars: Vec<char> = t.chars().collect();
    if chars.len() > 2 && matches!(chars[0], 'd' | 'c' | 'y' | '>' | '<' | '=') {
        let digits = chars[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        chars.drain(1..1 + digits);
    }
    // the character a command takes
    let cut = chars.iter().position(|c| CHAR_ARG.contains(c));
    if let Some(i) = cut
        && i + 2 == chars.len()
        && (i == 0 || matches!(chars[0], 'd' | 'c' | 'y' | 'v' | 'g'))
        && !(chars[i] == '@' && chars[i + 1] == '@')
    {
        chars.truncate(i + 1);
    }
    out.push(chars.into_iter().collect());
    out
}

/// How a rep's time is shared among the keys it exercises: each key's share of the par's keystrokes, the text typed
/// after a command counted with that command (`cw "sum" <Esc>`: `cw` has 5 of 6, `<Esc>` 1). Shares add up to 1.
pub fn key_shares(par: &str) -> Vec<(String, f64)> {
    let mut weights: Vec<(String, f64)> = Vec::new();
    let mut last: Vec<String> = Vec::new();
    let add = |weights: &mut Vec<(String, f64)>, keys: &[String], w: f64| {
        if keys.is_empty() {
            return;
        }
        for k in keys {
            match weights.iter_mut().find(|(x, _)| x == k) {
                Some((_, v)) => *v += w / keys.len() as f64,
                None => weights.push((k.clone(), w / keys.len() as f64)),
            }
        }
    };
    for (tok, text) in par_tokens(par) {
        if text {
            add(&mut weights, &last, tok.chars().count() as f64);
            continue;
        }
        last = token_keys(&tok);
        add(&mut weights, &last, keys_of(&tok).len() as f64);
    }
    let total: f64 = weights.iter().map(|(_, w)| w).sum();
    if total > 0.0 {
        for (_, w) in &mut weights {
            *w /= total;
        }
    }
    weights
}

/// Whether a rep puts windows side by side: in its set-up, its keys or the layout it checks.
fn side_by_side(r: &RepFile) -> bool {
    let vertical = |c: &str| ["vs", "vsplit", "vnew", "vert"].iter().any(|v| c.trim_start().trim_start_matches(':').starts_with(v));
    let windows = match &r.windows {
        Some(toml::Value::String(c)) => vertical(c),
        Some(toml::Value::Array(cs)) => cs.iter().any(|c| c.as_str().is_some_and(vertical)),
        _ => false,
    };
    let keys = ["<C-w>v", "<C-w>H", "<C-w>L", ":vs", ":vert", ":vnew", "\"vs", "\"vert", "\"vnew"].iter().any(|k| r.par.contains(k));
    let layout = r.layout.as_ref().is_some_and(|l| l.to_string().contains("\"row\""));
    windows || keys || layout
}

/// Keys whose result depends on the window's height (`H` `M` `L`, scrolling, `zt` `zz` `zb`). A rep that uses one is
/// checked in Neovim's 24-row screen, so the browser runs it on a screen of that size too.
const SCREEN_KEYS: &[&str] = &["H", "M", "L", "<C-d>", "<C-u>", "<C-f>", "<C-b>", "<C-e>", "<C-y>", "zt", "zz", "zb", "z.", "z-", "z<CR>"];

/// Whether a par uses a key whose result depends on the screen's height.
pub fn uses_screen(par: &str) -> bool {
    command_keys(par).iter().any(|k| SCREEN_KEYS.contains(&k.as_str()) || (k.len() == 2 && matches!(&k[..1], "d" | "c" | "y" | "v") && matches!(&k[1..], "H" | "M" | "L")))
}

/// The keys of a string in Vim notation: `<...>` is one key, every other character one (`tools/vim/effort.py`).
pub fn keys_of(notation: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = notation;
    while let Some(c) = rest.chars().next() {
        let len = if c == '<' { rest.find('>').filter(|&e| e > 1).map_or(1, |e| e + 1) } else { c.len_utf8() };
        if c != '\n' {
            out.push(&rest[..len]);
        }
        rest = &rest[len..];
    }
    out
}

/// The effort table of `tools/vim/effort.py` (tenths of a plain keystroke), and the web app's port of it.
pub mod effort {
    use super::keys_of;

    /// Deciding on a command costs this much.
    pub const DECIDE: u32 = 3;

    pub fn key_cost(k: &str) -> u32 {
        match k {
            "<Esc>" => return 15,
            "<CR>" | "<Enter>" => return 12,
            "<Space>" | " " => return 8,
            "<BS>" => return 14,
            "<Tab>" => return 13,
            "<lt>" => return 16,
            _ => {}
        }
        if k.starts_with('<') && k.len() > 1 {
            return 16;
        }
        let mut chars = k.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { return 12 };
        let lower = c.is_lowercase();
        let upper = c.is_uppercase();
        if lower && !upper {
            10
        } else if upper && !lower {
            15
        } else if c.is_ascii_digit() {
            13
        } else if "!@#$%^&*()".contains(c) {
            18
        } else if "[]'-=\\".contains(c) {
            12
        } else if c == '`' {
            13
        } else if c == ';' {
            10
        } else if ",.".contains(c) {
            11
        } else if c == '/' {
            12
        } else if "{}\"_+|~".contains(c) {
            17
        } else if c == ':' {
            15
        } else if "<>?".contains(c) {
            16
        } else {
            12
        }
    }

    /// Effort of a key string in Vim notation, in tenths: the same key again straight away costs 6.
    pub fn effort10(notation: &str) -> u32 {
        let mut prev: Option<&str> = None;
        keys_of(notation)
            .into_iter()
            .map(|k| {
                let c = if prev == Some(k) { 6 } else { key_cost(k) };
                prev = Some(k);
                c
            })
            .sum()
    }

    /// The effort of a run of commands plus one decision a command; a command repeated straight away is the same decision.
    pub fn run_cost10(tokens: &[String]) -> u32 {
        let mut prev: Option<&str> = None;
        let mut decide = 0;
        for t in tokens {
            if prev != Some(t.as_str()) {
                decide += DECIDE;
            }
            prev = Some(t);
        }
        effort10(&tokens.concat()) + decide
    }
}

/// The par route's tokens as effort counts them: commands, and each typed text in Vim notation (`<` as `<lt>`).
pub fn cost_tokens(par: &str) -> Vec<String> {
    par_tokens(par).into_iter().map(|(t, text)| if text { t.replace('<', "<lt>") } else { t }).collect()
}

/// How many keys par is: every character of a text, every `<...>`, every other character (`verify.py`'s count).
pub fn par_count(par: &str) -> usize {
    par_tokens(par).iter().map(|(t, text)| if *text { t.chars().count() } else { keys_of(t).len() }).sum()
}

/// The par route's effort in tenths (`effort.py`'s `run_cost10` over the par's tokens).
pub fn par_effort(par: &str) -> u32 {
    effort::run_cost10(&cost_tokens(par))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_text_and_commands_are_told_apart() {
        assert_eq!(par_tokens(r#"cw "sum" <Esc>"#), vec![("cw".into(), false), ("sum".into(), true), ("<Esc>".into(), false)]);
        assert_eq!(par_tokens(r#"i "a \"b\" c" <Esc>"#)[1], (r#"a "b" c"#.into(), true));
        assert_eq!(par_tokens(r#"\"ayy j"#), vec![("\"ayy".into(), false), ("j".into(), false)]);
        assert_eq!(par_tokens(r#"i "mut " <Esc>"#)[1], ("mut ".into(), true));
    }

    #[test]
    fn command_keys_drop_counts_and_the_character_a_command_takes() {
        assert_eq!(command_keys("3w 12G 0 $ 10j 10@a"), ["w", "G", "0", "$", "j", "@"]);
        assert_eq!(command_keys("d3w c2w 2dd"), ["dw", "cw", "dd"]);
        assert_eq!(command_keys("f( dt) ct_ ;"), ["f", "dt", "ct", ";"]);
        assert_eq!(command_keys(r#"\"ayy p @a @@ qa"#), ["\"a", "yy", "p", "@", "@@", "q"]);
        assert_eq!(command_keys(r#": "%s/a/b/g" <CR>"#), [":", "<CR>"]);
        assert_eq!(command_keys(r#"/ "pat" <CR> n"#), ["/", "<CR>", "n"]);
        assert_eq!(command_keys(r#"ci" cw "x" <Esc>"#), ["ci\"", "cw", "<Esc>"]);
        assert_eq!(command_keys("ma 'a `a gg"), ["m", "'", "`", "gg"]);
    }

    #[test]
    fn the_effort_table_matches_effort_py_on_the_shared_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/vim/effort_fixture.json");
        let f: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for n in f["notation"].as_array().unwrap() {
            assert_eq!(u64::from(effort::effort10(n["keys"].as_str().unwrap())), n["effort10"].as_u64().unwrap(), "{n}");
        }
        for p in f["par"].as_array().unwrap() {
            let par = p["par"].as_str().unwrap();
            assert_eq!(serde_json::json!(cost_tokens(par)), p["tokens"], "{par}");
            assert_eq!(par_count(par) as u64, p["count"].as_u64().unwrap(), "{par}");
            assert_eq!(u64::from(par_effort(par)), p["run_cost10"].as_u64().unwrap(), "{par}");
        }
    }

    #[test]
    fn a_reps_time_is_shared_by_its_keystrokes_and_screen_keys_are_found() {
        let shares = key_shares(r#"cw "sum" <Esc>"#);
        assert_eq!(shares.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["cw", "<Esc>"]);
        assert!((shares[0].1 - 5.0 / 6.0).abs() < 1e-9 && (shares[1].1 - 1.0 / 6.0).abs() < 1e-9, "{shares:?}");
        let total: f64 = key_shares("3j w w dd .").iter().map(|(_, w)| w).sum();
        assert!((total - 1.0).abs() < 1e-9);
        assert!(uses_screen("<C-d> <C-d>") && uses_screen("zt L") && uses_screen("3H") && uses_screen("dL"));
        assert!(!uses_screen("G gg w") && !uses_screen(r#"i "Hello" <Esc>"#) && !uses_screen("fL"));
    }

    #[test]
    fn the_real_content_loads_without_issues() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content");
        let mut issues = Vec::new();
        let cat = load(&root, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        let basics = cat.tracks.iter().find(|t| t.id == "vim-basics").expect("vim-basics");
        let there = cat.tracks.iter().find(|t| t.id == "get-there").expect("get-there");
        assert!(there.sections.first().is_some_and(|s| s.id == "levels" && s.lessons.len() >= 5), "Get there's levels sit beside _track.toml");
        assert!(basics.sections.len() >= 5);
        assert!(cat.lessons().all(|(_, _, l)| l.reps.iter().all(|r| !r.keys.is_empty())));
        // the generated practice levels: a phase, the lessons that open them, and a drill and source on every rep
        for (t, _, l) in cat.lessons().filter(|(t, _, _)| t.kind == "practice") {
            let teaches = if t.id == "power-jungle" { "vim-power" } else { "vim-basics" };
            assert_eq!(t.practice_for.as_deref(), Some(teaches), "{}", t.id);
            assert!(l.phase.is_some() && !l.requires.is_empty() && !l.drills.is_empty() && l.seed.is_some(), "{}", l.id);
            assert!(l.reps.iter().all(|r| r.drill.is_some() && r.source.is_some()), "{}", l.id);
        }
    }

    #[test]
    fn counts_are_taught_by_the_lesson_the_repeat_limit_waits_for() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content");
        let mut issues = Vec::new();
        let cat = load(&root, &mut issues);
        // crates/api/src/vim.rs, COUNTS_LESSON
        let (_, _, l) = cat.lesson("vim-basics/07").expect("the counts lesson");
        assert!(l.new_keys.iter().any(|k| k == "{n}j"), "vim-basics/07 should teach counts, it teaches {:?}", l.new_keys);
    }

    #[test]
    fn a_rep_needs_exactly_one_end_and_a_cursor_inside_the_text() {
        let lesson_with = |rep: &str| -> Result<VimLesson, String> {
            let f: LessonFile = toml::from_str(&format!("id = \"t/1\"\ntitle = \"x\"\n[[rep]]\ngoal = \"g\"\nstart = \"ab\\n\"\npar = \"x\"\n{rep}")).unwrap();
            lesson("t", Path::new("t/01-x.toml"), f)
        };
        assert!(lesson_with("cursor = [1, 2]\nexpect = \"a\\n\"").is_ok());
        assert!(lesson_with("cursor = [1, 2]").unwrap_err().contains("neither"));
        assert_eq!(lesson_with("cursor = [1, 2]\nverify = false").unwrap().reps[0].end, RepEnd::Goal);
        let windows = lesson_with("cursor = [1, 2]\nwindows = \"split\"\nend_window = 2\nmarks = { A = [\"b.rs\", 1, 1] }").unwrap();
        let w = &windows.reps[0];
        assert!(w.verify, "windows run in the browser's Neovim");
        assert_eq!(w.end, RepEnd::Goal);
        assert_eq!(w.fixtures, Some(serde_json::json!({ "file": "scratch.txt", "windows": ["split"], "marks": { "A": ["b.rs", 1, 1] } })));
        assert_eq!(w.checks, Some(serde_json::json!({ "end_window": 2 })));
        assert!(!w.screen, "a split alone does not depend on the screen's height");
        let resized = lesson_with("cursor = [1, 2]\nwindows = [\"split\", \"resize 5\"]\nend_window = 1").unwrap();
        assert!(resized.reps[0].screen, "a resized window does");
        let named = lesson_with("cursor = [1, 2]\nexpect = \"a\"\nfile = \"src/a.rs\"").unwrap();
        assert_eq!(named.reps[0].fixtures, Some(serde_json::json!({ "file": "src/a.rs" })), "a named rep runs on its file, as verify.py runs it");
        assert!(!named.reps[0].screen);
        let scrolled = lesson_with("cursor = [1, 2]\ntop_line = 1").unwrap();
        assert!(scrolled.reps[0].screen, "a check of scrolling runs on the checker's screen");
        assert!(!lesson_with("cursor = [1, 2]\nexpect = \"a\"\nverify = false").unwrap().reps[0].verify);
        assert!(lesson_with("cursor = [1, 2]\nexpect = \"a\"\ntarget = [1, 1]").unwrap_err().contains("both"));
        assert!(lesson_with("cursor = [2, 1]\nexpect = \"a\"").unwrap_err().contains("outside"));
        assert!(lesson_with("cursor = [1, 9]\nexpect = \"a\"").is_ok(), "past the end of the line is the last character");
        assert!(lesson_with("cursor = [1, 1]\ntarget = [1, 9]").unwrap_err().contains("outside"));
    }
}
