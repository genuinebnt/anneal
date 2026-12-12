#!/usr/bin/env python3
"""Check every Vim tutor rep in a real Neovim.

For each rep in content/vim/tracks/**/*.toml it starts a clean Neovim (`nvim --clean`, no config: stock
behaviour, a fixed 24x160 screen), loads the start text, puts the cursor where the rep says, types the par keys
and compares: the text with `expect` (edit reps) or the cursor with `target` (move reps). It also counts the par
keys. Reps with fixtures (`file`, `files`, `alternate`, `marks`, `windows`) run on real files written to a
fresh folder per rep, and can also check other files, buffer names, the window layout, tabs and scrolling
(`expect_files`, `end_file`, `end_alternate`, `layout`, `end_window`, `tabs`, `top_line`, `equal`).

    python3 tools/vim/verify.py            # every track
    python3 tools/vim/verify.py vim-basics # one track
"""
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
TRACKS = ROOT / "content" / "vim" / "tracks"
RUNNER = ROOT / "tools" / "vim" / "run_reps.lua"


def natural(path) -> list:
    """Sort key that puts lesson 100 after lesson 92: digit runs compare as numbers."""
    return [int(t) if t.isdigit() else t for t in re.split(r"(\d+)", str(path))]


def par_keys(par: str) -> tuple[str, int]:
    """Turn a par string into Vim key notation and a key count.

    Par is space-separated: commands as typed (`w`, `cw`, `12G`, `<Esc>`, `<C-r>`), and text typed in Insert
    mode or on the command line in double quotes (`"sum"`, `"%s/a/b/g"`). A register prefix outside quotes is
    written with a backslash: `\\"2p`, `\\"Ayy`. `<...>` counts as one key; every other character counts as one key.
    """
    keys, count = [], 0
    for tok in re.findall(r'"(?:[^"\\]|\\.)*"|\S+', par):
        if tok.startswith('"') and len(tok) >= 2 and tok.endswith('"'):
            text = tok[1:-1].replace('\\"', '"').replace("\\\\", "\\")
            count += len(text)
            keys.append(text.replace("<", "<lt>"))
        else:
            count += len(re.findall(r'<[^>]+>|\\"|.', tok))
            keys.append(tok.replace('\\"', '"'))
    return "".join(keys), count


def lines_of(text: str) -> list[str]:
    return text.removesuffix("\n").split("\n")


skipped: list[str] = []

FIXTURES = ("file", "files", "alternate", "marks", "windows")
CHECKS = ("expect_files", "end_file", "end_alternate", "layout", "end_window", "tabs", "top_line", "equal")


def layout_matches(want, got) -> bool:
    """A layout from winlayout() with file names at the leaves; a wanted leaf "leaf" matches any window."""
    if isinstance(want, str):
        return isinstance(got, str) and (want == "leaf" or want == got)
    if not isinstance(got, list) or len(want) != 2 or len(got) != 2 or want[0] != got[0]:
        return False
    return len(want[1]) == len(got[1]) and all(layout_matches(w, g) for w, g in zip(want[1], got[1]))


def write_fixtures(rep: dict, root: pathlib.Path) -> None:
    """Write the rep's files under root: the current file holds the start text."""
    texts = dict(rep["files_text"])
    texts[rep["file"]] = "\n".join(rep["lines"]) + "\n"
    for name, text in texts.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


def collect(only: str | None):
    reps = []
    for path in sorted(TRACKS.rglob("*.toml"), key=natural):
        if only and only not in str(path.relative_to(TRACKS)):
            continue
        lesson = tomllib.loads(path.read_text())
        for i, rep in enumerate(lesson.get("rep", []), 1):
            if rep.get("verify") is False:
                skipped.append(f"{lesson['id']}#{i}")
                continue
            keys, count = par_keys(rep["par"])
            fixtures = any(k in rep for k in FIXTURES)
            reps.append({
                "fixtures": fixtures,
                "file": rep.get("file", "scratch.txt") if fixtures else None,
                "files_text": rep.get("files", {}),
                "alternate": rep.get("alternate"),
                "marks": rep.get("marks"),
                "windows": [rep["windows"]] if isinstance(rep.get("windows"), str) else rep.get("windows"),
                "checks": {k: rep[k] for k in CHECKS if k in rep},
                "id": f"{lesson['id']}#{i}",
                "path": str(path.relative_to(ROOT)),
                "lines": lines_of(rep["start"]),
                "cursor": rep["cursor"],
                "keys": keys,
                "count": count,
                "expect": lines_of(rep["expect"]) if "expect" in rep else None,
                "target": rep.get("target"),
                "declared": rep.get("par_keys"),
            })
    return reps


def check(reps: list[dict]) -> list[tuple[dict, list[str]]]:
    """Run reps (as collect() makes them) in a clean Neovim; return each failing rep with its reasons."""
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        payload = []
        for n, r in enumerate(reps):
            item = {k: r[k] for k in ("id", "lines", "cursor", "keys")}
            if r["fixtures"]:
                root = pathlib.Path(d, f"rep{n}")
                write_fixtures(r, root)
                item.update(root=str(root), file=r["file"], files=sorted(r["files_text"]))
            for k in ("alternate", "marks", "windows"):
                if r[k] is not None:
                    item[k] = r[k]
            if "expect_files" in r["checks"]:
                item["want_files"] = list(r["checks"]["expect_files"])
            payload.append(item)
        inp.write_text(json.dumps(payload))
        subprocess.run(["nvim", "--clean", "--headless", "-l", str(RUNNER), str(inp), str(out)], check=True, timeout=300, capture_output=True)
        results = {r["id"]: r for r in json.loads(out.read_text())}
    failures = []
    for r in reps:
        got = results[r["id"]]
        why = []
        if got["error"]:
            why.append(f"error: {got['error']}")
        if got["mode"] not in ("n", "nt"):
            why.append(f"ends in mode {got['mode']!r}, not Normal")
        if r["expect"] is not None and got["lines"] != r["expect"]:
            why.append("text differs:\n      want " + json.dumps(r["expect"]) + "\n      got  " + json.dumps(got["lines"]))
        if r["target"] is not None and got["cursor"] != r["target"]:
            why.append(f"cursor {got['cursor']}, want {r['target']}")
        c = r["checks"]
        for name, text in c.get("expect_files", {}).items():
            have = got["files"].get(name) if isinstance(got["files"], dict) else None
            if have != lines_of(text):
                why.append(f"{name} differs:\n      want " + json.dumps(lines_of(text)) + "\n      got  " + json.dumps(have))
        for key, field in (("end_file", "bufname"), ("end_alternate", "alternate"), ("end_window", "winnr"),
                           ("tabs", "tabs"), ("top_line", "topline"), ("equal", "equal")):
            if key in c and got[field] != c[key]:
                why.append(f"{key} {got[field]!r}, want {c[key]!r}")
        if "layout" in c and not layout_matches(c["layout"], got["layout"]):
            why.append(f"layout {json.dumps(got['layout'])}, want {json.dumps(c['layout'])}")
        if r["expect"] is None and r["target"] is None and not c:
            why.append("rep checks nothing: give it expect, target or one of " + ", ".join(CHECKS))
        if r["declared"] is not None and r["declared"] != r["count"]:
            why.append(f"par_keys says {r['declared']}, par has {r['count']}")
        if why:
            failures.append((r, why))
    return failures


def main() -> int:
    only = sys.argv[1] if len(sys.argv) > 1 else None
    reps = collect(only)
    if not reps:
        print("no reps found")
        return 1
    failures = check(reps)
    for r, why in failures:
        print(f"FAIL {r['id']} ({r['path']})")
        for w in why:
            print("   ", w)
    problems = len(failures)
    print(f"{len(reps)} reps, {problems} problems" + (f", {len(skipped)} not checkable here (verify = false)" if skipped else ""))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
