#!/usr/bin/env python3
"""Fails when content exists that the site gives no way to reach (docs/COOKBOOK.md, "New project crate").

    python3 tools/check_links.py

Checks, each a place where a page can exist and still be unlinked:
  - cookbook: every `cb-*` crate and every example file is placed by tools/cookbook/outline.json and has a page;
  - courses: every concept article is named by a stage (`concepts` or `concepts_optional`) and every module is
    published or planned;
  - system design: every concept page's `group` is a group the Learn page draws (web SdHome.tsx). The SQL course's pages
    (content/sql) are not listed there on purpose: hidden until the course has a section of its own;
  - tracks: every track's section is one a navigation area shows (web/src/curriculum.ts);
  - Vim: every track is published (an unpublished track is hidden everywhere, so say so on purpose with `--allow-hidden`).
"""
import glob, json, os, pathlib, re, sys, tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/cookbook"))
bad = []


def cookbook():
    import convert
    bad.extend(f"cookbook: {c} has no place in tools/cookbook/outline.json (add it to a chapter's \"crates\", then run convert.py --crates-only)" for c in convert.unlisted_crates())
    bad.extend(f"cookbook: {e} has no place in tools/cookbook/outline.json (add it to a chapter's \"recipes\", then run convert.py --crates-only)" for e in convert.unlisted_examples())
    out = ROOT / "content/cookbook"
    have = {f.stem for f in out.glob("*/*.toml")}
    outline = json.loads((ROOT / "tools/cookbook/outline.json").read_text())
    bad.extend(f"cookbook: crate {c} is in the outline but has no page (run convert.py --crates-only)" for m in outline for ch in m["chapters"] for c in ch.get("crates", []) if c not in have)


def courses():
    for course in glob.glob(str(ROOT / "courses/*/course.toml")):
        base = pathlib.Path(course).parent
        meta = tomllib.loads(pathlib.Path(course).read_text())
        refs = set()
        for f in base.glob("modules/**/*.toml"):
            for key, value in tomllib.loads(f.read_text()).items():
                if key in ("concepts", "concepts_optional") and isinstance(value, list):
                    refs.update(value)
        for c in sorted(p.stem for p in (base / "concepts").glob("*.md")):
            if c not in refs:
                bad.append(f"course {base.name}: concept {c} is named by no stage, so no page links to it")
        shown = set(meta.get("published_modules", [])) | set(meta.get("planned_modules", []))
        if shown:
            for m in sorted(base.glob("modules/*/module.toml")):
                code = tomllib.loads(m.read_text()).get("code")
                if code not in shown:
                    bad.append(f"course {base.name}: module {code} ({m.parent.name}) is in neither published_modules nor planned_modules")


def groups():
    shown = set(re.findall(r'id: "([a-z-]+)"', (ROOT / "web/src/pages/sd/SdHome.tsx").read_text()))
    # not content/sql/pages: the owner asked for the SQL course to be hidden until it has a section of its own
    for f in sorted(glob.glob(str(ROOT / "content/sd/concepts/*.toml"))):
        g = tomllib.loads(pathlib.Path(f).read_text()).get("group")
        if g not in shown:
            bad.append(f"{os.path.relpath(f, ROOT)}: group {g!r} is not drawn by web/src/pages/sd/SdHome.tsx")


def tracks():
    text = (ROOT / "web/src/curriculum.ts").read_text()
    area = re.search(r"NAV_SECTIONS = \{(.*?)\}", text, re.S).group(1)
    letters = set(re.findall(r'"([A-Z])"', area)) | {"P"}
    for f in sorted(glob.glob(str(ROOT / "content/tracks/*/track.toml"))):
        s = tomllib.loads(pathlib.Path(f).read_text()).get("section")
        if s not in letters:
            bad.append(f"{os.path.relpath(f, ROOT)}: section {s!r} is in no navigation area (web/src/curriculum.ts)")


def vim():
    for f in sorted(glob.glob(str(ROOT / "content/vim/tracks/*/_track.toml"))):
        if not tomllib.loads(pathlib.Path(f).read_text()).get("published", True) and "--allow-hidden" not in sys.argv:
            bad.append(f"{os.path.relpath(f, ROOT)}: the track is unpublished, so no list shows it")


for check in (cookbook, courses, groups, tracks, vim):
    check()
if bad:
    print("\n".join(bad))
    sys.exit(f"{len(bad)} thing(s) the site does not link")
print("every checked page is linked")
