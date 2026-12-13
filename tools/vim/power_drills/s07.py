"""Power Jungle drills for Vim Power section 07 (substitute with expressions)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, snippet

tok = G.D.tok  # typed text as a par token
WORD = re.compile(r"(?<!\w)[A-Za-z_]\w{2,}(?!\w)")
NUM = re.compile(r"(?<!\w)\d+(?!\w)")
STOP = set("""let mut fn pub use self Self for in if else return match impl struct enum const def class import from None True
False var async await true false null new type this with not and the str int bool usize u8 u32 u64 i32 i64 f64 Vec Some Ok
Err Option Result String""".split())
NEW_NAMES = ["value", "item", "entry", "node", "slot", "chunk", "total", "state", "cursor", "handle", "token", "batch",
             "frame", "span", "cell", "block"]


def same(lines):
    return lambda o: o["lines"] == lines


def sub_lines(lines, fn):
    return [fn(l) for l in lines]


def has_float(text):
    return re.search(r"\d\.\d|\.\d", text) is not None


def scatter(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    lines = sn.lines
    places = {}
    for li, l in enumerate(lines):
        for w in set(WORD.findall(l)):
            if w not in STOP and len(w) >= 4 and l.count(w) == 1:
                places.setdefault(w, []).append(li)
    cands = []
    for w, ls in places.items():
        total = sum(1 for l in lines if w in l)
        if total < len(ls):
            continue
        for d in (2, 3, 4):
            for l0 in ls:
                if l0 + 2 * d in ls and l0 + d in ls and total > 3:
                    cands.append((w, d, l0))
    if not cands:
        raise Skip
    w, d, l0 = rng.choice(cands)
    new = rng.choice([n for n in NEW_NAMES if not any(n in l for l in lines)] or [None])
    if new is None:
        raise Skip
    pick = {l0, l0 + d, l0 + 2 * d}
    want_lines = [l.replace(w, new, 1) if i in pick else l for i, l in enumerate(lines)]
    jump = "j j" if d == 2 else f"{d}j"
    par = f': {tok(f"s/{w}/{new}/")} <CR> {jump} & {jump} &'
    goal = f"Rename `{w}` to `{new}` on this line, {d} lines below it and {2 * d} lines below it; the other `{w}` stay."
    return Rep("&", goal, sn, (l0 + 1, 1), par, edit=True, want=same(want_lines))


SEPS = [("_", "-"), ("-", "_"), (":", ";"), (",", ";"), ("=", ":"), (";", ","), ("_", "."), ("/", "|")]


def first_k(rng, corpus):
    sn = snippet(rng, corpus, 16, 36)
    lines = sn.lines
    opts = list(SEPS)
    rng.shuffle(opts)
    for c, r in opts:
        for k in (2, 3):
            more = sum(1 for l in lines if l.count(c) > k)
            enough = sum(1 for l in lines if l.count(c) >= k)
            if more >= 2 and enough >= 3 and not any(r in l for l in lines):
                want_lines = [l.replace(c, r, k) for l in lines]
                par = f': {tok(f"%s/{c}/{r}/")} <CR>' + " g&" * (k - 1)
                word = {2: "two", 3: "three"}[k]
                return Rep("g&", f"In every line, replace the first {word} `{c}` with `{r}`; later ones stay.", sn, (1, 1),
                           par, edit=True, want=same(want_lines))
    raise Skip


def expr_value(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    text = "\n".join(lines)
    kind = rng.choice(["number", "bump", "const"])
    if kind == "number":
        want_lines = [f"{i}. {l}" for i, l in enumerate(lines, 1)]
        return Rep("\\=", "Put the line number and a dot in front of every line: `1. `, `2. `, and so on.", sn, (1, 1),
                   ": " + tok("%s/^/\\=line('.') . '. '/") + " <CR>", edit=True, want=same(want_lines))
    if kind == "bump":
        if len(NUM.findall(text)) < 2 or has_float(text):
            raise Skip
        want_lines = [NUM.sub(lambda m: str(int(m.group()) + 1), l) for l in lines]
        return Rep("\\=", "Add one to every number in the snippet.", sn, (1, 1),
                   ": " + tok("%s/\\<\\d\\+\\>/\\=submatch(0) + 1/g") + " <CR>", edit=True, want=same(want_lines))
    kws = [k for k in ("let", "const", "fn", "def", "struct", "enum", "class", "static")
           if len(re.findall(rf"(?<!\w){k} \w+", text)) >= 2]
    if not kws:
        raise Skip
    kw = rng.choice(kws)
    want_lines = [re.sub(rf"((?<!\w){kw} )(\w+)", lambda m: m.group(1) + m.group(2).upper(), l) for l in lines]
    return Rep("\\=", f"Upper-case the word that follows every `{kw}`.", sn, (1, 1),
               ": " + tok(f"%s/\\<{kw} \\zs\\w\\+/\\=toupper(submatch(0))/g") + " <CR>", edit=True, want=same(want_lines))


def pad(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    text = "\n".join(lines)
    nums = NUM.findall(text)
    if len(nums) < 2 or has_float(text):
        raise Skip
    kind = rng.choice(["two", "three", "euros"])
    if kind == "two":
        single = [n for n in nums if len(n) == 1]
        if len(single) < 2:
            raise Skip
        want_lines = [re.sub(r"(?<!\w)\d(?!\w)", lambda m: f"{int(m.group()):02d}", l) for l in lines]
        return Rep("printf()", "Pad every single-digit number to two digits.", sn, (1, 1),
                   ": " + tok("%s/\\<\\d\\>/\\=printf('%02d', submatch(0))/g") + " <CR>", edit=True, want=same(want_lines))
    if kind == "three":
        if max(len(n) for n in nums) > 3:
            raise Skip
        want_lines = [NUM.sub(lambda m: f"{int(m.group()):03d}", l) for l in lines]
        return Rep("printf()", "Pad every number to at least three digits with zeros.", sn, (1, 1),
                   ": " + tok("%s/\\<\\d\\+\\>/\\=printf('%03d', submatch(0))/g") + " <CR>", edit=True, want=same(want_lines))
    if max(len(n) for n in nums) > 6:
        raise Skip
    want_lines = [NUM.sub(lambda m: f"{int(m.group()) * 0.01:.2f}", l) for l in lines]
    return Rep("printf()", "Divide every number by 100 and write it with two decimals.", sn, (1, 1),
               ": " + tok("%s/\\<\\d\\+\\>/\\=printf('%.2f', submatch(0) * 0.01)/g") + " <CR>", edit=True, want=same(want_lines))


def counter(rng, corpus):
    sn = snippet(rng, corpus, 16, 36)
    lines = sn.lines
    counts = {}
    for l in lines:
        for m in re.finditer(r"(?<!\w)[A-Za-z_]\w{2,}(?!\w)", l):
            counts[m.group()] = counts.get(m.group(), 0) + 1
    cands = [w for w, n in counts.items() if 3 <= n <= 8 and w not in STOP and "'" not in w]
    if not cands:
        raise Skip
    w = rng.choice(cands)
    n = [0]

    def bump(m):
        n[0] += 1
        return f"{w}{n[0]}"

    want_lines = [re.sub(rf"(?<!\w){w}(?!\w)", bump, l) for l in lines]
    return Rep(":let i=0", f"Number every `{w}`: the first becomes `{w}1`, the next `{w}2`, and so on.", sn, (1, 1),
               ": " + tok(f"let i=0 | %s/\\<{w}\\>/\\='{w}' . execute('let i+=1') . i/g") + " <CR>", edit=True, want=same(want_lines))


def case_swap(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    text = "\n".join(lines)
    if rng.random() < 0.5:
        if len(re.findall(r"_\w", text)) < 3:
            raise Skip
        want_lines = [re.sub(r"_(\w)", lambda m: m.group(1).upper(), l) for l in lines]
        return Rep("\\u", "Turn the snake_case names into camelCase: drop each underscore and capitalise the letter after it.",
                   sn, (1, 1), ": " + tok("%s/_\\(\\w\\)/\\u\\1/g") + " <CR>", edit=True, want=same(want_lines))
    if len(re.findall(r"[a-z][A-Z]", text)) < 2:
        raise Skip
    want_lines = [re.sub(r"([a-z])([A-Z])", lambda m: m.group(1) + "_" + m.group(2).lower(), l) for l in lines]
    return Rep("\\u", "Turn the camelCase names into snake_case: an underscore and a lower-case letter between the words.",
               sn, (1, 1), ": " + tok("%s/\\(\\l\\)\\(\\u\\)/\\1_\\l\\2/g") + " <CR>", edit=True, want=same(want_lines))


def groups(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    lines = sn.lines
    text = "\n".join(lines)
    if rng.random() < 0.5:
        if len(NUM.findall(text)) < 2:
            raise Skip
        want_lines = [NUM.sub(lambda m: f"[{m.group()}]", l) for l in lines]
        return Rep("\\1", "Put every number in square brackets.", sn, (1, 1),
                   ": " + tok("%s/\\<\\d\\+\\>/[&]/g") + " <CR>", edit=True, want=same(want_lines))
    pat = re.compile(r"\((\w+), (\w+)\)")
    if len(pat.findall(text)) < 2:
        raise Skip
    want_lines = [pat.sub(lambda m: f"({m.group(2)}, {m.group(1)})", l) for l in lines]
    return Rep("\\1", "Swap the two arguments of every call that has exactly two plain names, like `(a, b)`.", sn, (1, 1),
               ": " + tok("%s/(\\(\\w\\+\\), \\(\\w\\+\\))/(\\2, \\1)/g") + " <CR>", edit=True, want=same(want_lines))


SECTION = dict(
    dir='07-substitute-with-expressions',
    title='Substitute with expressions',
    summary='Repeat a substitute on the right lines, compute the replacement with Vim expressions, and change case and groups.',
    drills=[
        Drill('&', '& g&', [31], scatter),
        Drill('g&', 'g& again', [31], first_k),
        Drill('\\=', '\\=line(".") \\=submatch(0)', [32], expr_value),
        Drill('printf()', "printf('%03d')", [33], pad),
        Drill(':let i=0', ':let i=0 | %s/x/\\=…/', [33], counter),
        Drill('\\u', '\\u \\l in the replacement', [34], case_swap),
        Drill('\\1', '& and \\1', [34], groups),
    ],
)
