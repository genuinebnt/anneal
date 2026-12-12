"""Authoring helper for Vim Power lessons (used from inside the repo or a worktree of it: ROOT is the git
toplevel of the current directory).

A rep is a dict:
    goal, cursor=(line, col) 1-based, par,
    text="inline code\\nover lines"   OR   src="path/in/repo", at=first_line, n=lines
    edit=True   -> the lesson checks the final text (expect); else the final cursor (target)
    top=True    -> also record top_line (screen reps; lines of the text must be <= 78 columns wide)
    tl="text"   -> sanity check: the line the cursor lands on contains this text
    want=lambda out: bool -> any other sanity check on the oracle's outcome (out has lines, cursor, topline, mode)
    files={...}, file="x.rs", marks={...}, windows=[...], alternate="..", end_file=.., etc.: fixtures and checks as
    in content/vim/README.md (copied through unchanged; for those the oracle is NOT used for the outcome, you
    give `expect`/`target`/checks yourself and verify.py judges them)
The oracle types the par into `nvim --clean` (tools/vim/run_reps.lua) and records what it leaves behind.

    write_section("03-precise-text-objects", "Precise text objects", "summary", [
        ("11-brackets-by-other-names", dict(id="vim-power/11", title=..., new_keys=[...], guided=2, why="...",
                                            config_note="..."), reps), ... 5 lessons, the last kind="test"])
"""
import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True,
                                   check=True).stdout.strip())
sys.path.insert(0, str(ROOT / "tools/vim"))
from verify import par_keys  # noqa: E402

FIXTURE_KEYS = ("file", "files", "marks", "windows", "alternate")
CHECK_KEYS = ("expect_files", "end_file", "end_alternate", "layout", "end_window", "tabs", "top_line", "equal")


def lines_of(r: dict) -> list[str]:
    if "text" in r:
        return r["text"].strip("\n").split("\n")
    lines = (ROOT / r["src"]).read_text().split("\n")
    out = lines[r["at"] - 1: r["at"] - 1 + r["n"]]
    assert len(out) == r["n"], r["src"]
    return out


def run(reps: list[dict]) -> list[dict]:
    jobs = []
    for i, r in enumerate(reps):
        r["lines"] = lines_of(r)
        if any(k in r for k in FIXTURE_KEYS):  # fixture reps: you give expect/target/checks; verify.py judges them
            assert "expect" in r or "target" in r or any(k in r for k in CHECK_KEYS), ("give the outcome", r["goal"])
            continue
        keys, _ = par_keys(r["par"])
        if r.get("top"):
            assert max(len(l) for l in r["lines"]) <= 78, ("a screen rep needs lines of at most 78 columns", r["goal"])
        jobs.append({"id": str(i), "lines": r["lines"], "cursor": list(r["cursor"]), "keys": keys, "_i": i})
    with tempfile.TemporaryDirectory() as d:
        inp, out = pathlib.Path(d, "in.json"), pathlib.Path(d, "out.json")
        inp.write_text(json.dumps([{k: v for k, v in j.items() if k != "_i"} for j in jobs]))
        for j in jobs:
            j["id"] = str(j["_i"])
        p = subprocess.run(["nvim", "--clean", "--headless", "-l", str(ROOT / "tools/vim/run_reps.lua"), str(inp), str(out)],
                           capture_output=True, text=True, timeout=300)
        if p.returncode:
            raise SystemExit(p.stderr)
        for j, o in zip(jobs, json.loads(out.read_text())):
            reps[j["_i"]]["got"] = o
    for r in reps:
        if "got" not in r:
            continue
        o = r["got"]
        assert not o.get("error"), (r["goal"], o.get("error"))
        assert o.get("mode") in ("n", "nt"), ("rep ends outside Normal mode", r["goal"], o.get("mode"))
        if "tl" in r:
            assert r["tl"] in r["lines"][o["cursor"][0] - 1], (r["goal"], r["lines"][o["cursor"][0] - 1])
        if "want" in r:
            assert r["want"](o), ("want failed", r["goal"], o)
    return reps


def t_str(s: str) -> str:
    return json.dumps(s)


def block(lines: list[str]) -> str:
    text = "\n".join(lines) + "\n"
    assert '"""' not in text and "\\" not in text, ("a backslash or triple quote in text needs escaping", text[:80])
    return '"""\n' + text + '"""'


def tv(v) -> str:
    """A Python value as an inline TOML value."""
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(v)
    if isinstance(v, str):
        return json.dumps(v)
    if isinstance(v, (list, tuple)):
        return "[" + ", ".join(tv(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{json.dumps(k)} = {tv(x)}" for k, x in v.items()) + " }"
    raise TypeError(v)


def rep_toml(r: dict) -> str:
    o = r.get("got")
    s = ["[[rep]]", f"goal = {t_str(r['goal'])}", f"start = {block(r['lines'])}", f"cursor = {list(r['cursor'])}"]
    for k in FIXTURE_KEYS:
        if k in r:
            s.append(f"{k} = {tv(r[k])}")
    if o is None:  # a fixture rep: the outcome is given
        if "expect" in r:
            s.append(f"expect = {block(r['expect'].strip(chr(10)).split(chr(10)))}")
        if "target" in r:
            s.append(f"target = {list(r['target'])}")
    elif r.get("edit"):
        assert o["lines"] != r["lines"], ("no change", r["goal"])
        s.append(f"expect = {block(o['lines'])}")
    else:
        assert list(o["cursor"]) != list(r["cursor"]) or r.get("top"), ("the cursor does not move", r["goal"])
        s.append(f"target = {list(o['cursor'])}")
    if r.get("top") and o is not None:
        s.append(f"top_line = {o['topline']}")
    for k in CHECK_KEYS[:-3] + ("tabs", "equal"):
        if k in r and k != "top_line":
            s.append(f"{k} = {tv(r[k])}")
    par = r["par"]
    s.append("par = " + t_str(par))  # a TOML basic string: backslashes and quotes are escaped
    return "\n".join(s)


def lesson_toml(head: dict, reps: list[dict]) -> str:
    h = [f"id = {t_str(head['id'])}", f"title = {t_str(head['title'])}", f"kind = {t_str(head.get('kind', 'learn'))}"]
    if head.get("requires"):
        h.append(f"requires = {json.dumps(head['requires'])}")
    h.append(f"new_keys = {json.dumps(head.get('new_keys', []))}")
    if "guided" in head:
        h.append(f"guided = {head['guided']}")
    h.append('why = """\n' + head["why"].strip() + '\n"""')
    if head.get("config_note"):
        h.append(f"config_note = {t_str(head['config_note'])}")
    return "\n".join(h) + "\n\n" + "\n\n".join(rep_toml(r) for r in reps) + "\n"


def summary(reps: list[dict]) -> None:
    for i, r in enumerate(reps):
        o = r.get("got")
        if o is None:
            print(f"  {i} {r['goal'][:78]} | fixture rep (outcome given)")
        elif r.get("edit"):
            print(f"  {i} {r['goal'][:78]} | lines {len(r['lines'])}->{len(o['lines'])} cursor {o['cursor']}")
        else:
            print(f"  {i} {r['goal'][:78]} | cursor {r['cursor']} -> {o['cursor']} top {o['topline']}")


def write_section(dirname: str, title: str, blurb: str, lessons: list) -> None:
    out = ROOT / "content/vim/tracks/vim-power" / dirname
    out.mkdir(parents=True, exist_ok=True)
    assert len(lessons) == 5 and lessons[-1][1].get("kind") == "test", "five lessons, the last one a test"
    for name, head, reps in lessons:
        run(reps)
        print(head["id"], head["title"])
        summary(reps)
        (out / f"{name}.toml").write_text(lesson_toml(head, reps))
    num = dirname.split("-")[0]
    (out / "_section.toml").write_text(f'id = "{num}"\ntitle = {t_str(title)}\nsummary = {t_str(blurb)}\n')
