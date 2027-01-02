#!/usr/bin/env python3
"""Turns the infosec guide's `site_data.json` into `content/security` (docs/SECURITY.md).

    python3 tools/security/import.py <site_data.json>

Writes `index.toml` (topics, groups, skills and roles in order), `groups/<id>.toml` (a group and its steps), `skills/<id>.toml`,
`lessons/<id>.toml`, `routes/<id>.toml`, `roles/<id>.toml` and `snippets/<id>.toml`, then runs `anneal validate`. Running it again with the same guide
changes nothing. `path.toml`, `challenges/`, `files/` and `bench/` are written by hand and never touched here.

Progress is saved by step and lesson id, so an id that disappears stops the import: list it in `content/security/retired.txt`
if that is meant. Topics may be added at the end only, because a topic's position is the first digit of its byte on the map.
What the guide hides (surveys, files of other tasks, plain articles) is left out, and may come back later under its old id.
"""
import html
import html.parser
import json
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2] / "content/security"
PRI = {"must", "practice", "optional"}
# Other names the guide uses for a platform the app knows.
PLATFORMS = {"win32": "win", "win64": "win", "mac": "macho"}
LANGUAGES = {"c#": "C#", "objective-c": "Objective-C", "javascript": "JavaScript", "typescript": "TypeScript", "powershell": "PowerShell", "php": "PHP", "vba": "VBA", "vb": "Visual Basic", "ocaml": "OCaml", "emacs-lisp": "Emacs Lisp", "webassembly": "WebAssembly", "wasm": "WebAssembly", "autoit": "AutoIt", "autohotkey": "AutoHotkey", "sql": "SQL", "css": "CSS", "html": "HTML", "glsl": "GLSL", "hlsl": "HLSL", "vhdl": "VHDL", ".net": ".NET",
             "visual basic 6": "Visual Basic 6", "visual basic": "Visual Basic", "visual-basic": "Visual Basic", "vbscript": "VBScript", "vim-script": "Vimscript", "yara": "YARA", "yaml": "YAML",
             "torquescript": "TorqueScript", "mcfunction": "Minecraft functions", "gdscript": "GDScript", "openqasm": "OpenQASM", "latex": "LaTeX", "kql": "KQL", "go-template": "Go templates", "func": "FunC",
             "codeql": "CodeQL", "basic": "BASIC", "assemblyscript": "AssemblyScript", "actionscript": "ActionScript", "rasp": "RASP"}


def text(v):
    """A TOML string: a literal block for long HTML, else a basic string."""
    if "\n" in v and "'''" not in v and not re.search(r"[\x00-\x08\x0b-\x1f\x7f]", v):
        return "'''\n" + v + "'''"
    return json.dumps(v, ensure_ascii=False).replace("\x7f", "\\u007f")


# Articles the guide hides as steps, and where each one is: a text that points at one links straight to it.
READING = {}


class Clean(html.parser.HTMLParser):
    """The HTML the app shows: a short list of tags, links as `<a href="https://…">` or `<a ref="step id or #lesson">`, nothing else."""

    KEEP = {"code", "strong", "em", "sup", "p", "h2", "ul", "ol", "li", "pre", "table", "thead", "tbody", "tr", "th", "td", "details", "summary"}

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out, self.drop = [], 0

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "button":
            self.drop += 1
        elif tag == "a" and a.get("data-ref") in READING:
            self.out.append(f'<a href="{html.escape(READING[a["data-ref"]])}">')
        elif tag == "a" and a.get("data-ref"):
            self.out.append(f'<a ref="{html.escape(a["data-ref"].replace("#lesson-", "#"))}">')
        elif tag == "a":
            if not a.get("href", "").startswith("https://") and not a.get("href", "").startswith("http://"):
                sys.exit(f"a link goes to {a.get('href')!r}")
            self.out.append(f'<a href="{html.escape(a["href"])}">')
        elif tag in self.KEEP:
            self.out.append(f"<{tag}>")
        elif tag not in {"div", "span"}:
            sys.exit(f"<{tag}> is not a tag the app shows")

    def handle_endtag(self, tag):
        if tag == "button":
            self.drop -= 1
        elif tag in self.KEEP or tag == "a":
            self.out.append(f"</{tag}>")

    def handle_data(self, data):
        if not self.drop:
            self.out.append(html.escape(data, quote=False))


def clean(v):
    if isinstance(v, list):
        return [clean(x) for x in v]
    if not v or not re.search(r"[<&]", v):
        return v
    c = Clean()
    c.feed(v)
    c.close()
    return "".join(c.out)


def value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, str):
        return text(v)
    return "[" + ", ".join(value(x) for x in v) + "]"


def table(d):
    """The fields that say something: an empty one is left out."""
    return "".join(f"{k} = {value(v)}\n" for k, v in d.items() if v not in (None, "", []) and v is not False)


def write(path, body):
    path.parent.mkdir(parents=True, exist_ok=True)
    tomllib.loads(body)
    if not path.exists() or path.read_text() != body:
        path.write_text(body)
        print("wrote", path.relative_to(ROOT))


def language(v):
    return LANGUAGES.get(v) or (v[:1].upper() + v[1:] if v else None)


def step(s, areas, shown, contest=False):
    assert s["pri"] in PRI, s["id"]
    return {
        "id": s["id"], "title": s["title"], "new": clean(s["new"]), "topic": areas.index(s["area"]), "subtopic": s["subtopic"],
        "difficulty": s["diff"], "estimated": bool(s.get("est")), "priority": s["pri"], "relevance": s["rel"] or None, "feel": s.get("feel"),
        "platform": PLATFORMS.get(s["platform"], s["platform"]), "format": s["format"] if s["format"] != "Any" else None, "kind": s["kind"], "own": s["source"] == "c",
        "builds": s.get("builds"), "with": clean(s.get("with")), "lessons": [x.removeprefix("lesson-") for x in s.get("lessons") or []],
        "links": s.get("urls"), "password": s.get("pw"), "tasks": clean(s.get("do")), "done_when": clean(s.get("ok")), "hint": clean(s.get("hint")),
        "alternative": clean(s.get("alt")), "snippet": s.get("code"), "gap": clean(s.get("gap")), "rest": s.get("rest"),
        "language": language(s.get("lang")), "tags": [t.replace("-", " ") for t in s.get("tags") or []], "also": s.get("also"),
        "needs": [i for i in s.get("needs") or [] if i in shown], "related": [i for i in s.get("related") or [] if i in shown],
        "repeats": s["dup"] if s.get("dup") in shown else None, "server": s.get("runs") == "remote", "local": contest and s["format"] == "Service" and s.get("runs") == "yes", "reads": s.get("reads"), "writeups": s.get("sol"),
        "lectures": [[str(n), t, v] for n, t, v in s.get("paar") or []],
    }


def kind(g):
    return "level" if g["type"] == "level" else "contest" if g["id"].startswith("x-") else "library" if g["id"].startswith("lib-") else "track"


def saved():
    """Ids and topics in the repository now."""
    steps = {s["id"] for f in ROOT.glob("groups/*.toml") for s in tomllib.loads(f.read_text()).get("steps", [])}
    lessons = {f.stem for f in ROOT.glob("lessons/*.toml")}
    topics = tomllib.loads((ROOT / "index.toml").read_text())["topics"] if (ROOT / "index.toml").exists() else []
    return steps, lessons, topics


def main():
    d = json.loads(pathlib.Path(sys.argv[1]).read_text())
    groups, areas, skills = d["levels"] + d["tracks"], d["areas"], d["skills"]
    old_steps, old_lessons, old_topics = saved()
    retired = ROOT / "retired.txt"
    gone = {l.split("#")[0].strip() for l in retired.read_text().splitlines()} if retired.exists() else set()
    every = [s for g in groups for s in g["steps"]]
    ids = [s["id"] for s in every]
    hidden = {s["id"] for s in every if s.get("hidden")}
    shown = set(ids) - hidden
    READING.update({s["id"]: s["urls"][0][1] for s in every if s["id"] in hidden and s["urls"]})
    groups = [g for g in groups if any(s["id"] in shown for s in g["steps"])]  # a list of articles only has nothing to solve
    lessons = {k.removeprefix("lesson-"): v for k, v in d["lessons"].items()}
    bad = [f"step {i} is used twice" for i in sorted({i for i in ids if ids.count(i) > 1})]
    bad += [f"step {i} disappeared: its saved progress would be lost" for i in sorted(old_steps - set(ids) - gone)]
    bad += [f"lesson {i} disappeared: its saved progress would be lost" for i in sorted(old_lessons - set(lessons) - gone)]
    bad += [f"step {s['id']} has no skill" for s in every if s["id"] in shown and s.get("skill") not in {k["id"] for k in skills}]
    if areas[: len(old_topics)] != old_topics or len(areas) > 16:
        bad.append("topics keep their place, new ones go at the end, and there are 16 at most")
    if bad:
        sys.exit("\n".join(bad))
    inside = {k["id"]: [s["id"] for s in sorted((s for s in every if s["id"] in shown and s["skill"] == k["id"]), key=lambda s: s["order"])] for k in skills}
    skills = sorted((k for k in skills if inside[k["id"]]), key=lambda k: (areas.index(k["area"]), k["order"]))
    mix = {m["level"]: [i for i in m["steps"] if i in shown] for m in d["mix"]}
    roles = d.get("roles") or []
    write(ROOT / "index.toml", "# Written by tools/security/import.py.\n" + table({"topics": areas, "groups": [g["id"] for g in groups], "skills": [k["id"] for k in skills], "roles": [r["id"] for r in roles]}))
    for g in groups:
        number = int(g["num"]) if g["type"] == "level" else None
        head = {"id": g["id"], "kind": kind(g), "number": number, "name": g["name"].removeprefix("Library: "), "summary": clean(g["desc"]), "read": clean(g["read"]), "extra": clean(g["extra"]), "path": mix.get(number)}
        write(ROOT / f"groups/{g['id']}.toml", table(head) + "".join("\n[[steps]]\n" + table(step(s, areas, shown, kind(g) == "contest")) for s in g["steps"] if s["id"] in shown))
    for k in skills:
        learn = [[t.removeprefix("Lesson: "), u.replace("#lesson-", "#")] for t, u in k["learn"]]
        write(ROOT / f"skills/{k['id']}.toml", table({"name": k["name"], "kind": k["kind"], "topic": areas.index(k["area"]), "level": k["level"], "goal": k["goal"], "intro": k["intro"], "needs": [n for n in k["needs"] if inside[n]], "learn": learn, "steps": inside[k["id"]]}))
    for k, l in lessons.items():
        write(ROOT / f"lessons/{k}.toml", table({"title": l["title"], "summary": l["sum"], "topic": l["topic"], "next": [i for i in l["next"] if i in shown], "html": clean(l["html"]) + "\n"}))
    routes = {k: r for k, r in d["routes"].items() if k in {g["id"] for g in groups}}
    for k, r in routes.items():
        keep = [(s, [i.replace("#lesson-", "#") for i in s["items"] if i not in hidden]) for s in r["stages"]]
        stages = "".join("\n[[stages]]\n" + table({"title": s["title"], "text": clean(s["text"]), "items": items, "links": s.get("links")}) for s, items in keep if items or s.get("links"))
        write(ROOT / f"routes/{k}.toml", table({"title": r["title"], "summary": clean(r["desc"]), "note": clean(r.get("note"))}) + stages)
    for r in roles:
        stages = ""
        for s in r["stages"]:
            items = [(i, mark) for i, mark in s["items"] if i in shown]
            kinds = [(k, weight) for k, weight in s["skills"] if inside.get(k)]
            stages += "\n[[stages]]\n" + table({
                "title": s["title"], "text": s["text"], "main": [k for k, w in kinds if w == 3], "lighter": [k for k, w in kinds if w < 3],
                "lessons": [l.removeprefix("lesson-") for l in s["lessons"]], "items": [i for i, _ in items],
                "extra": [i for i, mark in items if mark == "extra"], "first": [i for i, mark in items if mark == "first"]})
        write(ROOT / f"roles/{r['id']}.toml", table({"name": r["name"], "goal": r["goal"], "fit": r["fit"]}) + stages)
    for k, body in d["sessions"].items():
        write(ROOT / f"snippets/{k}.toml", table({"html": clean(body) + "\n"}))
    for folder, used in {"groups": {g["id"] for g in groups}, "skills": {k["id"] for k in skills}, "routes": set(routes), "roles": {r["id"] for r in roles}}.items():
        for f in sorted((ROOT / folder).glob("*.toml")):
            if f.stem not in used:
                print("no longer in the guide, and not shown:", f.relative_to(ROOT))
    new = shown - old_steps
    print(f"{len(shown)} steps ({len(new)} new) in {len(groups)} groups and {len(skills)} skills, {len(lessons)} lessons, {len(hidden)} left out", flush=True)
    sys.exit(subprocess.run(["cargo", "run", "-q", "-p", "anneal-cli", "--", "validate"], cwd=ROOT.parents[1]).returncode)


if __name__ == "__main__":
    main()
