"""Power Jungle drills for Vim Power section 22 (diff mode): send or take every change between two files.

Real files: the drill writes every start and end text, verify.py and the browser's Neovim judge the result.
"""
from power_lib import Drill, Rep, Skip, snippet

EXT = {"rust": "rs", "python": "py", "tsx": "tsx", "toml": "toml", "sql": "sql", "yaml": "yaml", "markdown": "md"}
TAGS = {"rust": " // old", "python": "  # old", "tsx": " // old", "toml": "  # old", "sql": " -- old", "yaml": "  # old",
        "markdown": " (old)"}


def _pair(rng, corpus):
    """The snippet (the file in the window), the other file (the snippet with some lines changed), the changed line indexes."""
    sn = snippet(rng, corpus, 10, 16, langs=list(EXT))
    n = len(sn.lines)
    count = rng.randint(2, 3)
    pool = [i for i in range(2, n) if sn.lines[i].strip()]
    rng.shuffle(pool)
    at = []
    for i in pool:
        if all(abs(i - j) >= 3 for j in at):
            at.append(i)
        if len(at) == count:
            break
    if len(at) < count:
        raise Skip
    at.sort()
    other = list(sn.lines)
    for i in at:
        other[i] = sn.lines[i] + TAGS[sn.lang]
    return sn, other, at, EXT[sn.lang]


def _rep(rng, corpus, drill, par_of, goal, result):
    sn, other, at, ext = _pair(rng, corpus)
    a, b = f"new.{ext}", f"old.{ext}"
    text_a, text_b = "\n".join(sn.lines) + "\n", "\n".join(other) + "\n"
    expect_a, expect_b = result(sn.lines, other, at)
    extra = {"file": a, "files": {b: text_b}, "windows": [f"vert diffsplit {b}", "wincmd l"]}
    if expect_a != text_a:
        extra["expect"] = expect_a
    if expect_b != text_b:
        extra["expect_files"] = {b: expect_b}
    return Rep(drill, goal, sn, (1, 1), par_of(at), extra=extra)


def dp(rng, corpus):
    return _rep(rng, corpus, "dp", lambda at: " ".join(["]c dp"] * len(at)),
                "The old version is open beside this file, compared. Send every change to it, so the two files are the same.",
                lambda a, b, at: ("\n".join(a) + "\n", "\n".join(a) + "\n"))


def do(rng, corpus):
    return _rep(rng, corpus, "do", lambda at: " ".join(["]c do"] * len(at)),
                "The old version is open beside this file, compared. Take every change from it, so the two files are the same.",
                lambda a, b, at: ("\n".join(b) + "\n", "\n".join(b) + "\n"))


def nth(rng, corpus):
    sn, other, at, ext = _pair(rng, corpus)
    k = rng.randint(2, len(at))
    a, b = f"new.{ext}", f"old.{ext}"
    sent = list(other)
    sent[at[k - 1]] = sn.lines[at[k - 1]]
    extra = {"file": a, "files": {b: "\n".join(other) + "\n"}, "windows": [f"vert diffsplit {b}", "wincmd l"],
             "expect_files": {b: "\n".join(sent) + "\n"}}
    ordinal = {2: "second", 3: "third"}[k]
    return Rep("{n}]c", f"The old version is open beside this file, compared. Send only the {ordinal} change to it.", sn, (1, 1),
               f"{k}]c dp", extra=extra)


SECTION = dict(
    dir="22-diff-mode",
    title="Diff mode",
    summary="Send a change with `dp`, take one with `do`, and walk the changes with `]c`.",
    drills=[
        Drill("dp", "]c dp", [108], dp),
        Drill("do", "]c do", [108], do),
        Drill("{n}]c", "{n}]c dp", [107, 108], nth),
    ],
)
