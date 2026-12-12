"""Power Jungle drills for Vim Power section 20 (buffers, the argument list and files).

These reps run on real files: the drill writes every file's start and end text itself, and verify.py (and the
browser's Neovim) judge the result by `expect` (the file in the window) and `expect_files` (the others).
"""
from corpus import Snippet

from power_lib import Drill, Rep, Skip

NAMES = [("Config", "Settings"), ("Request", "Call"), ("Handler", "Route"), ("Store", "Repo"), ("Event", "Signal"),
         ("Client", "Session"), ("Output", "Report"), ("Parser", "Reader")]
LEAD = ["use crate::{ID};", "pub struct {ID} {{ id: u32 }}", "fn make() -> {ID} {{ {ID} {{ id: 1 }} }}",
        "impl {ID} {{ fn id(&self) -> u32 {{ self.id }} }}", "// {ID} is the main type here", "type Alias = {ID};"]
FILES = ["main", "lib", "util", "model"]


def _texts(rng, old, new, count):
    names = rng.sample(FILES, count)
    start, end = {}, {}
    for n in names:
        lines = [l.format(ID=old) for l in rng.sample(LEAD, 3)]
        lines.insert(rng.randrange(len(lines) + 1), f"mod {n};")
        start[f"src/{n}.rs"] = "\n".join(lines) + "\n"
        end[f"src/{n}.rs"] = "\n".join(lines).replace(old, new) + "\n"
    return names, start, end


def _many(rng, corpus, command, drill, how):
    old, new = rng.choice(NAMES)
    names, start, end = _texts(rng, old, new, rng.choice([2, 3]))
    first = f"src/{sorted(names)[0]}.rs"
    here = first
    others = {k: v for k, v in start.items() if k != here}
    sn = Snippet(start[here].rstrip("\n").split("\n"), "rust", "inline")
    extra = {"file": here, "windows": ["set ve= noscb nocrb"], "files": others,
             "expect": end[here], "expect_files": {k: v for k, v in end.items() if k != here}}
    goal = f"Rename `{old}` to `{new}` {how}."
    return Rep(drill, goal, sn, (1, 1), command.format(old=old, new=new), extra=extra)


def argdo(rng, corpus):
    return _many(rng, corpus, ': "args src/*.rs" <CR> : "argdo %s/{old}/{new}/ge | update" <CR> <CR>', ":argdo",
                 "in every Rust file under `src/` and save them")


def bufdo(rng, corpus):
    return _many(rng, corpus, ': "bufdo %s/{old}/{new}/ge | update" <CR> <CR>', ":bufdo",
                 "in every open buffer and save them")


def read_file(rng, corpus):
    head = rng.choice([["// Copyright 2026 the authors", "// SPDX-License-Identifier: MIT"],
                       ["#![forbid(unsafe_code)]", "#![warn(missing_docs)]"],
                       ["use std::fmt;", "use std::io;"]])
    words = rng.sample(["load", "parse", "check", "build", "emit", "merge", "split", "flush", "retry", "close"], 5)
    body = [f"pub fn {w}_{i}() {{}}" for i, w in enumerate(words[:rng.randint(3, 5)])]
    at = rng.randrange(len(body))
    sn = Snippet(body, "rust", "inline")
    after = body[:at + 1] + head + body[at + 1:]
    extra = {"file": "src/lib.rs", "windows": ["set ve= noscb nocrb"], "files": {"src/header.rs": "\n".join(head) + "\n"},
             "expect": "\n".join(after) + "\n"}
    return Rep(":r", f"Insert the lines of `src/header.rs` below `{body[at][7:-5]}`.", sn, (at + 1, 1), ': "r src/header.rs" <CR>',
               extra=extra)


SECTION = dict(
    dir="20-buffers-args-and-files",
    title="Buffers, args and files",
    summary="One edit in many files with `:argdo` and `:bufdo`, and reading a file in with `:r`.",
    drills=[
        Drill(":argdo", ":args and :argdo", [96], argdo),
        Drill(":bufdo", ":bufdo", [97], bufdo),
        Drill(":r", ":r file", [98], read_file),
    ],
)
