#!/usr/bin/env python3
"""Power Jungle: the practice track for Vim Power, generated from real code in this repository.

    python3 tools/vim/power_jungle.py                 # every section, seed 1
    python3 tools/vim/power_jungle.py --only 01-      # one section
    python3 tools/vim/verify.py power-jungle

Same levels as Vim Jungle (blocked, serial, mixed, against the ghost; see README.md) and the same
checks. The difference is the pars: Power drills are about one specific key, so the par is fixed by the
drill (`23j`, `d4j`, `<C-f>`, `gd`) instead of searched, and `verify.py`, `par_search.py` and the browser
check judge it afterwards. The result of each rep (the text, the cursor, the first line on screen) is
whatever Neovim leaves behind after the par, and the drill's `want` function says whether that is what the
drill means (`gd` must land on the line that declares the name).
"""
import argparse
import json
import pathlib
import random
import re
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import generate as G  # noqa: E402
import power_lib as PL  # noqa: E402
from corpus import Corpus  # noqa: E402
from power_lib import Skip, run_reps, to_dict  # noqa: E402

ROOT = G.ROOT
TRACK = "power-jungle"
POWER = "vim-power"
RUNNER = ROOT / "tools" / "vim" / "run_reps.lua"


# ---------------------------------------------------------------------------------------------------------
# Drills and levels: one module per section in power_drills/ (each defines SECTION)

import importlib  # noqa: E402

SECTIONS = []
for _f in sorted((pathlib.Path(__file__).resolve().parent / "power_drills").glob("s*.py")):
    _m = importlib.import_module(f"power_drills.{_f.stem}")
    SECTIONS.append((_m.SECTION["dir"], _m.SECTION["title"], _m.SECTION["drills"], _m.SECTION["summary"]))
DRILLS = {d.name: d for _, _, ds, _ in SECTIONS for d in ds}
SECTION_SUMMARY = {d: summ for d, _, _, summ in SECTIONS}
TRACK_TOML = '''id = "power-jungle"
title = "Power Jungle"
kind = "practice"
practice_for = "vim-power"
summary = "Muscle memory for every Vim Power section: each pattern blocked, then in order, then mixed with older ones, then against the ghost."
engine = "browser"
stock = true   # stock Vim and Neovim behaviour only; verified in `nvim --clean`
generated = "python3 tools/vim/power_jungle.py"
published = true
'''


def power_lessons() -> list[tuple[str, list[str]]]:
    out = []
    for path in sorted((G.TRACKS / POWER).rglob("*.toml"), key=G.par_search.natural):
        if not path.name.startswith("_"):
            lesson = tomllib.loads(path.read_text())
            out.append((lesson["id"], lesson.get("new_keys", [])))
    return out


def keys_upto(lesson: str) -> list[str]:
    keys = G.keys_upto(G.basics_lessons()[-1][0])
    for lid, new in power_lessons():
        keys += [k for k in new if k not in keys]
        if lid == lesson:
            return keys
    raise SystemExit(f"no lesson {lesson}")


def levels(seed: int) -> list[dict]:
    out, older = [], []
    for sec, title, drills, _ in SECTIONS:
        names = [d.name for d in drills]
        specs = []
        chunks = G.balanced(names, 3)
        for j, chunk in enumerate(chunks, 1):
            specs.append(("blocked", f"0{j}-blocked", f"Blocked: {' · '.join(DRILLS[d].title for d in chunk)}", chunk,
                          G.blocked_slots(chunk, 16)))
        specs.append(("serial", f"0{len(chunks) + 1}-serial", f"Serial: {title.lower()} in order", names,
                      [names[i % len(names)] for i in range(16)]))
        n = len(chunks) + 2
        for phase, label_ in (("mixed", "Mixed"), ("ghost", "Against the ghost")):
            rng = random.Random(G.seed_for(seed, f"{sec}-{phase}-slots"))
            slots = G.mixed_slots(rng, names, older, 16)
            what = f"{title.lower()} with what came before" if older else title.lower()
            specs.append((phase, f"0{n}-{phase}", f"{label_}: {what}", sorted(set(slots), key=slots.index), slots))
            n += 1
        for phase, fname, ltitle, used, slots in specs:
            req = sorted({l for d in set(slots) for l in DRILLS[d].lessons})
            out.append({"section": sec, "section_title": title, "file": fname, "title": ltitle, "phase": phase,
                        "slots": slots, "requires": req, "keys": keys_upto(req[-1]),
                        "drills": sorted(set(slots), key=slots.index)})
        older += names
    for i, lv in enumerate(out, 1):
        lv["number"] = i
        lv["ghost_per_key"], lv["ghost_pause"] = G.ghost(i, len(out))
    return out


COUNTER = [0]


def fill(lv: dict, corpus: Corpus, seed: int, seen: set[str], reps: list | None = None) -> list[dict | None]:
    """Reps for the empty slots of `reps` (all of them at first): a few candidates per slot, a few rounds."""
    rng = random.Random(seed)
    reps = reps if reps is not None else [None] * len(lv["slots"])
    for rnd in range(12):
        pending = [i for i, r in enumerate(reps) if r is None]
        if not pending:
            break
        cands = []
        for i in pending:
            for _ in range(3 + rnd):
                try:
                    cands.append((i, DRILLS[lv["slots"][i]].build(rng, corpus)))
                except (Skip, ValueError, IndexError):
                    pass
        run_reps([c for _, c in cands])
        good = []
        for i, c in cands:
            d = to_dict(c)
            if d and d["start"] not in seen:
                COUNTER[0] += 1
                d["_id"], d["_keys"] = f"{lv['id']}#{COUNTER[0]}", lv["keys"]
                good.append((i, d))
        bad = G.check_reps([d for _, d in good])
        taken = set()
        for i, d in good:
            if reps[i] is None and i not in taken and d["_id"] not in bad and d["start"] not in seen:
                reps[i] = d
                seen.add(d["start"])
                taken.add(i)
    return reps


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--only", help="comma-separated parts of level ids (01-, 02-03)")
    args = ap.parse_args()
    base = G.TRACKS / TRACK
    base.mkdir(parents=True, exist_ok=True)
    (base / "_track.toml").write_text(TRACK_TOML)
    corpus = Corpus()
    total = 0
    seen: set[str] = set()
    for lv in levels(args.seed):
        sec = lv["section"]
        lv["id"] = f"{TRACK}/{sec[:2]}-{lv['file'][:2]}"
        if args.only and not any(o in lv["id"] for o in args.only.split(",")):
            continue
        folder = base / sec
        folder.mkdir(exist_ok=True)
        (folder / "_section.toml").write_text(
            f'id = "{sec[:2]}"\ntitle = {G.t_str(lv["section_title"])}\nsummary = {G.t_str(SECTION_SUMMARY[sec])}\n')
        lseed = G.seed_for(args.seed, lv["id"])
        reps = fill(lv, corpus, lseed, seen)
        for _ in range(2):  # a rep that only fails after the others (state left behind) is made again
            bad = G.check_reps([r for r in reps if r], together=True)
            redo = [i for i, r in enumerate(reps) if r and r["_id"] in bad]
            if not redo:
                break
            for i in redo:
                seen.discard(reps[i]["start"])
                reps[i] = None
            reps = fill(lv, corpus, lseed + 1, seen, reps)
        got = [r for r in reps if r]
        missing = [lv["slots"][i] for i, r in enumerate(reps) if r is None]
        if not got:
            print(f"{lv['id']}: no reps, not written")
            continue
        (folder / f"{lv['file']}.toml").write_text(
            G.level_toml(lv, got, lseed).replace("tools/vim/generate.py", "tools/vim/power_jungle.py"))
        total += len(got)
        print(f"{lv['id']}: {len(got)}/{len(reps)} reps" + (f" (missing {', '.join(missing)})" if missing else ""), flush=True)
    print(f"{total} reps written")
    return 0


if __name__ == "__main__":
    sys.exit(main())
