#!/usr/bin/env python3
"""Turns the infosec guide's `site_data.json` into `content/security` (docs/SECURITY.md).

    python3 tools/security/import.py <site_data.json>

Writes `index.toml` (topics, groups in order), `groups/<id>.toml` (a group and its steps), `lessons/<id>.toml`, `routes/<id>.toml`
and `snippets/<id>.toml`. `path.toml`, `challenges/`, `files/` and `bench/` are written by hand and never touched here.

Progress is saved by step and lesson id, so an id that disappears stops the import: list it in `content/security/retired.txt`
if that is meant. Topics may be added at the end only, because a topic's position is the first digit of its byte on the map.
"""
import html
import html.parser
import json
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2] / "content/security"
PRI = {"must", "practice", "optional"}


def text(v):
    """A TOML string: a literal block for long HTML, else a basic string."""
    if "\n" in v and "'''" not in v and not re.search(r"[\x00-\x08\x0b-\x1f\x7f]", v):
        return "'''\n" + v + "'''"
    return json.dumps(v, ensure_ascii=False).replace("\x7f", "\\u007f")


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


def step(s, areas):
    assert s["pri"] in PRI, s["id"]
    return {
        "id": s["id"], "title": s["title"], "new": clean(s["new"]), "topic": areas.index(s["area"]), "subtopic": s["subtopic"],
        "difficulty": s["diff"], "estimated": bool(s.get("est")), "priority": s["pri"], "relevance": s["rel"] or None, "feel": s.get("feel"),
        "platform": s["platform"], "format": s["format"] if s["format"] != "Any" else None, "kind": s["kind"], "own": s["source"] == "c",
        "builds": s.get("builds"), "with": clean(s.get("with")), "lessons": [x.removeprefix("lesson-") for x in s.get("lessons") or []],
        "links": s.get("urls"), "password": s.get("pw"), "tasks": clean(s.get("do")), "done_when": clean(s.get("ok")), "hint": clean(s.get("hint")),
        "alternative": clean(s.get("alt")), "snippet": s.get("code"), "gap": clean(s.get("gap")), "rest": s.get("rest"),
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
    groups, areas = d["levels"] + d["tracks"], d["areas"]
    old_steps, old_lessons, old_topics = saved()
    retired = ROOT / "retired.txt"
    gone = {l.split("#")[0].strip() for l in retired.read_text().splitlines()} if retired.exists() else set()
    ids = [s["id"] for g in groups for s in g["steps"]]
    lessons = {k.removeprefix("lesson-"): v for k, v in d["lessons"].items()}
    bad = [f"step {i} is used twice" for i in sorted({i for i in ids if ids.count(i) > 1})]
    bad += [f"step {i} disappeared: its saved progress would be lost" for i in sorted(old_steps - set(ids) - gone)]
    bad += [f"lesson {i} disappeared: its saved progress would be lost" for i in sorted(old_lessons - set(lessons) - gone)]
    if areas[: len(old_topics)] != old_topics or len(areas) > 16:
        bad.append("topics keep their place, new ones go at the end, and there are 16 at most")
    if bad:
        sys.exit("\n".join(bad))
    write(ROOT / "index.toml", "# Written by tools/security/import.py.\n" + table({"topics": areas, "groups": [g["id"] for g in groups]}))
    for g in groups:
        head = {"id": g["id"], "kind": kind(g), "number": int(g["num"]) if g["type"] == "level" else None, "name": g["name"].removeprefix("Library: "), "summary": clean(g["desc"]), "read": clean(g["read"]), "extra": clean(g["extra"])}
        write(ROOT / f"groups/{g['id']}.toml", table(head) + "".join("\n[[steps]]\n" + table(step(s, areas)) for s in g["steps"]))
    for k, l in lessons.items():
        write(ROOT / f"lessons/{k}.toml", table({"title": l["title"], "summary": l["sum"], "topic": l["topic"], "next": l["next"], "html": clean(l["html"]) + "\n"}))
    for k, r in d["routes"].items():
        stages = "".join("\n[[stages]]\n" + table({"title": s["title"], "text": clean(s["text"]), "items": [i.replace("#lesson-", "#") for i in s["items"]], "links": s.get("links")}) for s in r["stages"])
        write(ROOT / f"routes/{k}.toml", table({"title": r["title"], "summary": clean(r["desc"]), "note": clean(r.get("note"))}) + stages)
    for k, body in d["sessions"].items():
        write(ROOT / f"snippets/{k}.toml", table({"html": clean(body) + "\n"}))
    print(f"{len(ids)} steps in {len(groups)} groups, {len(lessons)} lessons")


if __name__ == "__main__":
    main()
