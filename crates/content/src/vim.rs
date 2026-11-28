//! The Vim tutor's content (`content/vim`): tracks of sections of lessons, each lesson a list of reps.
//!
//! A teaching track (`kind = "teaches"`) holds lessons; a practice track (`kind = "practice"`, such as Vim Jungle) holds
//! levels in the same format, with a `phase`, the ghost's speed and the lessons that open each level (`requires`). A rep starts from a
//! file and a cursor and is done when the text equals `expect` or the cursor reaches `target`, in Normal mode. The format
//! is described in `content/vim/README.md`; `tools/vim/verify.py` checks every rep in Neovim and `tools/vim/verify_cm.mjs`
//! in the browser's Vim engine, which writes the reps it runs differently to `browser_skip.json`.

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
    /// Checked in Neovim (false for reps that need windows, buffers or files).
    pub verify: bool,
    /// Whether the rep counts toward stars.
    pub stars: bool,
    /// Runs in the browser: checked, with no files, marks or windows to set up, and the browser's Vim engine gives
    /// Neovim's result.
    pub browser: bool,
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
    /// The buffer's file name; with it alone the rep still runs in the browser.
    file: Option<String>,
    /// Set-up and checks that need a real Neovim: other files, the alternate file, marks, windows, and what is checked
    /// about them at the end (content/vim/README.md, "Files, marks and windows").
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
    /// Whether the rep sets up or checks files, marks or windows, which only a real Neovim has.
    fn needs_neovim(&self) -> bool {
        [&self.files, &self.alternate, &self.marks, &self.windows, &self.expect_files, &self.end_file, &self.end_alternate, &self.layout, &self.end_window, &self.tabs, &self.top_line, &self.equal]
            .iter()
            .any(|f| f.is_some())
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
    let skip: HashSet<String> = match std::fs::read_to_string(dir.join("browser_skip.json")) {
        Ok(text) => match serde_json::from_str::<BrowserSkip>(&text) {
            Ok(s) => s.reps.into_iter().map(|r| r.id).collect(),
            Err(e) => {
                issues.push(Issue { path: dir.join("browser_skip.json"), message: e.to_string() });
                HashSet::new()
            }
        },
        Err(_) => HashSet::new(),
    };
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
                match lesson(&tid, &path, lf, &skip) {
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
    check(&dir, &cat, &skip, issues);
    cat
}

#[derive(Deserialize)]
struct BrowserSkip {
    reps: Vec<SkipEntry>,
}

#[derive(Deserialize)]
struct SkipEntry {
    id: String,
}

fn name_of(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned()
}

fn lesson(track: &str, path: &Path, f: LessonFile, skip: &HashSet<String>) -> Result<VimLesson, String> {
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
        let neovim = r.needs_neovim();
        let end = match (r.expect.clone(), r.target) {
            (Some(text), None) => RepEnd::Text(text),
            (None, Some(at)) => RepEnd::Cursor(at),
            (Some(_), Some(_)) => return Err(format!("{rid} has both expect and target")),
            (None, None) if !r.verify || neovim => RepEnd::Goal,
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
        reps.push(VimRep {
            browser: r.verify && !neovim && !skip.contains(&rid),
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

/// Ids are unique, a level's `requires` names lessons that exist, and `browser_skip.json` names reps that exist.
fn check(dir: &Path, cat: &VimCatalog, skip: &HashSet<String>, issues: &mut Vec<Issue>) {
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
    let reps: HashSet<&str> = cat.lessons().flat_map(|(_, _, l)| &l.reps).map(|r| r.id.as_str()).collect();
    let mut gone: Vec<&String> = skip.iter().filter(|id| !reps.contains(id.as_str())).collect();
    gone.sort();
    for id in gone {
        issues.push(Issue { path: dir.join("browser_skip.json"), message: format!("{id} is not a rep; run tools/vim/verify_cm.mjs again") });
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
    let mut push = |k: String| {
        if !k.is_empty() && !out.contains(&k) {
            out.push(k);
        }
    };
    for (tok, text) in par_tokens(par) {
        if text {
            continue;
        }
        let mut t: &str = &tok;
        // a register first
        if let Some(rest) = t.strip_prefix('"')
            && let Some(r) = rest.chars().next()
        {
            push(match r {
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
            continue;
        }
        let t = t.to_owned();
        if t.starts_with(':') {
            push(":".into());
            continue;
        }
        if t.starts_with('/') || t.starts_with('?') {
            push(t[..1].to_owned());
            continue;
        }
        if t.starts_with('<') {
            push(t);
            continue;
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
        push(chars.into_iter().collect());
    }
    out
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
            assert_eq!(t.practice_for.as_deref(), Some("vim-basics"), "{}", t.id);
            assert!(l.phase.is_some() && !l.requires.is_empty() && !l.drills.is_empty() && l.seed.is_some(), "{}", l.id);
            assert!(l.reps.iter().all(|r| r.drill.is_some() && r.source.is_some()), "{}", l.id);
        }
    }

    #[test]
    fn a_rep_needs_exactly_one_end_and_a_cursor_inside_the_text() {
        let lesson_with = |rep: &str| -> Result<VimLesson, String> {
            let f: LessonFile = toml::from_str(&format!("id = \"t/1\"\ntitle = \"x\"\n[[rep]]\ngoal = \"g\"\nstart = \"ab\\n\"\npar = \"x\"\n{rep}")).unwrap();
            lesson("t", Path::new("t/01-x.toml"), f, &HashSet::new())
        };
        assert!(lesson_with("cursor = [1, 2]\nexpect = \"a\\n\"").is_ok());
        assert!(lesson_with("cursor = [1, 2]").unwrap_err().contains("neither"));
        assert_eq!(lesson_with("cursor = [1, 2]\nverify = false").unwrap().reps[0].end, RepEnd::Goal);
        let windows = lesson_with("cursor = [1, 2]\nwindows = [\"split\"]\nend_window = 2").unwrap();
        assert!(!windows.reps[0].browser, "windows need a real Neovim");
        assert_eq!(windows.reps[0].end, RepEnd::Goal);
        let named = lesson_with("cursor = [1, 2]\nexpect = \"a\"\nfile = \"src/a.rs\"").unwrap();
        assert!(named.reps[0].browser, "a file name alone still runs in the browser");
        assert!(lesson_with("cursor = [1, 2]\nexpect = \"a\"\ntarget = [1, 1]").unwrap_err().contains("both"));
        assert!(lesson_with("cursor = [2, 1]\nexpect = \"a\"").unwrap_err().contains("outside"));
        assert!(lesson_with("cursor = [1, 9]\nexpect = \"a\"").is_ok(), "past the end of the line is the last character");
        assert!(lesson_with("cursor = [1, 1]\ntarget = [1, 9]").unwrap_err().contains("outside"));
    }
}
