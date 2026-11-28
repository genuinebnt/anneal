"""Per-drill rep builders for generated Vim practice (tools/vim/generate.py).

A drill is one pattern to practise, named the way Vim Basics names its keys (`cw`, `{n}dd`, `ci"`). Its
builder takes a real snippet (tools/vim/corpus.py), decides an edit (rename a variable, comment out lines,
fix typos it puts in), works out the text it should leave, and describes how to do it: steps, each with the
places the command can start from and the command itself. The routes between steps are left open:
generate.lua finds the easiest one with the level's motions. A drill can offer several variants (`dw`
or `daw`, `3dd` or `d2j`); the easiest wins, and the drill's own key wins a near tie.

Move drills (`w`, `f`, `{n}G`) build no steps: generate.py asks for the easiest route to every position and
picks a target whose route uses the drill's key.
"""
import random
import re
from dataclasses import dataclass, field

from corpus import IDENT, big_words, cls, words
from effort import DECIDE, effort10
from verify import par_keys


def tokens(par: str) -> list[str]:
    return re.findall(r'"(?:[^"\\]|\\.)*"|\S+', par)


def par_cost(par: str) -> int:
    """Effort of a whole par in tenths, as effort.py counts it: reach of every key, quick repeats, one
    decision per command (typed text belongs to its command)."""
    notation, _ = par_keys(par)
    total, prev = effort10(notation), None
    for t in tokens(par):
        if t.startswith('"'):
            continue
        if t != prev:
            total += DECIDE
        prev = t
    return total

# ---------------------------------------------------------------------------------------------------------
# Plans


@dataclass
class Leg:
    cols: list[tuple[int, int]]  # (line, col), 0-based: where the route of this leg may end
    par: str                      # what is typed there
    visual: bool = False          # it starts Visual mode: the next leg's route extends the selection
    jump: bool = False            # its route must start with a jump (so `<C-o>` and `''` lead back)


@dataclass
class Alt:
    cols: list[tuple[int, int]]  # (line, col), 0-based: where the command can start
    par: str                      # the command in par notation: `cw "data" <Esc>`, `.`, `dd`
    legs: list[Leg] | None = None  # or several routes and commands in a row (`V` ... `>`)

    def all_legs(self) -> list[Leg]:
        return self.legs if self.legs is not None else [Leg(self.cols, self.par)]


@dataclass
class Plan:
    drill: str
    goal: str
    lines: list[str]
    cursor: tuple[int, int]               # 0-based
    expect: list[str]
    variants: list[list[list[Alt]]]       # variant -> steps -> alternatives
    source: str = ""
    extra: dict = field(default_factory=dict)  # more rep fields: fixtures (file, files, marks, windows,
    #                                            alternate) and checks (end_file, layout, target, ...)
    suffix: str = ""          # typed after the routed steps, not run while routing (`gf`: it opens files)
    keep_expect: bool = True  # write `expect` into the rep (False: the checks in `extra` say it all)
    fixed: str | None = None  # the whole par, worked out without routing (window and buffer commands)


@dataclass
class Ctx:
    rng: random.Random
    corpus: object
    keys: set[str]
    tries: int = 40

    def has(self, *names: str) -> bool:
        return all(n in self.keys for n in names)

    def snippet(self, langs=None, lo=3, hi=15, anywhere=False):
        return self.corpus.snippet(self.rng, langs, lo, hi, anywhere=anywhere)


# ---------------------------------------------------------------------------------------------------------
# Helpers


def code(s: str) -> str:
    return f"`` {s} ``" if "`" in s else f"`{s}`"


def tok(text: str) -> str:
    """Typed text as a par token."""
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def lines_phrase(nums: list[int]) -> str:
    nums = sorted(set(nums))
    if len(nums) == 1:
        return f"line {nums[0]}"
    if len(nums) > 2 and nums[-1] - nums[0] == len(nums) - 1:
        return f"lines {nums[0]} to {nums[-1]}"
    return "lines " + ", ".join(map(str, nums[:-1])) + f" and {nums[-1]}"


def and_list(items: list[str]) -> str:
    return items[0] if len(items) == 1 else ", ".join(items[:-1]) + " and " + items[-1]


def indent_of(line: str) -> str:
    return line[:len(line) - len(line.lstrip())]


def whole_line(li: int, line: str) -> list[tuple[int, int]]:
    return [(li, c) for c in range(max(1, len(line)))]


def is_comment(line: str, leader: str | None) -> bool:
    s = line.strip()
    return bool(leader) and s.startswith(leader) or s.startswith(("/*", "*", "#[", '"""', "<!--"))


def start_cursor(rng: random.Random, lines: list[str]) -> tuple[int, int]:
    if rng.random() < 0.6:
        return (0, 0)
    li = rng.randrange(len(lines))
    line = lines[li]
    nb = [i for i, c in enumerate(line) if c != " "]
    return (li, rng.choice(nb)) if nb else (li, 0)


def occ_steps(lines, edits, alts_fn):
    """Steps for single-line edits made in reading order. `edits` are (line, start, end, new) in the start
    text; alts_fn(k, line_text, start, end) gives [(cols on the line, par)] for the k-th edit, positions in
    the text as it is by then. Returns the steps and the text at the end."""
    cur, delta, steps = list(lines), {}, []
    for k, (li, s, e, new) in enumerate(sorted(edits)):
        d = delta.get(li, 0)
        cs, ce = s + d, e + d
        steps.append([Alt([(li, c) for c in cols], par) for cols, par in alts_fn(k, cur[li], cs, ce)])
        cur[li] = cur[li][:cs] + new + cur[li][ce:]
        delta[li] = d + len(new) - (e - s)
    return steps, cur


def again(ctx: Ctx, first: str) -> str:
    return "." if ctx.has(".") else first


def pick_lines(rng, cands: list[int], lo: int, hi: int, spread: bool = True) -> list[int] | None:
    if len(cands) < lo:
        return None
    n = rng.randint(lo, min(hi, len(cands)))
    return sorted(rng.sample(cands, n))


KEYWORDS = set("""as async await break const continue crate dyn else enum extern false fn for if impl in let
loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while
def class lambda None True False and or not is from import pass raise try except finally with yield elif
global nonlocal assert del print int str bool float list dict set tuple len range null undefined var function
export default new this typeof interface string number boolean void SELECT FROM WHERE INSERT INTO VALUES
CREATE TABLE NOT NULL PRIMARY KEY INTEGER TEXT DEFAULT REFERENCES ON AND OR u8 u16 u32 u64 usize i8 i16 i32
i64 isize f32 f64 char Some Ok Err Vec String Option Result Box""".split())

RENAME = {
    "buf": "data", "buffer": "data", "data": "bytes", "bytes": "data", "len": "size", "size": "len",
    "count": "total", "total": "sum", "sum": "total", "idx": "pos", "index": "pos", "pos": "offset",
    "offset": "pos", "key": "id", "id": "key", "name": "label", "label": "name", "value": "val",
    "val": "value", "result": "out", "res": "out", "out": "result", "node": "entry", "entry": "item",
    "item": "entry", "items": "entries", "entries": "items", "list": "items", "map": "table",
    "table": "map", "page": "frame", "frame": "page", "pages": "frames", "frames": "pages", "tuple": "row",
    "row": "tuple", "rows": "tuples", "tuples": "rows", "txn": "tx", "tx": "txn", "lock": "guard",
    "guard": "lock", "path": "file", "file": "path", "line": "row", "lines": "rows", "text": "body",
    "body": "text", "input": "src", "src": "input", "output": "dst", "dst": "output", "err": "error",
    "error": "err", "msg": "message", "message": "msg", "config": "cfg", "cfg": "config", "ctx": "context",
    "context": "ctx", "state": "status", "status": "state", "left": "lo", "right": "hi", "lo": "low",
    "hi": "high", "start": "begin", "begin": "start", "end": "stop", "head": "first", "tail": "last",
    "first": "head", "last": "tail", "next": "succ", "prev": "pred", "parent": "up", "child": "kid",
    "children": "kids", "root": "top", "graph": "adj", "adj": "graph", "nums": "values",
    "values": "nums", "arr": "nums", "word": "token", "words": "tokens", "token": "word",
    "tokens": "words", "query": "sql", "column": "field", "columns": "fields", "field": "column",
    "fields": "columns", "pool": "cache", "cache": "pool", "manager": "mgr", "mgr": "manager",
    "user": "account", "users": "accounts", "client": "conn", "conn": "client", "request": "req",
    "req": "request", "response": "resp", "resp": "response", "target": "goal", "dist": "cost",
    "cost": "dist", "visited": "seen", "seen": "visited", "queue": "pending", "stack": "pending",
    "heap": "pq", "ans": "best", "best": "ans", "slot": "cell", "cell": "slot", "level": "depth",
    "depth": "level", "width": "cols", "height": "rows", "job": "task", "task": "job", "jobs": "tasks",
    "tasks": "jobs", "event": "msg", "events": "msgs", "record": "rec", "rec": "record", "records": "recs",
    "handle": "handler", "handler": "handle", "count_": "n", "timeout": "deadline", "deadline": "timeout",
    "limit": "cap", "cap": "limit", "capacity": "cap", "max": "upper", "min": "lower", "acc": "total",
    "temp": "tmp", "tmp": "scratch", "old": "prev", "new": "fresh", "flag": "done", "done": "finished",
    "ok": "valid", "valid": "ok", "num": "n", "n": "count", "x": "a", "y": "b", "a": "x", "b": "y",
    "i": "j", "j": "k", "k": "m", "s": "text", "v": "vals", "w": "writer", "r": "reader", "t": "elapsed",
    "f": "func", "p": "ptr", "c": "ch", "ch": "c", "e": "err", "m": "map", "q": "query", "h": "hash",
    "hash": "digest", "digest": "hash", "addr": "address", "address": "addr", "port": "socket", "url": "uri",
    "uri": "url", "host": "server", "server": "host", "schema": "layout", "layout": "schema", "plan": "query",
    "expr": "e", "exprs": "es", "args": "params", "params": "args", "arg": "param", "param": "arg",
    "keys": "ids", "ids": "keys", "rid": "row_id", "tid": "txn_id", "pid": "page_id", "fid": "frame_id",
}


def rename(name: str) -> str | None:
    if name in KEYWORDS or len(name) < 2 or not name.islower() and "_" not in name and not name.isalpha():
        return None
    if name in RENAME:
        return RENAME[name]
    parts = name.split("_")
    if len(parts) > 1:
        for i in range(len(parts) - 1, -1, -1):
            if parts[i] in RENAME and RENAME[parts[i]] and "_" not in RENAME[parts[i]]:
                return "_".join(parts[:i] + [RENAME[parts[i]]] + parts[i + 1:])
    return None


def idents(lines: list[str]) -> dict[str, list[tuple[int, int, int]]]:
    out: dict[str, list[tuple[int, int, int]]] = {}
    for li, line in enumerate(lines):
        for m in IDENT.finditer(line):
            out.setdefault(m.group(), []).append((li, m.start(), m.end()))
    return out


def in_string(line: str, col: int) -> bool:
    before = line[:col]
    return before.count('"') % 2 == 1 or before.count("'") % 2 == 1


# ---------------------------------------------------------------------------------------------------------
# Section 02: small edits

TODO_WORDS = ["TODO", "FIXME", "TODO: test", "NOTE: hot path", "checked"]


def b_append(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet()
    if not sn:
        return None
    cands = [i for i, l in enumerate(sn.lines) if l.strip() and not is_comment(l, sn.comment)]
    chosen = pick_lines(ctx.rng, cands, 2, 4)
    if not chosen:
        return None
    word = ctx.rng.choice(TODO_WORDS)
    suffix = f" {sn.comment} {word}" if sn.comment else f" ({word})"
    if sn.lang == "python":
        suffix = " " + suffix
    expect = [l + suffix if i in chosen else l for i, l in enumerate(sn.lines)]
    first = f"A {tok(suffix)} <Esc>"
    steps = [[Alt(whole_line(li, sn.lines[li]), first if k == 0 else again(ctx, first))]
             for k, li in enumerate(chosen)]
    goal = f"Add {code(suffix.strip())} at the end of {lines_phrase([i + 1 for i in chosen])}" + \
        (", after two spaces." if sn.lang == "python" else ", after a space.")
    return Plan("A", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def b_insert(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet()
    if not sn:
        return None
    lead = (sn.comment + " ") if sn.comment else "> "
    ok = [i for i, l in enumerate(sn.lines) if l.strip() and not is_comment(l, sn.comment)]
    if len(ok) < 2:
        return None
    if ctx.rng.random() < 0.6:
        runs = [i for i in ok if i + 1 in ok]
        if not runs:
            return None
        i = ctx.rng.choice(runs)
        chosen = [i]
        while len(chosen) < 4 and chosen[-1] + 1 in ok and ctx.rng.random() < 0.7:
            chosen.append(chosen[-1] + 1)
        if len(chosen) < 2:
            chosen.append(i + 1)
    else:
        chosen = pick_lines(ctx.rng, ok, 2, 3)
    expect = [indent_of(l) + lead + l.lstrip() if i in chosen else l for i, l in enumerate(sn.lines)]
    first = f"I {tok(lead)} <Esc>"
    steps = [[Alt(whole_line(li, sn.lines[li]), first if k == 0 else again(ctx, first))]
             for k, li in enumerate(chosen)]
    what = "Comment out" if sn.comment else "Quote"
    goal = f"{what} {lines_phrase([i + 1 for i in chosen])}: put {code(lead)} before the text."
    return Plan("I", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def _open(ctx: Ctx, below: bool) -> Plan | None:
    sn = ctx.snippet()
    if not sn:
        return None
    word = ctx.rng.choice(["TODO: test this", "NOTE: checked", "FIXME: handle errors", "reviewed"])
    text = f"{sn.comment} {word}" if sn.comment else word
    cands = [i for i, l in enumerate(sn.lines) if l.strip()]
    chosen = pick_lines(ctx.rng, cands, 2, 3)
    if not chosen or any(b - a < 2 for a, b in zip(chosen, chosen[1:])):
        return None
    expect, steps, shift = [], [], 0
    first = f"{'o' if below else 'O'} {tok(text)} <Esc>"
    for i, l in enumerate(sn.lines):
        if i in chosen and not below:
            expect.append(indent_of(l) + text)
        expect.append(l)
        if i in chosen and below:
            expect.append(indent_of(l) + text)
    for k, li in enumerate(chosen):
        steps.append([Alt(whole_line(li + k, sn.lines[li]), first if k == 0 else again(ctx, first))])
    where = "under" if below else "above"
    goal = f"Add the line {code(text)} {where} {lines_phrase([i + 1 for i in chosen])}, at the same indent."
    return Plan("o" if below else "O", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps],
                sn.source)


def b_o(ctx):
    return _open(ctx, True)


def b_O(ctx):
    return _open(ctx, False)


def _word_typos(ctx: Ctx, make, minlen=4):
    """Put a typo into 2-4 words on different lines. make(word, rng) -> (typo, p) or None, where p is the
    offset in the word of the first changed character."""
    sn = ctx.snippet()
    if not sn:
        return None
    by_line = {}
    for li, line in enumerate(sn.lines):
        for m in IDENT.finditer(line):
            w = m.group()
            if len(w) >= minlen and w.isalpha() and not in_string(line, m.start()):
                by_line.setdefault(li, []).append(m)
    lines_ = pick_lines(ctx.rng, list(by_line), 2, 4)
    if not lines_:
        return None
    start, typos = list(sn.lines), []
    for li in lines_:
        m = ctx.rng.choice(by_line[li])
        made = make(m.group(), ctx.rng)
        if not made:
            return None
        typo, p = made
        start[li] = start[li][:m.start()] + typo + start[li][m.end():]
        typos.append((li, m.start(), p, m.group(), typo))
    return sn, start, typos


def b_x(ctx: Ctx, prefer="x") -> Plan | None:
    def make(w, rng):
        p = rng.randrange(1, len(w) - 1)
        return w[:p + 1] + w[p] + w[p + 1:], p
    got = _word_typos(ctx, make)
    if not got:
        return None
    sn, start, typos = got
    steps = []
    for li, s, p, w, typo in typos:
        a = s + p
        alts = [Alt([(li, a), (li, a + 1)], "x")]
        if ctx.has("X"):
            alts.append(Alt([(li, a + 1), (li, a + 2)], "X"))
        if prefer == "X":
            alts.reverse()
        steps.append(alts)
    goal = "Fix the doubled letters: " + and_list([code(t[4]) for t in typos]) + "."
    return Plan(prefer, goal, start, start_cursor(ctx.rng, start), sn.lines, [steps], sn.source)


def b_X(ctx):
    return b_x(ctx, "X")


QWERTY = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]


def neighbour(c: str, rng) -> str | None:
    low = c.lower()
    for r, row in enumerate(QWERTY):
        i = row.find(low)
        if i >= 0:
            opts = [row[j] for j in (i - 1, i + 1) if 0 <= j < len(row)]
            n = rng.choice(opts)
            return n.upper() if c.isupper() else n
    return None


def b_r(ctx: Ctx) -> Plan | None:
    def make(w, rng):
        p = rng.randrange(1, len(w))
        n = neighbour(w[p], rng)
        if not n or n.lower() == w[p].lower():
            return None
        return w[:p] + n + w[p + 1:], p
    got = _word_typos(ctx, make, 3)
    if not got:
        return None
    sn, start, typos = got
    steps = [[Alt([(li, s + p)], f"r{w[p]}")] for li, s, p, w, typo in typos]
    goal = "Fix the typos: " + and_list([f"{code(t[4])} is {code(t[3])}" for t in typos]) + "."
    return Plan("r", goal, start, start_cursor(ctx.rng, start), sn.lines, [steps], sn.source)


def b_tilde(ctx: Ctx) -> Plan | None:
    def make(w, rng):
        caps = [i for i, c in enumerate(w) if c.isupper()]
        p = rng.choice(caps) if caps and rng.random() < 0.7 else rng.randrange(len(w))
        return w[:p] + w[p].swapcase() + w[p + 1:], p
    got = _word_typos(ctx, make, 3)
    if not got:
        return None
    sn, start, typos = got
    steps = [[Alt([(li, s + p)], "~")] for li, s, p, w, typo in typos]
    goal = "Fix the case: " + and_list([f"{code(t[4])} is {code(t[3])}" for t in typos]) + "."
    return Plan("~", goal, start, start_cursor(ctx.rng, start), sn.lines, [steps], sn.source)


# ---------------------------------------------------------------------------------------------------------
# Section 03: operators

DROP_WORDS = {"rust": ["pub", "mut", "async", "move", "unsafe"], "python": ["async"],
              "tsx": ["export", "async"], "sql": ["UNIQUE"]}


def _drop_word_edits(ctx: Ctx):
    """Edits that delete a keyword and the space after it (`pub `, `mut `), or a doubled word."""
    langs = list(DROP_WORDS) if ctx.rng.random() < 0.6 else None
    sn = ctx.snippet(langs)
    if not sn:
        return None
    if langs and sn.lang in DROP_WORDS:
        found = {}
        for li, line in enumerate(sn.lines):
            for kw in DROP_WORDS[sn.lang]:
                for m in re.finditer(rf"(?<![\w&]){kw} (?=[\w(&])", line):
                    if not in_string(line, m.start()):
                        found.setdefault(kw, []).append((li, m.start()))
        kws = [k for k, v in found.items() if len({li for li, _ in v}) >= 2]
        if not kws:
            return None
        kw = ctx.rng.choice(kws)
        occ = {}
        for li, s in found[kw]:
            occ.setdefault(li, s)
        chosen = pick_lines(ctx.rng, list(occ), 2, 4)
        edits = [(li, occ[li], occ[li] + len(kw) + 1, "") for li in chosen]
        goal = f"Delete {code(kw)} and the space after it on {lines_phrase([li + 1 for li in chosen])}."
        return sn, sn.lines, edits, goal, sn.lines
    by_line = {}
    for li, line in enumerate(sn.lines):
        for m in IDENT.finditer(line):
            if len(m.group()) >= 2 and not in_string(line, m.start()) and line[m.end():m.end() + 1] == " ":
                by_line.setdefault(li, []).append(m)
    chosen = pick_lines(ctx.rng, list(by_line), 2, 3)
    if not chosen:
        return None
    start, edits, shown = list(sn.lines), [], []
    for li in chosen:
        m = ctx.rng.choice(by_line[li])
        w = m.group()
        start[li] = start[li][:m.start()] + w + " " + start[li][m.start():]
        edits.append((li, m.start(), m.start() + len(w) + 1, ""))
        shown.append(code(f"{w} {w}"))
    goal = "Delete the doubled words: " + and_list(shown) + "."
    return sn, start, edits, goal, sn.lines


def b_dw(ctx: Ctx, prefer="dw") -> Plan | None:
    got = _drop_word_edits(ctx)
    if not got:
        return None
    sn, start, edits, goal, expect = got
    variants = []
    for cmd in ([prefer] + [c for c in ("dw", "daw") if c != prefer]):
        if cmd == "daw" and not ctx.has("aw"):
            continue
        def alts(k, line, s, e, cmd=cmd):
            cols = [s] if cmd == "dw" else list(range(s, e - 1))
            return [(cols, cmd if k == 0 else again(ctx, cmd))]
        steps, end = occ_steps(start, edits, alts)
        variants.append(steps)
    return Plan(prefer, goal, start, start_cursor(ctx.rng, start), expect, variants, sn.source)


def b_daw(ctx):
    return b_dw(ctx, "daw")


def b_dnw(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "python", "tsx"])
    if not sn:
        return None
    obj = "this" if sn.lang == "tsx" else "self"
    occ = {}
    for li, line in enumerate(sn.lines):
        for m in re.finditer(rf"(?<![\w.&]){obj}\.(?=[A-Za-z_])", line):
            if not in_string(line, m.start()):
                occ.setdefault(li, m.start())
    chosen = pick_lines(ctx.rng, list(occ), 2, 4)
    if not chosen:
        return None
    edits = [(li, occ[li], occ[li] + len(obj) + 1, "") for li in chosen]
    variants = []
    for cmd in ["d2w"] + (["df."] if ctx.has("f") else []):
        steps, _ = occ_steps(sn.lines, edits, lambda k, line, s, e, cmd=cmd: [([s], cmd if k == 0 else again(ctx, cmd))])
        variants.append(steps)
    expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
    goal = f"Drop {code(obj + '.')} on {lines_phrase([li + 1 for li in chosen])}."
    return Plan("d{n}w", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


DEBUG = {"rust": ['println!("here");', 'dbg!(&self);', 'eprintln!("debug");'],
         "python": ['print("here")', "breakpoint()", 'print("debug")'],
         "tsx": ['console.log("here");', "debugger;"], "sql": ["-- debug"], "toml": ["debug = true"],
         "yaml": ["# debug"]}


def b_dd(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(list(DEBUG))
    if not sn:
        return None
    dbg = ctx.rng.choice(DEBUG[sn.lang])
    n = len(sn.lines)
    gaps = pick_lines(ctx.rng, list(range(1, n + 1)), 2, 3)
    if not gaps or any(b - a < 2 for a, b in zip(gaps, gaps[1:])):
        return None
    start, at = [], []
    for i, l in enumerate(sn.lines + [None]):
        if i in gaps:
            ref = sn.lines[i] if i < n and sn.lines[i].strip() else sn.lines[i - 1]
            at.append(len(start))
            start.append(indent_of(ref) + dbg)
        if l is not None:
            start.append(l)
    steps = [[Alt(whole_line(li - k, start[li]), "dd" if k == 0 else again(ctx, "dd"))] for k, li in enumerate(at)]
    goal = f"Delete the {code(dbg)} lines."
    return Plan("dd", goal, start, start_cursor(ctx.rng, start), sn.lines, [steps], sn.source)


def b_ndd(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet([l for l in DEBUG if l != "sql"] + ["sql"])
    if not sn or not sn.comment:
        return None
    m = ctx.rng.randint(2, 4)
    runs = [i for i in range(len(sn.lines) - m + 1) if all(sn.lines[j].strip() for j in range(i, i + m))]
    if not runs:
        return None
    i = ctx.rng.choice(runs)
    block = sn.lines[i:i + m]
    ind = min(len(indent_of(l)) for l in block)
    commented = [l[:ind] + sn.comment + " " + l[ind:] for l in block]
    start = sn.lines[:i] + commented + sn.lines[i:]
    variants = []
    for cmd in [f"{m}dd"] + ([f"d{m - 1}j" if m > 2 else "dj"] if ctx.has("d", "j") else []):
        variants.append([[Alt(whole_line(i, start[i]), cmd)]])
    goal = f"Delete the commented-out copy on {lines_phrase(list(range(i + 1, i + m + 1)))}."
    return Plan("{n}dd", goal, start, start_cursor(ctx.rng, start), sn.lines, variants, sn.source)


def _renames(ctx: Ctx):
    sn = ctx.snippet()
    if not sn:
        return None
    ids = idents(sn.lines)
    names = []
    for name, occ in ids.items():
        new = rename(name)
        if new and new not in ids and 2 <= len(occ) <= 4:
            names.append(name)
    if not names:
        return None
    name = ctx.rng.choice(sorted(names))
    new = rename(name)
    edits = [(li, s, e, new) for li, s, e in ids[name]]
    return sn, name, new, edits


def b_cw(ctx: Ctx, prefer="cw") -> Plan | None:
    got = _renames(ctx)
    if not got:
        return None
    sn, name, new, edits = got
    variants = []
    for cmd in [prefer] + [c for c in ("cw", "ciw") if c != prefer]:
        if cmd == "ciw" and not ctx.has("iw"):
            continue
        first = f"{cmd} {tok(new)} <Esc>"
        def alts(k, line, s, e, cmd=cmd, first=first):
            return [([s] if cmd == "cw" else list(range(s, e)), first if k == 0 else again(ctx, first))]
        variants.append(occ_steps(sn.lines, edits, alts)[0])
    expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
    goal = f"Rename {code(name)} to {code(new)}."
    return Plan(prefer, goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


def b_ciw(ctx):
    return b_cw(ctx, "ciw")


def b_cnw(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "python", "tsx"])
    if not sn:
        return None
    found = {}
    for li, line in enumerate(sn.lines):
        for m in re.finditer(r"(?<![\w.:])([A-Za-z_]\w*)(\.|::)([A-Za-z_]\w*)(?![\w])", line):
            if not in_string(line, m.start()) and m.group(1) not in ("std",):
                found.setdefault(m.group(), []).append((li, m.start(), m.end(), m.group(3)))
    cands = [k for k, v in found.items() if len(v) <= 3 and rename(v[0][3])]
    if not cands:
        return None
    path = ctx.rng.choice(sorted(cands))
    new = rename(found[path][0][3])
    if any(new == w for l in sn.lines for w in IDENT.findall(l)):
        return None
    edits = [(li, s, e, new) for li, s, e, _ in found[path]]
    first = f"c3w {tok(new)} <Esc>"
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])
    goal = f"Replace {code(path)} with {code(new)}."
    return Plan("c{n}w", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


STUB = {"rust": "todo!();", "python": "pass", "tsx": "return null;", "sql": "SELECT 1;", "toml": "# removed",
        "yaml": "# removed", "markdown": "TBD"}


def b_cc(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet()
    if not sn:
        return None
    stub = STUB[sn.lang]
    cands = [i for i, l in enumerate(sn.lines) if l.strip() and l.strip() not in ("{", "}", "};", ")", "]")
             and not is_comment(l, sn.comment) and l.strip() != stub]
    chosen = pick_lines(ctx.rng, cands, 2, 3)
    if not chosen:
        return None
    expect = [indent_of(l) + stub if i in chosen else l for i, l in enumerate(sn.lines)]
    first = f"cc {tok(stub)} <Esc>"
    steps = [[Alt(whole_line(li, sn.lines[li]), first if k == 0 else again(ctx, first))] for k, li in enumerate(chosen)]
    goal = f"Replace {lines_phrase([i + 1 for i in chosen])} with {code(stub)}, keeping the indent."
    return Plan("cc", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


ASSIGN = {"rust": (re.compile(r"^\s*let (mut )?\w+(: [^=]+)? = (?=\S)"), "todo!();"),
          "python": (re.compile(r"^\s*[\w.]+ = (?=\S)"), "None"),
          "tsx": (re.compile(r"^\s*(const|let) \w+(: [^=]+)? = (?=\S)"), "null;"),
          "toml": (re.compile(r"^[\w.-]+ = (?=\S)"), '"TODO"')}


def b_C(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(list(ASSIGN))
    if not sn:
        return None
    rx, new = ASSIGN[sn.lang]
    occ = {}
    for li, line in enumerate(sn.lines):
        m = rx.match(line)
        if m and line[m.end():] != new and (sn.lang != "rust" or line.endswith(";")):
            occ[li] = m.end()
    chosen = pick_lines(ctx.rng, list(occ), 2, 3)
    if not chosen:
        return None
    edits = [(li, occ[li], len(sn.lines[li]), new) for li in chosen]
    first = f"C {tok(new)} <Esc>"
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])
    goal = f"Make everything after {code('= ')} on {lines_phrase([li + 1 for li in chosen])} read {code(new)}."
    return Plan("C", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def b_D(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "python", "toml", "yaml", "sql", "tsx"])
    if not sn or not sn.comment:
        return None
    lead = re.escape(sn.comment)
    occ = {}
    for li, line in enumerate(sn.lines):
        m = re.search(rf"\S(\s+){lead}", line)
        if m and line.strip() and not in_string(line, m.start(1)) and not is_comment(line, sn.comment):
            occ[li] = m.start(1)
    start = list(sn.lines)
    if len(occ) < 2:
        cands = [i for i, l in enumerate(sn.lines) if l.strip() and not is_comment(l, sn.comment)
                 and len(l) < 60 and i not in occ]
        add = pick_lines(ctx.rng, cands, 2 - len(occ) if len(occ) < 2 else 0, 3)
        if not add:
            return None
        note = ctx.rng.choice(["old", "was 4", "see above", "why?", "temporary"])
        for li in add:
            start[li] = sn.lines[li] + ("  " if sn.lang == "python" else " ") + f"{sn.comment} {note}"
            occ[li] = len(sn.lines[li])
    chosen = sorted(occ) if len(occ) <= 4 else sorted(ctx.rng.sample(sorted(occ), 4))
    edits = [(li, occ[li], len(start[li]), "") for li in chosen]
    steps, expect = occ_steps(start, edits, lambda k, line, s, e: [([s], "D" if k == 0 else again(ctx, "D"))])
    goal = f"Delete the comments at the end of {lines_phrase([li + 1 for li in chosen])}, and the spaces before them."
    return Plan("D", goal, start, start_cursor(ctx.rng, start), expect, [steps], sn.source)


def _line_move(ctx: Ctx, below: bool, ex: bool = False) -> Plan | None:
    sn = ctx.snippet(lo=5)
    if not sn:
        return None
    n = len(sn.lines)
    full = [i for i, l in enumerate(sn.lines) if l.strip()]
    if len(full) < 3:
        return None
    s = ctx.rng.choice(full)
    copy = ctx.rng.random() < 0.5
    if below:
        dests = [d for d in full if d != s and d != s - 1 and (copy or d > s)]
    else:
        dests = [d for d in full if d != s and d != s + 1 and (copy or d < s)]
    if not dests:
        return None
    d = ctx.rng.choice(dests)
    lines = list(sn.lines)
    moved = lines[s]
    if not copy:
        del lines[s]
    d2 = d if copy or d < s else d - 1
    lines.insert(d2 + 1 if below else d2, moved)
    cmd = "p" if below else "P"
    steps = [[Alt(whole_line(s, sn.lines[s]), "yy" if copy else "dd")], [Alt(whole_line(d2, sn.lines[d]), cmd)]]
    variants = [steps]
    if ctx.has(":m"):
        # `:m N` / `:t N` put the line below line N of the text as it is now (0 is the top).
        exc = f': "{"t" if copy else "m"}{d + 1 if below else d}" <CR>'
        variants.insert(0 if ex else 1, [[Alt(whole_line(s, sn.lines[s]), exc)]])
    verb = "Copy" if copy else "Move"
    goal = f"{verb} line {s + 1} {'below' if below else 'above'} line {d + 1}."
    return Plan(cmd, goal, sn.lines, start_cursor(ctx.rng, sn.lines), lines, variants, sn.source)


def b_p(ctx):
    return _line_move(ctx, True)


def b_P(ctx):
    return _line_move(ctx, False)


def b_xp(ctx: Ctx) -> Plan | None:
    def make(w, rng):
        ps = [p for p in range(1, len(w) - 1) if w[p] != w[p + 1]]
        if not ps:
            return None
        p = rng.choice(ps)
        return w[:p] + w[p + 1] + w[p] + w[p + 2:], p
    got = _word_typos(ctx, make)
    if not got:
        return None
    sn, start, typos = got
    steps = [[Alt([(li, s + p)], "x p")] for li, s, p, w, typo in typos]
    goal = "Fix the swapped letters: " + and_list([f"{code(t[4])} is {code(t[3])}" for t in typos]) + "."
    return Plan("xp", goal, start, start_cursor(ctx.rng, start), sn.lines, [steps], sn.source)


# ---------------------------------------------------------------------------------------------------------
# Section 04: find in a line

SWAP = {"_": "-", "-": "_", "'": '"'}


def b_semicolon(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet()
    if not sn:
        return None
    cands = []
    for li, line in enumerate(sn.lines):
        for c in SWAP:
            cols = [i for i, ch in enumerate(line) if ch == c]
            if c == "'" and (sn.lang not in ("python", "tsx", "sql", "toml") or len(cols) % 2 or '"' in line):
                continue
            if c == "-" and (line.lstrip().startswith("-") or "->" in line or " - " in line or "--" in line):
                continue
            if 2 <= len(cols) <= 4:
                cands.append((li, c, cols))
    if not cands:
        return None
    li, c, cols = ctx.rng.choice(cands)
    d = SWAP[c]
    edits = [(li, a, a + 1, d) for a in cols]
    variants = []
    if ctx.has("f"):
        def lead(k, line, s, e):
            if k == 0:
                return [(list(range(0, s)), f"f{c} r{d}")] if s > 0 else [([s], f"r{d}")]
            return [([s], again(ctx, f"r{d}"))]
        variants.append(occ_steps(sn.lines, edits, lead)[0])
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], f"r{d}" if k == 0 else again(ctx, f"r{d}"))])
    variants.append(steps)
    goal = f"Turn each {code(c)} on line {li + 1} into {code(d)}."
    return Plan(";", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


ARGS = re.compile(r"[\w!>](\()([^()\"'`]+)(\))")


def _paren_targets(line: str, op: int, cl: int) -> list[int]:
    """Columns where an `i(` object picks the pair at op..cl: inside it, or before it on the line when no
    other bracket comes first."""
    if "(" in line[:op] or ")" in line[:op]:
        return list(range(op, cl + 1))
    return list(range(0, cl + 1))


def _arg_lines(ctx: Ctx, langs=None):
    sn = ctx.snippet(langs or ["rust", "python", "tsx", "sql"])
    if not sn:
        return None
    occ = {}
    for li, line in enumerate(sn.lines):
        m = ARGS.search(line)
        if m and not in_string(line, m.start(1)) and m.group(2).strip():
            occ[li] = m
    chosen = pick_lines(ctx.rng, list(occ), 2, 3)
    if not chosen:
        return None
    return sn, {li: occ[li] for li in chosen}


def b_dt(ctx: Ctx) -> Plan | None:
    got = _arg_lines(ctx)
    if not got:
        return None
    sn, occ = got
    edits = [(li, m.start(2), m.end(2), "") for li, m in occ.items()]
    variants = []
    variants.append(occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], "dt)" if k == 0 else again(ctx, "dt)"))])[0])
    if ctx.has("i("):
        variants.append(occ_steps(sn.lines, edits, lambda k, line, s, e: [(_paren_targets(line, s - 1, e), "di(" if k == 0 else again(ctx, "di("))])[0])
    expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
    goal = f"Empty the argument lists on {lines_phrase([li + 1 for li in occ])}; keep the brackets."
    return Plan("dt)", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


def b_ci_paren(ctx: Ctx, drop=False) -> Plan | None:
    got = _arg_lines(ctx)
    if not got:
        return None
    sn, occ = got
    if drop:
        edits = [(li, m.start(1), m.end(3), "") for li, m in occ.items()]
        cmd = "da("
        tf = lambda k, line, s, e: [(_paren_targets(line, s, e - 1), cmd if k == 0 else again(ctx, cmd))]
        goal = f"Delete the brackets and what is in them on {lines_phrase([li + 1 for li in occ])}."
    else:
        new = ctx.rng.choice(["", "", "x", "ctx", "&args", "None", "0"])
        edits = [(li, m.start(2), m.end(2), new) for li, m in occ.items()]
        cmd = f"ci( {tok(new)} <Esc>" if new else "di("
        tf = lambda k, line, s, e: [(_paren_targets(line, s - 1, e), cmd if k == 0 else again(ctx, cmd))]
        goal = (f"Pass {code(new)} as the only argument on " if new else "Empty the argument lists on ") + \
            lines_phrase([li + 1 for li in occ]) + ("." if new else "; keep the brackets.")
    steps, expect = occ_steps(sn.lines, edits, tf)
    return Plan("a(" if drop else "i(", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def b_da_paren(ctx):
    return b_ci_paren(ctx, True)


def b_df(ctx: Ctx) -> Plan | None:
    if ctx.rng.random() < 0.5:
        got = _arg_lines(ctx, ["rust", "python", "tsx"])
        if not got:
            return None
        sn, occ = got
        edits = []
        for li, m in occ.items():
            am = re.match(r"(&?\w+), (?=\S)", m.group(2))
            if not am:
                return None
            edits.append((li, m.start(2), m.start(2) + am.end(), ""))
        variants = []
        for cmd in ["df<Space>", "df, x", "d2w"]:
            if cmd == "d2w" and not all(re.fullmatch(r"\w+", sn.lines[li][s:e - 2]) for li, s, e, _ in edits):
                continue
            variants.append(occ_steps(sn.lines, edits, lambda k, line, s, e, cmd=cmd: [([s], cmd if k == 0 else again(ctx, cmd))])[0])
        expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
        goal = f"Drop the first argument and its comma on {lines_phrase([li + 1 for li in occ])}."
        return Plan("df", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)
    sn = ctx.snippet()
    if not sn:
        return None
    ids = idents(sn.lines)
    cands = []
    for name, occ in ids.items():
        parts = name.split("_")
        rest = "_".join(parts[1:])
        if len(parts) >= 2 and all(parts) and len(occ) <= 4 and parts[0] not in ("", "self") \
                and rest not in ids and rest not in KEYWORDS and len(rest) >= 4 and not _method(sn.lines, occ):
            cands.append(name)
    if not cands:
        return None
    name = ctx.rng.choice(sorted(cands))
    pre = name.split("_")[0] + "_"
    edits = [(li, s, s + len(pre), "") for li, s, e in ids[name]]
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], "df_" if k == 0 else again(ctx, "df_"))])
    goal = f"Drop the {code(pre)} prefix: {code(name)} becomes {code(name[len(pre):])}."
    return Plan("df", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def _segments(ctx: Ctx, last_ok=False):
    sn = ctx.snippet()
    if not sn:
        return None
    ids = idents(sn.lines)
    cands = []
    for name, occ in ids.items():
        parts = name.split("_")
        if len(parts) < 2 or not all(parts) or len(occ) > 4 or name in KEYWORDS:
            continue
        for i, p in enumerate(parts[:-1] if not last_ok else parts):
            new = RENAME.get(p)
            if new and "_" not in new:
                newname = "_".join(parts[:i] + [new] + parts[i + 1:])
                if newname not in ids:
                    cands.append((name, i, new))
    if not cands:
        return None
    return sn, ids, ctx.rng.choice(sorted(cands))


def b_ct(ctx: Ctx) -> Plan | None:
    got = _segments(ctx)
    if not got:
        return None
    sn, ids, (name, i, new) = got
    parts = name.split("_")
    off = sum(len(p) + 1 for p in parts[:i])
    edits = [(li, s + off, s + off + len(parts[i]), new) for li, s, e in ids[name]]
    first = f"ct_ {tok(new)} <Esc>"
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])
    newname = "_".join(parts[:i] + [new] + parts[i + 1:])
    goal = f"Change {code(parts[i])} to {code(new)} in {code(name)}: it becomes {code(newname)}."
    return Plan("ct_", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


# Prefixes of standard method names (`as_str`, `into_iter`, `map_or`): not a module to move them into.
STD_PREFIX = {"as", "is", "to", "into", "from", "map", "get", "set", "with", "try", "and", "or", "unwrap",
              "split", "push", "pop", "iter", "for", "new", "len", "sort", "find", "read", "write", "assert",
              "debug", "chunk", "copy", "clone", "next", "last", "first", "take", "skip", "fold", "count"}


def _method(lines, occ) -> bool:
    """Whether any of these occurrences is a method or a path segment (`x.name`, `m::name`)."""
    return any(lines[li][max(0, s - 1):s] in (".", ":") for li, s, e in occ)


def b_cf(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust"])
    if not sn:
        return None
    ids = idents(sn.lines)
    cands = []
    for name, occ in ids.items():
        parts = name.split("_")
        if len(parts) >= 2 and all(parts) and len(occ) <= 4 and name not in KEYWORDS and \
                len(parts[0]) >= 3 and parts[0] not in STD_PREFIX and not _method(sn.lines, occ) and \
                all(sn.lines[li][e:e + 1] == "(" for li, s, e in occ):
            cands.append(name)
    if not cands:
        return None
    name = ctx.rng.choice(sorted(cands))
    pre = name.split("_")[0]
    mod = pre + "::"
    edits = [(li, s, s + len(pre) + 1, mod) for li, s, e in ids[name]]
    first = f"cf_ {tok(mod)} <Esc>"
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])
    goal = f"Call it from a module: {code(name)} becomes {code(mod + name[len(pre) + 1:])}."
    return Plan("cf_", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


# ---------------------------------------------------------------------------------------------------------
# Section 05: text objects


# A WORD that is a path into a value: `self.pool`, `&cfg.name,`, `(io::stdin())`. ciW replaces all of it;
# the new text keeps what wraps the path.
WORD = re.compile(r"([(&*!]*)([A-Za-z_]\w*(?:(?:\.|::)[A-Za-z_]\w*)*(?:\.|::)([A-Za-z_]\w*))(\(\))?([,;)\]]*)")


def b_ciW(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "python", "tsx"])
    if not sn:
        return None
    found = {}
    for li, line in enumerate(sn.lines):
        for s, e in big_words(line):
            w = line[s:e]
            m = WORD.fullmatch(w)
            if m and not in_string(line, s) and rename(m.group(3)) and m.group(1).count("(") == m.group(5).count(")"):
                found.setdefault(w, []).append((li, s, e))
    cands = [w for w, v in found.items() if len(v) <= 3]
    if not cands:
        return None
    w = ctx.rng.choice(sorted(cands))
    m = WORD.fullmatch(w)
    name = rename(m.group(3))
    new = m.group(1) + name + m.group(5)
    if any(name == x for l in sn.lines for x in IDENT.findall(l)):
        return None
    edits = [(li, s, e, new) for li, s, e in found[w]]
    first = f"ciW {tok(new)} <Esc>"
    steps, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [(list(range(s, e)), first if k == 0 else again(ctx, first))])
    goal = f"Replace {code(w)} with {code(new)}."
    return Plan("iW", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def _strings(line: str, q: str):
    """The q-quoted strings of a line as (open, close) columns, or None when the quotes do not pair up."""
    if "\\" in line or line.count(q) % 2 or line.count(q) == 0:
        return None
    cols = [i for i, c in enumerate(line) if c == q]
    return list(zip(cols[::2], cols[1::2]))


def b_quote(ctx: Ctx, quotes='"') -> Plan | None:
    langs = {'"': ["rust", "python", "tsx", "toml", "yaml"], "'": ["python", "sql", "tsx"],
             "`": ["markdown"]}
    q = ctx.rng.choice(quotes)
    sn = ctx.snippet(langs[q])
    if not sn:
        return None
    occ = {}
    for li, line in enumerate(sn.lines):
        other = "'" if q == '"' else '"'
        pairs = _strings(line, q)
        if pairs and (q == "`" or other not in line):
            k = ctx.rng.randrange(len(pairs))
            occ[li] = (k, pairs)
    chosen = pick_lines(ctx.rng, list(occ), 2, 3)
    if not chosen:
        return None
    new = ctx.rng.choice(["", "TODO", "x", "none", "test"])
    edits = []
    for li in chosen:
        k, pairs = occ[li]
        o, c = pairs[k]
        edits.append((li, o + 1, c, new))
    cmd = f"ci{q} {tok(new)} <Esc>" if new else f"di{q}"

    def tf(k, line, s, e):
        pairs = _strings(line, q)
        idx = [p[0] for p in pairs].index(s - 1)
        cols = list(range(s - 1, e + 1)) + (list(range(0, s - 1)) if idx == 0 else [])
        return [(cols, cmd if k == 0 else again(ctx, cmd))]
    steps, expect = occ_steps(sn.lines, edits, tf)
    shown = [code(sn.lines[li][s - 1:e + 1]) for li, s, e, _ in edits]
    goal = (f"Change the text of {and_list(shown)} to {code(new)}." if new else
            f"Empty {and_list(shown)}; keep the quotes.")
    return Plan('i"' if q == '"' else "i'", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def b_squote(ctx):
    return b_quote(ctx, "'`")


def b_block(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "tsx"], lo=5)
    if not sn:
        return None
    blocks = []
    for i, line in enumerate(sn.lines):
        if not line.endswith("{"):
            continue
        depth, j = 0, i
        for j in range(i, len(sn.lines)):
            depth += sn.lines[j].count("{") - sn.lines[j].count("}")
            if depth == 0:
                break
        if depth == 0 and j - i >= 3 and sn.lines[j].strip().startswith("}") and \
                indent_of(sn.lines[j]) == indent_of(line) and "{" not in line[:-1] and "}" not in line:
            blocks.append((i, j))
    if not blocks:
        return None
    i, j = ctx.rng.choice(blocks)
    stub = "todo!()" if sn.lang == "rust" else "return null;"
    ind = indent_of(sn.lines[i + 1])
    expect = sn.lines[:i + 1] + [ind + stub] + sn.lines[j:]
    cols = [(i, len(sn.lines[i]) - 1)]
    depth = 1
    for k in range(i + 1, j):
        l = sn.lines[k]
        if depth == 1 and "{" not in l and "}" not in l:
            cols += whole_line(k, l)
        depth += l.count("{") - l.count("}")
    goal = f"Replace the body of the block that opens on line {i + 1} with {code(stub)}."
    steps = [[Alt(cols, f"ci{{ {tok(stub)} <Esc>")]]
    return Plan("i{", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)


def b_paragraph(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=7)
    if not sn:
        return None
    paras, cur = [], []
    for i, l in enumerate(sn.lines + [""]):
        if l.strip():
            cur.append(i)
        elif cur:
            paras.append(cur)
            cur = []
    if len(paras) < 2:
        return None
    # Delete paragraphs that have a blank line after them, so `dap` takes it too.
    cands = [k for k, p in enumerate(paras) if p[-1] + 1 < len(sn.lines) and not sn.lines[p[-1] + 1].strip()
             and (p[-1] + 2 >= len(sn.lines) or sn.lines[p[-1] + 2].strip())]
    if not cands:
        return None
    if len(cands) > 1 and ctx.rng.random() < 0.8:
        cands = [k for k in cands if k > 0]  # mostly not the block the cursor starts in
    pick = sorted(ctx.rng.sample(cands, min(len(cands), ctx.rng.choice([1, 2]))))
    gone = {i for k in pick for i in paras[k] + [paras[k][-1] + 1]}
    expect = [l for i, l in enumerate(sn.lines) if i not in gone]
    variants = []
    for cmd in ["dap", "ndd"]:
        steps, removed = [], 0
        for n, k in enumerate(pick):
            p = paras[k]
            c = cmd if cmd == "dap" else f"{len(p) + 1}dd"
            cols = [x for i in p for x in whole_line(i - removed, sn.lines[i])]
            if cmd == "ndd":
                cols = whole_line(p[0] - removed, sn.lines[p[0]])
            steps.append([Alt(cols, c if n == 0 or (cmd == "ndd" and len(p) != len(paras[pick[0]])) else again(ctx, c))])
            removed += len(p) + 1
        variants.append(steps)
    shown = [lines_phrase([i + 1 for i in paras[k]]) for k in pick]
    goal = f"Delete the {'block' if len(pick) == 1 else 'blocks'} on {and_list(shown)} and the blank line after {'it' if len(pick) == 1 else 'each'}."
    return Plan("ap", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


TAG = re.compile(r"<([a-zA-Z][\w.]*)(\s[^<>{}]*)?>([^<>{}]+)</\1>")


def b_tag(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["tsx"], lo=4, anywhere=True)
    if not sn:
        return None
    occ = {}
    for li, line in enumerate(sn.lines):
        m = TAG.search(line)
        if m and m.group(3).strip():
            occ[li] = m
    chosen = pick_lines(ctx.rng, list(occ), 1, 3)
    if not chosen:
        return None
    new = ctx.rng.choice(["Save", "Cancel", "Done", "Retry", "Loading", ""])
    edits = [(li, occ[li].start(3), occ[li].end(3), new) for li in chosen]
    cmd = f"cit {tok(new)} <Esc>" if new else "dit"
    spans = {li: (occ[li].start(), occ[li].end()) for li in chosen}

    def tf(k, line, s, e):
        m = TAG.search(line)
        return [(list(range(m.start(), m.end())), cmd if k == 0 else again(ctx, cmd))]
    steps, expect = occ_steps(sn.lines, edits, tf)
    where = lines_phrase([li + 1 for li in chosen])
    goal = (f"Change the text inside the tags on {where} to {code(new)}." if new else
            f"Empty the tags on {where}; keep the tags.")
    return Plan("it", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)
