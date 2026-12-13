"""Power Jungle drills for Vim Power section 21 (quickfix and grep): one edit in every file a search finds.

Real files: the drill writes every start and end text, verify.py and the browser's Neovim judge the result.
"""
from corpus import Snippet

from power_lib import Drill, Rep, Skip
from power_drills.s20 import FILES, LEAD, NAMES


def _files(rng, old, new, count, op):
    names = sorted(rng.sample(FILES, count))
    start, end = {}, {}
    for n in names:
        lines = [l.format(ID=old) for l in rng.sample(LEAD, 3)]
        lines.insert(rng.randrange(len(lines) + 1), f"mod {n};")
        start[f"src/{n}.rs"] = "\n".join(lines) + "\n"
        if op == "delete":
            end[f"src/{n}.rs"] = "\n".join(l for l in lines if old not in l) + "\n"
        else:
            end[f"src/{n}.rs"] = "\n".join(lines).replace(old, new) + "\n"
    return names, start, end


def _build(rng, drill, op, command, goal):
    old, new = rng.choice(NAMES)
    names, start, end = _files(rng, old, new, rng.choice([2, 3]), op)
    here = f"src/{names[0]}.rs"
    sn = Snippet(start[here].rstrip("\n").split("\n"), "rust", "inline")
    extra = {"file": here, "windows": ["set ve= noscb nocrb"], "files": {k: v for k, v in start.items() if k != here},
             "expect": end[here], "expect_files": {k: v for k, v in end.items() if k != here}}
    return Rep(drill, goal.format(old=old, new=new), sn, (1, 1), command.format(old=old, new=new), extra=extra)


def cdo(rng, corpus):
    return _build(rng, ":cdo", "rename",
                  ': "vimgrep /{old}/ src/*.rs" <CR> : "cdo s/{old}/{new}/ | update" <CR> <CR>',
                  "Rename `{old}` to `{new}` on every line that has it in the Rust files under `src/`, and save them.")


def cfdo(rng, corpus):
    return _build(rng, ":cfdo", "rename",
                  ': "vimgrep /{old}/ src/*.rs" <CR> : "cfdo %s/{old}/{new}/g | update" <CR> <CR>',
                  "Rename every `{old}` to `{new}` in the Rust files under `src/` that have it, and save them.")


def cdo_delete(rng, corpus):
    return _build(rng, ":cdo d", "delete",
                  ': "vimgrep /{old}/ src/*.rs" <CR> : "cdo d | update" <CR> <CR>',
                  "Delete every line with `{old}` in the Rust files under `src/`, and save them.")


SECTION = dict(
    dir="21-quickfix-and-grep",
    title="Quickfix and grep",
    summary="Search every file with `:vimgrep`, then change every match with `:cdo` and `:cfdo`.",
    drills=[
        Drill(":cdo", ":vimgrep, :cdo", [103], cdo),
        Drill(":cfdo", ":cfdo", [103], cfdo),
        Drill(":cdo d", ":cdo d", [103], cdo_delete),
    ],
)
