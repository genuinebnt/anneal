#!/usr/bin/env python3
"""Check every Vim tutor rep in a real Neovim.

For each rep in content/vim/tracks/**/*.toml it starts a clean Neovim (`nvim --clean`, no config: stock
behaviour), loads the start text, puts the cursor where the rep says, types the par keys and compares:
the text with `expect` (edit reps) or the cursor with `target` (move reps). It also counts the par keys.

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
            reps.append({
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


def main() -> int:
    only = sys.argv[1] if len(sys.argv) > 1 else None
    reps = collect(only)
    if not reps:
        print("no reps found")
        return 1
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        inp.write_text(json.dumps([{k: r[k] for k in ("id", "lines", "cursor", "keys")} for r in reps]))
        subprocess.run(["nvim", "--clean", "--headless", "-l", str(RUNNER), str(inp), str(out)], check=True, timeout=300, capture_output=True)
        results = {r["id"]: r for r in json.loads(out.read_text())}
    problems = 0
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
        if r["expect"] is None and r["target"] is None:
            why.append("rep has neither expect nor target")
        if r["declared"] is not None and r["declared"] != r["count"]:
            why.append(f"par_keys says {r['declared']}, par has {r['count']}")
        if why:
            problems += 1
            print(f"FAIL {r['id']} ({r['path']})")
            for w in why:
                print("   ", w)
    print(f"{len(reps)} reps, {problems} problems" + (f", {len(skipped)} not checkable here (verify = false)" if skipped else ""))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
