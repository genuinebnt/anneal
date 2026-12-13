"""Power Jungle drills for Vim Power section 08 (global and normal)."""
import dataclasses
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, snippet

tok = G.D.tok  # typed text as a par token
WORD = re.compile(r"(?<!\w)[A-Za-z_]\w{2,}(?!\w)")
STOP = set("""let mut fn pub use self Self for in if else return match impl struct enum const def class import from None True
False var async await true false null new type this with not and the str int bool usize u8 u32 u64 i32 i64 f64 Vec Some Ok
Err Option Result String""".split())
NEW_NAMES = ["value", "item", "entry", "node", "slot", "chunk", "total", "state", "cursor", "handle", "token", "batch",
             "frame", "span", "cell", "block"]


def same(lines):
    return lambda o: o["lines"] == lines


def word_lines(lines):
    """word -> sorted list of the lines (0-based) that contain it as a whole word, once."""
    out = {}
    for li, l in enumerate(lines):
        found = WORD.findall(l)
        for w in set(found):
            if w not in STOP and found.count(w) == 1 and l.count(w) == 1:
                out.setdefault(w, []).append(li)
    return out


def filtered_sub(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    wl = word_lines(lines)
    rng.shuffle(items := list(wl.items()))
    for f, fl in items:
        if not 2 <= len(fl) <= 5 or len(f) < 4:
            continue
        for t, tl in wl.items():
            if t == f or len(t) < 4 or f in t or t in f:
                continue
            inside = [i for i in tl if i in fl]
            outside = [i for i in tl if i not in fl]
            if len(inside) >= 2 and outside and not any(f in lines[i] for i in outside):
                new = rng.choice([n for n in NEW_NAMES if not any(n in l for l in lines)] or ["xx"])
                want_lines = [l.replace(t, new) if f in l else l for l in lines]
                return Rep(":g/pat/s", f"Rename `{t}` to `{new}` on the lines that have `{f}`; the other `{t}` stay.", sn, (1, 1),
                           ": " + tok(f"g/{f}/s/{t}/{new}/g") + " <CR>", edit=True, want=same(want_lines))
    raise Skip


def filtered_copy(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    if rng.random() < 0.5:
        kws = [k for k in ("fn ", "use ", "let ", "def ", "import ", "pub ", "struct ", "const ")
               if 2 <= sum(1 for l in lines if l.startswith(k)) <= 5]
        if not kws:
            raise Skip
        k = rng.choice(kws)
        hit = [l for l in lines if l.startswith(k)]
        return Rep(":g/pat/t", f"Add a copy of every line that starts with `{k.strip()}` at the end of the file, in the same order.",
                   sn, (1, 1), ": " + tok(f"g/^{k.strip()}/t$") + " <CR>", edit=True, want=same(lines + hit))
    wl = word_lines(lines)
    cands = [w for w, ls in wl.items() if 2 <= len(ls) <= 4 and len(w) >= 4 and lines[ls[0]].strip()]
    if not cands or sn.comment is None:
        raise Skip
    w = rng.choice(cands)
    c = sn.comment
    out = []
    for l in lines:
        out.append(l)
        if w in l:
            out.append(c + " " + l)
    esc = c.replace("/", "\\/")
    return Rep(":g/pat/t", f"Keep a commented-out copy of every line that has `{w}` right below it.", sn, (1, 1),
               ": " + tok(f"g/{w}/t.|s/^/{esc} /") + " <CR>", edit=True, want=same(out))


def to_top(rng, corpus):
    sn = snippet(rng, corpus, 16, 36)
    lines = sn.lines
    wl = word_lines(lines)
    cands = [w for w, ls in wl.items() if 2 <= len(ls) <= 5 and len(w) >= 3]
    if not cands:
        raise Skip
    w = rng.choice(cands)
    hit = [l for l in lines if w in l]
    rest = [l for l in lines if w not in l]
    return Rep(":g/pat/m0", f"Move every line that has `{w}` to the top, the last one first.", sn, (1, 1),
               ": " + tok(f"g/{w}/m0") + " <CR>", edit=True, want=same(hit[::-1] + rest))


def around(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    wl = word_lines(lines)
    cands = []
    for w, ls in wl.items():
        if 2 <= len(ls) <= 4 and len(w) >= 3 and all(i + 1 < len(lines) and i + 1 not in ls for i in ls) \
                and all(j - i > 1 for i, j in zip(ls, ls[1:])):
            cands.append((w, ls))
    if not cands:
        raise Skip
    w, ls = rng.choice(cands)
    if rng.random() < 0.5:
        gone = set(ls) | {i + 1 for i in ls}
        return Rep(":g/pat/,+1d", f"Delete every line that has `{w}` together with the line under it.", sn, (1, 1),
                   ": " + tok(f"g/{w}/,+1d") + " <CR>", edit=True, want=same([l for i, l in enumerate(lines) if i not in gone]))
    gone = {i + 1 for i in ls}
    return Rep(":g/pat/,+1d", f"Delete the line under every line that has `{w}`; the lines that have `{w}` stay.", sn, (1, 1),
               ": " + tok(f"g/{w}/+1d") + " <CR>", edit=True, want=same([l for i, l in enumerate(lines) if i not in gone]))


def with_blanks(sn, rng):
    """The snippet with some runs of empty lines (and blank lines holding spaces) made up."""
    lines = [l for l in sn.lines]
    out = []
    for i, l in enumerate(lines):
        out.append(l)
        if i < len(lines) - 1 and l.strip() and rng.random() < 0.18:
            out.extend([""] * rng.choice([2, 3]))
    return dataclasses.replace(sn, lines=out)


def squeeze(rng, corpus):
    sn = with_blanks(snippet(rng, corpus, 14, 30), rng)
    lines = sn.lines
    if not any(a == b == "" for a, b in zip(lines, lines[1:])) or not lines[-1].strip():
        if not lines[-1].strip():
            raise Skip
        raise Skip
    out = []
    for l in lines:
        if l == "" and out and out[-1] == "":
            continue
        out.append(l)
    return Rep(":v/./,/./-j", "Squeeze every run of empty lines down to one.", sn, (1, 1), ": " + tok("v/./,/./-j") + " <CR>",
               edit=True, want=same(out))


def tidy(rng, corpus):
    sn = snippet(rng, corpus, 14, 30)
    lines = list(sn.lines)
    if rng.random() < 0.5:
        out = []
        for i, l in enumerate(lines):
            out.append(l)
            if i < len(lines) - 1 and l.strip() and rng.random() < 0.25:
                out.append(rng.choice(["", "  ", "    ", "\t"]))
        if not any(not l.strip() for l in out) or not out[-1].strip():
            raise Skip
        if not any(l and not l.strip() for l in out):
            raise Skip
        sn2 = dataclasses.replace(sn, lines=out)
        return Rep(":g/^\\s*$/d", "Delete every blank line, including the ones that only hold spaces.", sn2, (1, 1),
                   ": " + tok("g/^\\s*$/d") + " <CR>", edit=True, want=same([l for l in out if l.strip()]))
    out = [l + rng.choice(["  ", " ", "   ", "\t"]) if l.strip() and rng.random() < 0.3 else l for l in lines]
    if out == lines or not any(l.strip() and l != l.rstrip() for l in out):
        raise Skip
    sn2 = dataclasses.replace(sn, lines=out)
    return Rep(":g/^\\s*$/d", "Remove the trailing spaces and tabs from every line.", sn2, (1, 1),
               ": " + tok("%s/\\s\\+$//") + " <CR>", edit=True, want=same([l.rstrip() for l in out]))


def macro_range(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    opts = list("=:,;(")
    rng.shuffle(opts)
    for c in opts:
        has = [i for i, l in enumerate(lines) if c in l]
        if len(has) < 3 or len(has) > 10 or len(has) == len(lines):
            continue
        l0 = has[0]
        if any(i > l0 and c not in lines[i] for i in range(l0 + 1, len(lines))) is False:
            continue
        if has[-1] - l0 < 3 or l0 > 2:
            continue
        r = rng.choice([x for x in "-_|+" if x != c])
        suffix = rng.choice([" ;", " !", " <-", " ~"])
        out = [l.replace(c, r, 1) + suffix if c in l else l for l in lines]
        if any(r in l for l in lines):
            continue
        par = f'qa f{c} r{r} A {tok(suffix)} <Esc> q : "{l0 + 2},$norm @a" <CR>'
        goal = f"On every line that has a `{c}`, replace the first one with `{r}` and add `{suffix}` at the end; the other lines stay."
        return Rep(":norm @a", goal, sn, (l0 + 1, 1), par, edit=True, want=same(out))
    raise Skip


def macro_global(rng, corpus):
    sn = snippet(rng, corpus, 18, 40)
    lines = sn.lines
    wl = word_lines(lines)
    cands = [(w, ls) for w, ls in wl.items() if 2 <= len(ls) <= 5 and len(w) >= 4 and lines[ls[0]].strip()]
    if not cands:
        raise Skip
    w, ls = rng.choice(cands)
    pre, post = rng.choice([("[", "]"), ("(", ")"), ("<", ">")])
    first = ls[0]
    out = []
    for l in lines:
        if w in l:
            ind = len(l) - len(l.lstrip())
            out.append(l[:ind] + pre + l[ind:] + post)
        else:
            out.append(l)
    par = f'qa I {tok(pre)} <Esc> A {tok(post)} <Esc> q u u : {tok(f"g/{w}/norm @a")} <CR>'
    goal = f"Put `{pre}` in front of the text and `{post}` at the end of every line that has `{w}`; the other lines stay."
    return Rep(":g/pat/norm @a", goal, sn, (first + 1, 1), par, edit=True, want=same(out))


SECTION = dict(
    dir='08-global-and-normal',
    title='Global and normal',
    summary='Run any command on the matching lines, work on the lines around them, replay a macro over a range, and squeeze blank lines.',
    drills=[
        Drill(':g/pat/s', ':g/pat/s/a/b/', [36], filtered_sub),
        Drill(':g/pat/t', ':g/pat/t$ t.', [36], filtered_copy),
        Drill(':g/pat/m0', ':g/pat/m0', [36], to_top),
        Drill(':g/pat/,+1d', ':g/pat/,+1d +1d', [37], around),
        Drill(':norm @a', ':2,$norm @a', [38], macro_range),
        Drill(':g/pat/norm @a', ':g/pat/norm @a', [38], macro_global),
        Drill(':v/./,/./-j', ':v/./,/./-j', [39], squeeze),
        Drill(':g/^\\s*$/d', ':g/^\\s*$/d :%s/\\s\\+$//', [39], tidy),
    ],
)
