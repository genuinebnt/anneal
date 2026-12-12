"""Power Jungle drills for Vim Power section 05 (numbers).

Counting reps use real lines for plain integers; the formats (hex, binary, leading zeros, versions, dates) are written
as short files in the shapes they appear in, and the rule each rep follows is computed here and kept only when
Neovim leaves the same text."""
import re

from corpus import Snippet
from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, snippet

NAMES = ["ada", "bob", "cyd", "dee", "eli", "fay", "gus", "hal"]
WORDS = ["install", "build", "test", "lint", "deploy", "review", "tag", "clean"]


def replaced(lines, li, line):
    out = list(lines)
    out[li] = line
    return out


def count_step(rng, corpus):
    sn = snippet(rng, corpus, 6, 24)
    cands = []
    for li, line in enumerate(sn.lines):
        m = re.search(r"\d+", line)
        if not m:
            continue
        a, b = m.span()
        before = line[a - 1] if a else " "
        after = line[b] if b < len(line) else " "
        if before in "-._" or before.isalnum() or after in "._" or after.isalnum() or (b - a > 1 and line[a] == "0"):
            continue
        cands.append((li, line, a, b, int(m.group())))
    if not cands:
        raise Skip
    li, line, a, b, n = rng.choice(cands)
    k = rng.choice([1, 1, 2, 5, 10, 25])
    up = rng.random() < 0.6
    if not up and n < k:
        up = True
    new = n + k if up else n - k
    out = replaced(sn.lines, li, line[:a] + str(new) + line[b:])
    col = rng.choice([1, a + 1, a + 1 + rng.randrange(b - a)])
    if col > a + 1 and col > b:
        col = a + 1
    par = ("" if k == 1 else str(k)) + ("<C-a>" if up else "<C-x>")
    return Rep("{n}Ctrl-a", f"Turn {code(str(n))} into {code(str(new))}.", sn, (li + 1, col), par, edit=True,
               want=lambda o: o["lines"] == out)


def formats(rng, corpus):
    kind = rng.choice(["neg", "hex", "bin", "zeros"])
    name = rng.choice(["LIMIT", "OFFSET", "FLAGS", "MASK", "BASE", "SEQ", "SLOT"])
    k = rng.choice([1, 1, 2, 3, 7])
    if kind == "neg":
        n = -rng.randint(1, 20)
        up = True
        k = rng.randint(max(2, -n), 30)
        lit, new = str(n), str(n + k)
    elif kind == "hex":
        width = rng.choice([2, 4])
        n = rng.randint(0, 16 ** width - 1 - k)
        upper = rng.random() < 0.5
        s = f"{n:0{width}x}"
        s2 = f"{n + k:0{width}x}"
        if not any(c.isalpha() for c in s):
            upper = False
        if upper:
            s, s2 = s.upper(), s2.upper()
        lit, new = "0x" + s, "0x" + s2
        if upper and not any(c.isalpha() for c in s):
            raise Skip
    elif kind == "bin":
        n = rng.randint(0, 200)
        lit, new = f"0b{n:08b}", f"0b{n + k:08b}"
    else:
        width = rng.choice([3, 4])
        n = rng.randint(1, 9 * 10 ** (width - 2))
        lit, new = f"{n:0{width}d}", f"{n + k:0{width}d}"
    shapes = [
        (f"const {name}: isize = {lit};", "rust"),
        (f"{name.lower()} = {lit}", "python"),
        (f"{name.lower()} = {lit}", "toml"),
    ]
    line, lang = rng.choice(shapes)
    pad = rng.sample([f"const A_{i}: u32 = {rng.randint(1, 9)};" for i in range(3)] + ["", "// tuned by hand"], 2)
    lines = [pad[0], line.replace(lit, "§"), pad[1]]
    li = 1
    lines = [l for l in lines]
    text = lines[li].replace("§", lit)
    lines[li] = text
    a = text.index(lit)
    sn = Snippet(lines, lang, "inline")
    out = replaced(lines, li, text.replace(lit, new, 1))
    par = ("" if k == 1 else str(k)) + "<C-a>"
    return Rep("Ctrl-a hex", f"Turn {code(lit)} into {code(new)}.", sn, (li + 1, 1 if rng.random() < 0.5 else a + 1), par, edit=True,
               want=lambda o: o["lines"] == out)


def versions(rng, corpus):
    kind = rng.choice(["minor", "patch", "image", "date", "kebab"])
    ma, mi, pa = rng.randint(0, 3), rng.randint(0, 20), rng.randint(0, 20)
    pkg = rng.choice(["anneal-cli", "kiln", "ledger", "relay", "quill"])
    if kind in ("minor", "patch", "image"):
        v = f"{ma}.{mi}.{pa}"
        if kind == "image":
            shape = [f"services:", "  cache:", f"    image: redis:{v}", "    restart: always"]
            li, col0 = 2, shape[2].index("redis")
        else:
            shape = rng.choice([
                ["[package]", f'name = "{pkg}"', f'version = "{v}"', 'edition = "2024"'],
                ["{", f'  "name": "{pkg}",', f'  "version": "{v}",', '  "private": true'],
            ])
            li = 2
            col0 = 0
        line = shape[li]
        a = line.index(v)
        if kind == "minor":
            new, par, what = f"{ma}.{mi + 1}.{pa}", "f. <C-a>", "minor"
        else:
            new, par, what = f"{ma}.{mi}.{pa + 1}", "2f. <C-a>", "patch"
        if kind == "image":
            new, par, what = f"{ma}.{mi}.{pa + 1}", "2f. <C-a>", "patch"
        out = replaced(shape, li, line.replace(v, new, 1))
        cur = (li + 1, col0 + 1)
        goal = f"Bump the {what} version: {code(v)} becomes {code(new)}."
        return Rep("f.Ctrl-a", goal, Snippet(shape, "toml", "inline"), cur, par, edit=True,
                   want=lambda o: o["lines"] == out)
    if kind == "date":
        y, m, d = 2026, rng.randint(1, 12), rng.randint(1, 27)
        date = f"{y}-{m:02d}-{d:02d}"
        new = f"{y}-{m:02d}-{d + 1:02d}"
        pre = rng.choice(["Last run: ", "released: ", "date = ", "Updated "])
        shape = ["", pre + date, "Notes follow."]
        a = len(pre) + 8
        out = replaced(shape, 1, pre + new)
        cur = (2, a + 1 + rng.randrange(0, 2))
        return Rep("f.Ctrl-a", f"Move {code(date)} one day later.", Snippet(shape, "markdown", "inline"), cur, "viw <C-a>",
                   edit=True, want=lambda o: o["lines"] == out)
    n = rng.randint(1, 9)
    cls = rng.choice(["col", "gap", "mt", "w"])
    line = f'<div class="{cls}-{n}"></div>'
    shape = ["<section>", "  " + line, "</section>"]
    a = shape[1].index(f"{cls}-{n}") + len(cls) + 1
    out = replaced(shape, 1, "  " + line.replace(f"{cls}-{n}", f"{cls}-{n + 1}"))
    return Rep("f.Ctrl-a", f"Use {code(cls + '-' + str(n + 1))} instead of {code(cls + '-' + str(n))}.",
               Snippet(shape, "tsx", "inline"), (2, a + 1), "v <C-a>", edit=True, want=lambda o: o["lines"] == out)


def column(rng, corpus):
    k = rng.randint(3, 5)
    kind = rng.choice(["steps", "ids", "delays", "down"])
    names = rng.sample(NAMES, k)
    if kind == "steps":
        words = rng.sample(WORDS, k)
        shape = ["## Steps", ""] + [f"0. {w.capitalize()} the project" for w in words] + ["", "Then ship it."]
        out = shape[:2] + [f"{i + 1}. {w.capitalize()} the project" for i, w in enumerate(words)] + shape[2 + k:]
        return Rep("g Ctrl-a", f"Number the {k} steps from 1.", Snippet(shape, "markdown", "inline"), (3, 1), "V ip g<C-a>",
                   edit=True, want=lambda o: o["lines"] == out)
    if kind == "ids":
        shape = ["let users = vec!["] + [f'    User {{ id: 0, name: "{n}" }},' for n in names] + ["];", "done();"]
        out = ["let users = vec!["] + [f'    User {{ id: {i + 1}, name: "{n}" }},' for i, n in enumerate(names)] + ["];", "done();"]
        col = shape[1].index("0") + 1
        move = "j j" if k == 3 else f"{k - 1}j"
        return Rep("g Ctrl-a", f"Give the {k} records the ids 1 to {k}.", Snippet(shape, "rust", "inline"), (2, col),
                   f"<C-v> {move} g<C-a>", edit=True, want=lambda o: o["lines"] == out)
    if kind == "delays":
        step = rng.choice([50, 100, 250])
        shape = ["steps:"] + [f"  - name: {n}\n    delay: 0".split("\n")[1] for n in names] + ["done: true"]
        out = ["steps:"] + [f"    delay: {step * (i + 1)}" for i in range(k)] + ["done: true"]
        col = shape[1].index("0") + 1
        move = "j j" if k == 3 else f"{k - 1}j"
        return Rep("g Ctrl-a", f"Space the {k} delays {step} ms apart, the first at {step}.", Snippet(shape, "yaml", "inline"),
                   (2, col), f"<C-v> {move} {step}g<C-a>", edit=True, want=lambda o: o["lines"] == out)
    shape = ["const ROWS: [(u32, &str); %d] = [" % k] + [f'    ({k + 1}, "{n}"),' for n in names] + ["];", "done();"]
    out = [shape[0]] + [f'    ({k - i}, "{n}"),' for i, n in enumerate(names)] + ["];", "done();"]
    col = shape[1].index(str(k + 1)) + 1
    move = "j j" if k == 3 else f"{k - 1}j"
    return Rep("g Ctrl-a", f"Number the rows from {k} down to 1.", Snippet(shape, "rust", "inline"), (2, col),
               f"<C-v> {move} g<C-x>", edit=True, want=lambda o: o["lines"] == out)


SECTION = dict(
    dir='05-numbers',
    title='Numbers',
    summary='Count up and down, negatives, hex and zeros, versions and dates, and numbering a column.',
    drills=[
        Drill('{n}Ctrl-a', '{n}Ctrl-a {n}Ctrl-x', [21], count_step),
        Drill('Ctrl-a hex', 'Ctrl-a on -5 0xff 0b01 007', [22], formats),
        Drill('f.Ctrl-a', 'f. Ctrl-a, dates and dashes', [23], versions),
        Drill('g Ctrl-a', 'g Ctrl-a in Visual', [24], column),
    ],
)
