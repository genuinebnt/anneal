//! The Security section (docs/SECURITY.md): a path of levels, tracks, libraries and contest sets made of steps (one challenge each),
//! with lessons beside them. Loaded from `<root>/security`, which `tools/security/import.py` writes from the infosec guide;
//! `path.toml` (the readiness checks) and `bench/` (recorded compiler output) are written by hand. A missing directory is an
//! empty catalog.
//!
//! Progress is saved by step and lesson id, and a topic's position is the first digit of its byte on the map, so ids never change
//! and topics are only added at the end.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::catalog::Issue;

/// The tags the web app shows (`web/src/security/html.tsx`).
const TAGS: &[&str] = &["code", "strong", "em", "sup", "p", "h2", "ul", "ol", "li", "pre", "table", "thead", "tbody", "tr", "th", "td", "details", "summary", "a"];
/// One hex digit names a topic.
const MAX_TOPICS: usize = 16;
/// The platforms the app has a name and a filter for (`PLATFORM` in `web/src/security/model.ts`).
const PLATFORMS: &[&str] = &["lin64", "lin32", "linux", "win", "winold", "winlin", "winkern", "kern", "macho", "arm32", "arm64", "multi", "web", "py", "fw", "mal", "any", "read"];

#[derive(Debug, Clone, Default)]
pub struct SecurityCatalog {
    /// In map order: a topic's position is the first digit of its bytes.
    pub topics: Vec<String>,
    /// The levels in order, then tracks, libraries and contests.
    pub groups: Vec<Group>,
    /// The same steps once more, by what they practise: topic by topic, the earlier skills first.
    pub skills: Vec<Skill>,
    pub lessons: BTreeMap<String, Lesson>,
    /// A longer order over steps of any group, by the track it belongs to.
    pub routes: BTreeMap<String, Route>,
    /// What someone in one job should be good at, in the order the tracks page shows them. Each is its own mix of the same steps.
    pub roles: Vec<Role>,
    /// Tool walkthroughs a step shows, by name.
    pub snippets: BTreeMap<String, String>,
    pub path: PathNotes,
    /// Recorded compiler and decompiler output for the compiler bench, as the web app reads it.
    pub compiled: Option<serde_json::Value>,
    /// The compilers the bench can run live.
    pub compilers: Vec<Compiler>,
    index: HashMap<String, (usize, usize)>,
}

/// A compiler of the bench: what the page calls it, and its id on Compiler Explorer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compiler {
    pub compiler: String,
    pub arch: String,
    pub os: String,
    pub id: String,
    /// Its name on Compiler Explorer.
    pub name: String,
    /// Flags that pick the target.
    #[serde(default)]
    pub flags: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Compilers {
    compilers: Vec<Compiler>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupKind {
    Level,
    Track,
    Library,
    Contest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Must,
    Practice,
    Optional,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub kind: GroupKind,
    /// A level's number.
    #[serde(default)]
    pub number: Option<u32>,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    /// What to read or watch beside it (HTML).
    #[serde(default)]
    pub read: String,
    /// More of the same kind (HTML).
    #[serde(default)]
    pub extra: String,
    /// A level's walk: steps of any group with the topics taking turns. The level's own steps come after it.
    #[serde(default)]
    pub path: Vec<String>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillKind {
    /// Its must-learns are on the path.
    Main,
    /// Worth having, but beside the path.
    Side,
    /// Not one skill: whole sites and contests.
    List,
}

/// One thing to be good at, with its exercises from the easiest up. Every step belongs to exactly one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: SkillKind,
    pub topic: usize,
    /// The level of the path it starts at.
    pub level: u32,
    /// "Learn to …".
    pub goal: String,
    /// How its exercises climb.
    #[serde(default)]
    pub intro: String,
    /// Skills that come first.
    #[serde(default)]
    pub needs: Vec<String>,
    /// What to read before: `[label, address]`, or a lesson id with `#`.
    #[serde(default)]
    pub learn: Vec<(String, String)>,
    pub steps: Vec<String>,
}

/// One challenge. Text fields may hold the short HTML of [`TAGS`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub title: String,
    /// What it teaches, in one sentence.
    pub new: String,
    pub topic: usize,
    pub subtopic: String,
    /// 1 to 5: the second digit of its byte.
    pub difficulty: u8,
    /// The difficulty comes from the contest's own numbers, not from someone who solved it.
    #[serde(default)]
    pub estimated: bool,
    pub priority: Priority,
    /// For reversing: `core`, `support` or `separate`.
    #[serde(default)]
    pub relevance: Option<String>,
    #[serde(default)]
    pub feel: Option<String>,
    pub platform: String,
    #[serde(default)]
    pub format: Option<String>,
    pub kind: String,
    /// One of our own challenges; until it is built, `alternative` says what to do instead.
    #[serde(default)]
    pub own: bool,
    #[serde(default)]
    pub builds: Option<String>,
    #[serde(default)]
    pub with: Option<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    /// `[label, address]`
    #[serde(default)]
    pub links: Vec<(String, String)>,
    /// The password of the download's zip.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default)]
    pub done_when: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub alternative: Option<String>,
    #[serde(default)]
    pub snippet: Option<String>,
    /// Why a book or set is not listed in full yet.
    #[serde(default)]
    pub gap: Option<String>,
    /// Steps or groups that hold the rest of it.
    #[serde(default)]
    pub rest: Vec<String>,
    #[serde(default)]
    pub language: Option<String>,
    /// The techniques it takes. They give the answer away, so the app shows them only when asked or once it is solved.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Other skills it practises.
    #[serde(default)]
    pub also: Vec<String>,
    /// Steps that should come first.
    #[serde(default)]
    pub needs: Vec<String>,
    /// Steps close to it, closest first.
    #[serde(default)]
    pub related: Vec<String>,
    /// The step it is the same task as.
    #[serde(default)]
    pub repeats: Option<String>,
    /// It needs the contest's server, which may be gone.
    #[serde(default)]
    pub server: bool,
    /// A contest's service that its folder can start on your own machine.
    #[serde(default)]
    pub local: bool,
    /// Papers and articles that go with it: `[label, address]`.
    #[serde(default)]
    pub reads: Vec<(String, String)>,
    /// Solutions by others. Like `tags`, never shown unasked.
    #[serde(default)]
    pub writeups: Vec<(String, String)>,
    /// Christof Paar's lectures that go with it: `[number, title, YouTube id]`.
    #[serde(default)]
    pub lectures: Vec<(String, String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub summary: String,
    /// `Topic / subtopic`.
    pub topic: String,
    /// The steps that use it. Never empty: no lesson is theory only.
    pub next: Vec<String>,
    pub html: String,
}

impl Lesson {
    /// Reading time at 220 words a minute, at least one.
    pub fn minutes(&self) -> u32 {
        (strip_tags(&self.html).split_whitespace().count() as u32).div_ceil(220).max(1)
    }

    /// The HTML of each of its headings, in order, so a search can find a part of it.
    pub fn parts(&self) -> Vec<&str> {
        self.html.split("<h2>").skip(1).filter_map(|t| t.split("</h2>").next()).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub title: String,
    /// Nothing when the group's own summary says enough.
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub note: Option<String>,
    pub stages: Vec<Stage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub title: String,
    pub text: String,
    /// Step ids, or a lesson id with `#`.
    pub items: Vec<String>,
    #[serde(default)]
    pub links: Vec<(String, String)>,
}

/// A track by job: stages that lean on some skills and touch others. It holds ids only, so a step stands in every track it is good
/// for and is solved in all of them at once.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Role {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// What you can do at the end.
    pub goal: String,
    /// Who it is for.
    pub fit: String,
    pub stages: Vec<RoleStage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleStage {
    pub title: String,
    pub text: String,
    /// The skills it is about, and those it only touches.
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub lighter: Vec<String>,
    #[serde(default)]
    pub lessons: Vec<String>,
    /// Step ids in order. What is not in `extra` counts for the track.
    pub items: Vec<String>,
    /// Those of `items` that are more of the same.
    #[serde(default)]
    pub extra: Vec<String>,
    /// Those of `items` that are here because a later one needs them.
    #[serde(default)]
    pub first: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathNotes {
    #[serde(default)]
    pub checks: Vec<ReadyCheck>,
    #[serde(default)]
    pub levels: Vec<LevelNote>,
}

/// A readiness check that stands before a level.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadyCheck {
    pub before: u32,
    pub name: String,
    pub test: String,
    pub redo: String,
    /// A level number, or a lesson id with `#`.
    pub back: String,
    /// The steps worth redoing, marked when the page jumps back.
    #[serde(default)]
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelNote {
    pub number: u32,
    /// Someone who can do this may start after the level.
    pub skip: String,
    /// Tracks that start once the level is done.
    #[serde(default)]
    pub opens: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    topics: Vec<String>,
    groups: Vec<String>,
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    roles: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snippet {
    html: String,
}

impl SecurityCatalog {
    pub fn steps(&self) -> impl Iterator<Item = (&Group, &Step)> {
        self.groups.iter().flat_map(|g| g.steps.iter().map(move |s| (g, s)))
    }

    pub fn step(&self, id: &str) -> Option<(&Group, &Step)> {
        let &(g, s) = self.index.get(id)?;
        Some((&self.groups[g], &self.groups[g].steps[s]))
    }

    /// The level of the path a step is met at: the one whose walk has it, or else the one it belongs to.
    pub fn level_of(&self, id: &str) -> Option<u32> {
        let walk = self.groups.iter().find(|g| g.path.iter().any(|p| p == id));
        walk.or_else(|| self.step(id).map(|(g, _)| g))?.number
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }
}

/// Reads `<root>/security`; what is wrong with it goes to `issues`.
pub(crate) fn load(root: &Path, issues: &mut Vec<Issue>) -> SecurityCatalog {
    let dir = root.join("security");
    if !dir.is_dir() {
        return SecurityCatalog::default();
    }
    let Some(index) = read::<Index>(&dir.join("index.toml"), issues) else { return SecurityCatalog::default() };
    let mut cat = SecurityCatalog { topics: index.topics, ..Default::default() };
    for id in &index.groups {
        let path = dir.join(format!("groups/{id}.toml"));
        if let Some(g) = read::<Group>(&path, issues) {
            if g.id != *id {
                issues.push(Issue { path, message: format!("the group calls itself {:?}", g.id) });
            }
            cat.groups.push(g);
        }
    }
    for id in &index.skills {
        if let Some(k) = read::<Skill>(&dir.join(format!("skills/{id}.toml")), issues) {
            cat.skills.push(Skill { id: id.clone(), ..k });
        }
    }
    for id in &index.roles {
        if let Some(r) = read::<Role>(&dir.join(format!("roles/{id}.toml")), issues) {
            cat.roles.push(Role { id: id.clone(), ..r });
        }
    }
    for (id, path) in files(&dir.join("lessons")) {
        if let Some(l) = read::<Lesson>(&path, issues) {
            cat.lessons.insert(id.clone(), Lesson { id, ..l });
        }
    }
    for (id, path) in files(&dir.join("routes")) {
        if let Some(r) = read::<Route>(&path, issues) {
            cat.routes.insert(id, r);
        }
    }
    for (id, path) in files(&dir.join("snippets")) {
        if let Some(s) = read::<Snippet>(&path, issues) {
            cat.snippets.insert(id, s.html);
        }
    }
    cat.path = read(&dir.join("path.toml"), issues).unwrap_or_default();
    let compiled = dir.join("bench/compiled.json");
    if compiled.is_file() {
        match std::fs::read_to_string(&compiled).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
            Ok(v) => cat.compiled = Some(v),
            Err(message) => issues.push(Issue { path: compiled, message }),
        }
    }
    let compilers = dir.join("bench/compilers.toml");
    if compilers.is_file() {
        cat.compilers = read::<Compilers>(&compilers, issues).map(|c| c.compilers).unwrap_or_default();
    }
    for (g, group) in cat.groups.iter().enumerate() {
        for (s, step) in group.steps.iter().enumerate() {
            if cat.index.insert(step.id.clone(), (g, s)).is_some() {
                issues.push(Issue { path: dir.join(format!("groups/{}.toml", group.id)), message: format!("step {} is used twice", step.id) });
            }
        }
    }
    check(&cat, &dir, issues);
    cat
}

fn files(dir: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), p)))
        .collect();
    out.sort();
    out
}

fn read<T: DeserializeOwned>(path: &Path, issues: &mut Vec<Issue>) -> Option<T> {
    match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| toml::from_str(&t).map_err(|e| e.to_string())) {
        Ok(v) => Some(v),
        Err(message) => {
            issues.push(Issue { path: path.to_owned(), message });
            None
        }
    }
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// What is wrong with a piece of HTML: a tag outside [`TAGS`], an attribute other than a link's, a tag left open, or a `ref`
/// that leads nowhere.
fn check_html(html: &str, known: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut bad = Vec::new();
    let mut open: Vec<&str> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let Some(end) = rest[at..].find('>') else {
            bad.push("a < is never closed".into());
            break;
        };
        let tag = &rest[at + 1..at + end];
        rest = &rest[at + end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if open.pop() != Some(name) {
                bad.push(format!("</{name}> closes nothing"));
            }
            continue;
        }
        let (name, attr) = tag.split_once(' ').unwrap_or((tag, ""));
        open.push(name);
        if !TAGS.contains(&name) {
            bad.push(format!("<{name}> is not a tag the app shows"));
        } else if name == "a" {
            match attr.split_once("=\"").and_then(|(k, v)| Some((k, v.strip_suffix('"')?))) {
                Some(("href", v)) if (v.starts_with("https://") || v.starts_with("http://")) && !v.contains('"') => {}
                Some(("ref", v)) if known(v) => {}
                _ => bad.push(format!("<{tag}> leads nowhere")),
            }
        } else if !attr.is_empty() {
            bad.push(format!("<{tag}> has attributes"));
        }
    }
    bad.extend(open.into_iter().map(|t| format!("<{t}> is never closed")));
    bad
}

fn check(cat: &SecurityCatalog, dir: &Path, issues: &mut Vec<Issue>) {
    let groups: HashSet<&str> = cat.groups.iter().map(|g| g.id.as_str()).collect();
    let step = |id: &str| cat.index.contains_key(id);
    let skills: HashSet<&str> = cat.skills.iter().map(|k| k.id.as_str()).collect();
    let web = |u: &str| u.starts_with("https://") || u.starts_with("http://");
    // `#crypto` is a track the guide links to like a lesson
    let known = |r: &str| r.strip_prefix('#').map_or_else(|| step(r), |l| cat.lessons.contains_key(l) || groups.contains(l));
    let mut say = |file: String, message: String| issues.push(Issue { path: dir.join(file), message });
    if cat.topics.len() > MAX_TOPICS {
        say("index.toml".into(), format!("{} topics, and a hex digit names at most {MAX_TOPICS}", cat.topics.len()));
    }
    for (n, g) in cat.groups.iter().filter(|g| g.kind == GroupKind::Level).enumerate() {
        if g.number != Some(n as u32 + 1) {
            say(format!("groups/{}.toml", g.id), format!("level {} of the path must carry that number", n + 1));
        }
    }
    for g in &cat.groups {
        let file = || format!("groups/{}.toml", g.id);
        for html in [&g.summary, &g.read, &g.extra] {
            check_html(html, &known).into_iter().for_each(|m| say(file(), m));
        }
        for id in g.path.iter().filter(|id| !step(id)) {
            say(file(), format!("the path: there is no step {id}"));
        }
        for s in &g.steps {
            for id in s.needs.iter().chain(&s.related).chain(&s.repeats).filter(|id| !step(id)) {
                say(file(), format!("{}: there is no step {id}", s.id));
            }
            for k in s.also.iter().filter(|k| !skills.contains(k.as_str())) {
                say(file(), format!("{}: there is no skill {k}", s.id));
            }
            if s.topic >= cat.topics.len() {
                say(file(), format!("{}: there is no topic {}", s.id, s.topic));
            }
            if !PLATFORMS.contains(&s.platform.as_str()) {
                say(file(), format!("{}: the app has no name for the platform {:?}", s.id, s.platform));
            }
            if !(1..=5).contains(&s.difficulty) {
                say(file(), format!("{}: difficulty is 1 to 5", s.id));
            }
            if s.relevance.as_deref().is_some_and(|r| !["core", "support", "separate"].contains(&r)) {
                say(file(), format!("{}: relevance is core, support or separate", s.id));
            }
            for l in s.lessons.iter().filter(|l| !cat.lessons.contains_key(*l)) {
                say(file(), format!("{}: there is no lesson {l}", s.id));
            }
            for r in s.rest.iter().filter(|r| !step(r) && !groups.contains(r.as_str())) {
                say(file(), format!("{}: there is no step or group {r}", s.id));
            }
            if s.snippet.as_ref().is_some_and(|c| !cat.snippets.contains_key(c)) {
                say(file(), format!("{}: there is no snippet {:?}", s.id, s.snippet));
            }
            for (label, url) in s.links.iter().chain(&s.reads).chain(&s.writeups).filter(|(_, u)| !web(u)) {
                say(file(), format!("{}: {label} goes to {url}", s.id));
            }
            let texts = [Some(&s.new), s.with.as_ref(), s.done_when.as_ref(), s.hint.as_ref(), s.alternative.as_ref(), s.gap.as_ref()];
            for html in texts.into_iter().flatten().chain(&s.tasks) {
                check_html(html, &known).into_iter().for_each(|m| say(file(), format!("{}: {m}", s.id)));
            }
        }
    }
    let mut placed: HashMap<&str, &str> = HashMap::new();
    for k in &cat.skills {
        let file = || format!("skills/{}.toml", k.id);
        for n in k.needs.iter().filter(|n| !skills.contains(n.as_str())) {
            say(file(), format!("there is no skill {n}"));
        }
        for (label, to) in k.learn.iter().filter(|(_, to)| !web(to) && !to.strip_prefix('#').is_some_and(|l| cat.lessons.contains_key(l))) {
            say(file(), format!("{label} goes to {to}"));
        }
        for id in &k.steps {
            match cat.step(id) {
                None => say(file(), format!("there is no step {id}")),
                Some((_, s)) if s.topic != k.topic => say(file(), format!("{id} is of another topic")),
                _ => {}
            }
            if let Some(other) = placed.insert(id, &k.id) {
                say(file(), format!("{id} is in {other} too"));
            }
        }
    }
    if !skills.is_empty() {
        for (g, s) in cat.steps().filter(|(_, s)| !placed.contains_key(s.id.as_str())) {
            say(format!("groups/{}.toml", g.id), format!("{} has no skill", s.id));
        }
    }
    for l in cat.lessons.values() {
        let file = || format!("lessons/{}.toml", l.id);
        if l.next.is_empty() {
            say(file(), "no step uses this lesson".into());
        }
        for n in l.next.iter().filter(|n| !step(n)) {
            say(file(), format!("there is no step {n}"));
        }
        check_html(&l.html, &known).into_iter().for_each(|m| say(file(), m));
    }
    for (id, html) in &cat.snippets {
        check_html(html, &known).into_iter().for_each(|m| say(format!("snippets/{id}.toml"), m));
    }
    for (id, r) in &cat.routes {
        if !groups.contains(id.as_str()) {
            say(format!("routes/{id}.toml"), "a route is named after its track".into());
        }
        for i in r.stages.iter().flat_map(|s| &s.items).filter(|i| !known(i)) {
            say(format!("routes/{id}.toml"), format!("there is no {i}"));
        }
    }
    for r in &cat.roles {
        let file = || format!("roles/{}.toml", r.id);
        let mut seen = HashSet::new();
        for s in &r.stages {
            for id in &s.items {
                match cat.step(id) {
                    None => say(file(), format!("there is no step {id}")),
                    Some((_, x)) if x.repeats.is_some() => say(file(), format!("{id} repeats another step, and the track should name that one")),
                    _ => {}
                }
                if !seen.insert(id.as_str()) {
                    say(file(), format!("{id} is in it twice"));
                }
            }
            for id in s.extra.iter().chain(&s.first).filter(|id| !s.items.contains(id)) {
                say(file(), format!("{:?} marks {id}, which is not one of its steps", s.title));
            }
            if s.items.iter().all(|id| s.extra.contains(id)) {
                say(file(), format!("{:?} has nothing that counts", s.title));
            }
            for k in s.main.iter().chain(&s.lighter).filter(|k| !skills.contains(k.as_str())) {
                say(file(), format!("there is no skill {k}"));
            }
            for l in s.lessons.iter().filter(|l| !cat.lessons.contains_key(*l)) {
                say(file(), format!("there is no lesson {l}"));
            }
        }
    }
    let levels = cat.groups.iter().filter(|g| g.kind == GroupKind::Level).count() as u32;
    for c in &cat.path.checks {
        for id in c.steps.iter().filter(|id| !step(id)) {
            say("path.toml".into(), format!("the check before level {}: there is no step {id}", c.before));
        }
        if let Ok(n) = c.back.parse::<u32>() {
            for id in c.steps.iter().filter(|id| cat.level_of(id) != Some(n)) {
                say("path.toml".into(), format!("the check before level {}: {id} is not met at level {n}", c.before));
            }
        }
        let back = c.back.parse::<u32>().map_or_else(|_| known(&c.back), |n| (1..=levels).contains(&n));
        if !back || !(2..=levels).contains(&c.before) {
            say("path.toml".into(), format!("the check {:?} stands or leads outside the path", c.name));
        }
    }
    for t in cat.path.levels.iter().flat_map(|l| &l.opens).filter(|t| !groups.contains(t.as_str())) {
        say("path.toml".into(), format!("there is no track {t}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(r: &str) -> bool {
        r == "hello" || r == "#asm"
    }

    #[test]
    fn html_is_held_to_what_the_app_shows() {
        for ok in ["plain &lt;text&gt;", "<p>a <code>b</code></p>", r#"<a href="https://x.org/?a=1&amp;b=2">x</a>"#, r##"<a ref="#asm">asm</a> <a ref="hello">h</a>"##] {
            assert!(check_html(ok, &known).is_empty(), "{ok}: {:?}", check_html(ok, &known));
        }
        for bad in ["<script>x</script>", r#"<a href="javascript:alert(1)">x</a>"#, r#"<p onclick="x">y</p>"#, r#"<a ref="gone">x</a>"#, "<p>open", "shut</p>", r#"<a href="https://x" onclick="y">x</a>"#, "a < b"] {
            assert!(!check_html(bad, &known).is_empty(), "{bad}");
        }
    }

    #[test]
    fn the_real_section_loads_clean() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content");
        let mut issues = Vec::new();
        let cat = load(&root, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(cat.steps().count() > 1_000 && cat.lessons.len() > 20 && cat.compiled.is_some() && !cat.compilers.is_empty());
        assert_eq!(cat.step("hello").map(|(g, s)| (g.id.as_str(), s.topic)), Some(("L1", 0)));
        assert!(cat.step("no-such-step").is_none());
        assert!(cat.skills.len() > 100 && cat.groups[0].path.len() > 10 && cat.steps().any(|(_, s)| !s.writeups.is_empty()));
        // the same step stands in several tracks, and is more of the same in one while it counts in another
        let of = |want: &str| cat.roles.iter().flat_map(|r| &r.stages).filter(|s| s.items.iter().any(|i| i == want)).count();
        assert!(cat.roles.len() > 5 && of("t-gdb") > 1);
    }

    #[test]
    fn a_missing_section_is_empty_and_a_broken_one_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut issues = Vec::new();
        assert!(load(dir.path(), &mut issues).groups.is_empty() && issues.is_empty());
        let sec = dir.path().join("security");
        std::fs::create_dir_all(sec.join("groups")).unwrap();
        std::fs::create_dir_all(sec.join("roles")).unwrap();
        std::fs::write(sec.join("index.toml"), "topics = [\"A\"]\ngroups = [\"L1\", \"gone\"]\nroles = [\"r\"]\n").unwrap();
        let stage = "[[stages]]\ntitle = \"One\"\ntext = \"x\"\nmain = [\"no-skill\"]\nitems = [\"a\", \"a\", \"b\"]\nextra = [\"a\", \"b\", \"c\"]\n";
        std::fs::write(sec.join("roles/r.toml"), format!("name = \"R\"\ngoal = \"g\"\nfit = \"f\"\n{stage}")).unwrap();
        let step = "[[steps]]\nid = \"a\"\ntitle = \"A\"\nnew = \"x\"\ntopic = 3\nsubtopic = \"s\"\ndifficulty = 9\npriority = \"must\"\nplatform = \"win64\"\nkind = \"Lab\"\nlessons = [\"nope\"]\n";
        std::fs::write(sec.join("groups/L1.toml"), format!("id = \"L1\"\nkind = \"level\"\nnumber = 1\nname = \"One\"\n{step}{step}")).unwrap();
        load(dir.path(), &mut issues);
        let all = issues.iter().map(|i| i.message.clone()).collect::<Vec<_>>().join("\n");
        for want in ["used twice", "no topic 3", "1 to 5", "platform \"win64\"", "no lesson nope", "No such file", "a is in it twice", "no step b", "marks c", "nothing that counts", "no skill no-skill"] {
            assert!(all.contains(want), "{want:?} missing from:\n{all}");
        }
    }
}
