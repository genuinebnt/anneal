"""Rep builders for Vim Basics sections 06-12: search and jumps, Visual mode, Insert mode keys, registers
and macros, the command line, the jump and change lists, windows, buffers and files.

Same contract as tools/vim/drills.py. Commands that are the easy route only beyond a few places (a macro,
`:g`, `:%s`, `:norm`) come with the plain alternative as another variant, so the cheapest one is par and a
rep is kept only when it is the drill's. Section 12 reps run on real files (verify.py's fixtures), and their
pars are worked out here, without routing: window and buffer commands, the cheapest line jump.
"""
import re

from drills import (DEBUG, IDENT, KEYWORDS, SWAP, Alt, Ctx, Leg, Plan, again, and_list, code, idents,
                    in_string, indent_of, is_comment, lines_phrase, occ_steps, par_cost, pick_lines,
                    rename, start_cursor, tok, whole_line, words)

# ---------------------------------------------------------------------------------------------------------
# Helpers

SAFE_PAT = re.compile(r"^[A-Za-z0-9_ (),:;=!&'\"{}+\-|#@%]+$")


def safe(pat: str) -> bool:
    """A pattern that means itself in a magic search and on a `:s` / `:g` line (no `/` `.` `*` `[` ...)."""
    return bool(SAFE_PAT.match(pat)) and "<" not in pat


def word_span(line: str, col: int) -> tuple[int, int]:
    for s, e in words(line):
        if s <= col < e:
            return s, e
    return col, col + 1


def vertical(frm: int, to: int, last: int) -> str:
    """The cheapest way from line frm to line to (0-based) with j k counts, {n}G, gg and G."""
    if frm == to:
        return ""
    n, k = abs(to - frm), "j" if to > frm else "k"
    cands = [f"{to + 1}G"]
    if n <= 4:
        cands.append(" ".join([k] * n))
    if 2 <= n <= 30:
        cands.append(f"{n}{k}")
    if to == 0:
        cands.append("gg")
    if to == last:
        cands.append("G")
    return min(cands, key=lambda p: (par_cost(p), p))


def shift(line: str, by: int) -> str:
    """`>` or `<` on a line with Vim's defaults: shiftwidth 8, tabs for every 8 columns of indent."""
    if not line.strip():
        return line
    ind = len(line) - len(line.lstrip(" "))
    new = max(0, ind + by)
    return "\t" * (new // 8) + " " * (new % 8) + line.lstrip(" ")


def tail(source: str, parts: int = 2) -> str:
    """A short file name for a snippet: the last parts of its path (`buffer/lru_k.rs`)."""
    path = source.rsplit(":", 1)[0]
    return "/".join(path.split("/")[-parts:])


# ---------------------------------------------------------------------------------------------------------
# 06 Search and jumps

def b_search_rename(ctx: Ctx) -> Plan | None:
    """Rename with a search: `/name<CR>` onto the first, `cw`, then `n .` for the rest."""
    sn = ctx.snippet(lo=15, hi=40)
    if not sn:
        return None
    text = "\n".join(sn.lines)
    ids = idents(sn.lines)
    cands = [n for n, occ in ids.items() if 3 <= len(occ) <= 5 and rename(n) and rename(n) not in ids
             and text.count(n) == len(occ) and len(n) >= 3 and occ[0][:2] != (0, 0)
             and occ[-1][0] - occ[0][0] >= 6]
    if not cands:
        return None
    name = ctx.rng.choice(sorted(cands))
    new = rename(name)
    edits = [(li, s, e, new) for li, s, e in ids[name]]
    first = f"cw {tok(new)} <Esc>"
    greedy, expect = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])
    variants = [greedy]
    if ctx.has("/"):
        def lead(k, line, s, e):
            if k == 0:
                return [([s], first)]
            return [([s], again(ctx, first))]
        steps, _ = occ_steps(sn.lines, edits, lead)
        li, s, e = ids[name][0]
        steps[0] = [Alt([], "", legs=[Leg([(0, 0)], f"/ {tok(name)} <CR>"), Leg([(li, s)], first)])]
        variants.insert(0, steps)
    goal = f"Rename {code(name)} to {code(new)}: {len(edits)} places, far apart."
    return Plan("n", goal, sn.lines, (0, 0), expect, variants, sn.source)


def _far_copy(ctx: Ctx, drill: str) -> Plan | None:
    """Copy a word from far away into an empty `()` or `""` at the cursor, and come back."""
    sn = ctx.snippet(lo=15, hi=40)
    if not sn:
        return None
    holes = [(li, m.start() + 1) for li, l in enumerate(sn.lines) for m in re.finditer(r"\w\(\)|\"\"", l)]
    if not holes:
        return None
    hl, hc = ctx.rng.choice(holes)
    far = []
    for li, line in enumerate(sn.lines):
        if abs(li - hl) < 8:
            continue
        for m in IDENT.finditer(line):
            if len(m.group()) >= 5 and m.group() not in KEYWORDS:
                far.append((li, m.start(), m.end(), m.group()))
    if not far:
        return None
    sl, ss, se, w = ctx.rng.choice(far)
    expect = list(sn.lines)
    expect[hl] = expect[hl][:hc] + w + expect[hl][hc:]
    src = [(sl, c) for c in range(ss, se)]
    put = [Alt([(hl, hc)], "P")]
    variants = [[[Alt(src, "yiw")], put],
                [[Alt([], "", legs=[Leg(src, "yiw", jump=True)])], put]]
    inside = "the brackets" if sn.lines[hl][hc] == ")" else "the quotes"
    goal = f"Copy {code(w)} from line {sl + 1} into {inside} at the cursor (line {hl + 1}), and come back to put it."
    return Plan(drill, goal, sn.lines, (hl, hc), expect, variants, sn.source)


def b_back(ctx):
    return _far_copy(ctx, "''")


def b_ctrl_o(ctx):
    return _far_copy(ctx, "Ctrl-o")


# ---------------------------------------------------------------------------------------------------------
# 07 Visual mode

def b_visual_shift(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=5)
    if not sn:
        return None
    runs = [i for i in range(len(sn.lines) - 1) if sn.lines[i].strip() and sn.lines[i + 1].strip()]
    if not runs:
        return None
    a = ctx.rng.choice(runs)
    b = a + 1
    while b + 1 < len(sn.lines) and sn.lines[b + 1].strip() and b - a < 5 and ctx.rng.random() < 0.75:
        b += 1
    block = sn.lines[a:b + 1]
    left = all(l.startswith("    ") for l in block) and ctx.rng.random() < 0.5
    by, key, word = (-8, "<", "Dedent") if left else (8, ">", "Indent")
    expect = sn.lines[:a] + [shift(l, by) for l in block] + sn.lines[b + 1:]
    legs = [Leg(whole_line(a, sn.lines[a]), "V", True), Leg(whole_line(b, sn.lines[b]), key)]
    goal = f"{word} {lines_phrase(list(range(a + 1, b + 2)))} by one level (shiftwidth 8)."
    return Plan("V", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [[[Alt([], "", legs=legs)]]],
                sn.source)


def b_visual_case(ctx: Ctx) -> Plan | None:
    """Change the case of a few words: SQL keywords, or words in prose and comments."""
    sn = ctx.snippet(["sql", "markdown", "rust", "python"])
    if not sn:
        return None
    spans = []
    for li, line in enumerate(sn.lines):
        if sn.lang not in ("sql", "markdown") and not is_comment(line, sn.comment):
            continue
        for m in re.finditer(r"(?<![\w])[A-Za-z]+(?: [A-Za-z]+){1,2}(?![\w])", line):
            if not in_string(line, m.start()) and len(m.group()) >= 7:
                spans.append((li, m.start(), m.end(), m.group()))
    if not spans:
        return None
    li, s, e, text = ctx.rng.choice(spans)
    up = not text.isupper()
    new = text.upper() if up else text.lower()
    if new == text:
        return None
    expect = list(sn.lines)
    expect[li] = expect[li][:s] + new + expect[li][e:]
    legs = [Leg([(li, s)], "v", True), Leg([(li, e - 1)], "U" if up else "u")]
    goal = f"{'Upper' if up else 'Lower'}-case {code(text)} on line {li + 1}."
    return Plan("v", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [[[Alt([], "", legs=legs)]]],
                sn.source)


def _column(ctx: Ctx, lo=3, hi=6, same_indent=True):
    sn = ctx.snippet(lo=5)
    if not sn:
        return None
    n = len(sn.lines)
    starts = []
    for a in range(n):
        b = a
        while b + 1 < n and sn.lines[b + 1].strip() and (not same_indent or indent_of(sn.lines[b + 1]) == indent_of(sn.lines[a])):
            b += 1
        if sn.lines[a].strip() and b - a + 1 >= lo:
            starts.append((a, min(b, a + hi - 1)))
    if not starts:
        return None
    a, b = ctx.rng.choice(starts)
    b = ctx.rng.randint(a + lo - 1, b)
    return sn, a, b


def b_block_insert(ctx: Ctx) -> Plan | None:
    got = _column(ctx)
    if not got:
        return None
    sn, a, b = got
    lead = (sn.comment + " ") if sn.comment else "> "
    ind = len(indent_of(sn.lines[a]))
    expect = [l[:ind] + lead + l[ind:] if a <= i <= b else l for i, l in enumerate(sn.lines)]
    block = [[Alt([], "", legs=[Leg([(a, ind)], "<C-v>", True), Leg([(b, ind)], f"I {tok(lead)} <Esc>")])]]
    first = f"I {tok(lead)} <Esc>"
    chain = [[Alt(whole_line(i, sn.lines[i]), first if i == a else again(ctx, first))] for i in range(a, b + 1)]
    goal = f"Comment out {lines_phrase(list(range(a + 1, b + 2)))}: {code(lead)} at the start of each."
    return Plan("Ctrl-v I", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [block, chain], sn.source)


def b_block_append(ctx: Ctx) -> Plan | None:
    got = _column(ctx, same_indent=False)
    if not got:
        return None
    sn, a, b = got
    text = ctx.rng.choice([",", ";", f" {sn.comment} TODO" if sn.comment else " (TODO)"])
    expect = [l + text if a <= i <= b else l for i, l in enumerate(sn.lines)]
    first = f"A {tok(text)} <Esc>"
    block = [[Alt([], "", legs=[Leg(whole_line(a, sn.lines[a]), "<C-v>", True),
                                Leg(whole_line(b, sn.lines[b]), f"$A {tok(text)} <Esc>")])]]
    chain = [[Alt(whole_line(i, sn.lines[i]), first if i == a else again(ctx, first))] for i in range(a, b + 1)]
    goal = f"Add {code(text.strip())} at the end of {lines_phrase(list(range(a + 1, b + 2)))}."
    return Plan("Ctrl-v $A", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [block, chain], sn.source)


def b_block_delete(ctx: Ctx) -> Plan | None:
    got = _column(ctx)
    if not got:
        return None
    sn, a, b = got
    ind = len(indent_of(sn.lines[a]))
    m = re.match(r"(\S+ )", sn.lines[a][ind:])
    if not m or len(m.group(1)) > 10:
        return None
    pre = m.group(1)
    if not all(l[ind:].startswith(pre) for l in sn.lines[a:b + 1]):
        return None
    expect = [l[:ind] + l[ind + len(pre):] if a <= i <= b else l for i, l in enumerate(sn.lines)]
    block = [[Alt([], "", legs=[Leg([(a, ind)], "<C-v>", True), Leg([(b, ind + len(pre) - 1)], "d")])]]
    variants = [block]
    if re.fullmatch(r"\w+ |[^\w\s]+ ", pre):
        variants.append([[Alt([(i, ind)], "dw" if i == a else again(ctx, "dw"))] for i in range(a, b + 1)])
    goal = f"Delete {code(pre)} from the start of {lines_phrase(list(range(a + 1, b + 2)))}."
    return Plan("Ctrl-v d", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


# ---------------------------------------------------------------------------------------------------------
# 08 Insert mode keys

PRINT = {"rust": ("dbg!(", ");"), "python": ("print(", ")"), "tsx": ("console.log(", ");")}


def _new_line_with(ctx: Ctx, minlen: int):
    sn = ctx.snippet(list(PRINT), lo=6, hi=20)
    if not sn:
        return None
    ids = idents(sn.lines)
    long = [n for n in ids if len(n) >= minlen and n not in KEYWORDS]
    if not long:
        return None
    name = ctx.rng.choice(sorted(long))
    li = ctx.rng.choice([i for i, l in enumerate(sn.lines) if l.strip()])
    pre, post = PRINT[sn.lang]
    expect = sn.lines[:li + 1] + [indent_of(sn.lines[li]) + pre + name + post] + sn.lines[li + 1:]
    return sn, ids, name, li, pre, post, expect


def b_ctrl_r(ctx: Ctx) -> Plan | None:
    got = _new_line_with(ctx, 9)
    if not got:
        return None
    sn, ids, name, li, pre, post, expect = got
    src = [(l, c) for l, s, e in ids[name] for c in range(s, e)]
    line = whole_line(li, sn.lines[li])
    paste = [[Alt(src, "yiw")], [Alt(line, f'o {tok(pre)} <C-r>" {tok(post)} <Esc>')]]
    typed = [[Alt(line, f"o {tok(pre + name + post)} <Esc>")]]
    goal = f"Under line {li + 1}, add {code(pre + name + post)}: copy the name, do not type it."
    return Plan('Ctrl-r "', goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [paste, typed], sn.source)


def b_ctrl_n(ctx: Ctx) -> Plan | None:
    got = _new_line_with(ctx, 8)
    if not got:
        return None
    sn, ids, name, li, pre, post, expect = got
    every = set(ids)
    for k in range(2, len(name) - 3):
        p = name[:k]
        if [n for n in every if n.startswith(p)] == [name]:
            break
    else:
        return None
    line = whole_line(li, sn.lines[li])
    complete = [[Alt(line, f"o {tok(pre + p)} <C-n> {tok(post)} <Esc>")]]
    typed = [[Alt(line, f"o {tok(pre + name + post)} <Esc>")]]
    goal = f"Under line {li + 1}, add {code(pre + name + post)}: type {code(p)} and complete the rest."
    return Plan("Ctrl-n", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [complete, typed], sn.source)


LAST_SWAP = {"true": "false", "false": "true", "None": "self", "Ok": "Err"}


def b_ctrl_w(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["python", "toml", "yaml", "markdown", "sql"], lo=5, hi=25)
    if not sn:
        return None
    by = {}
    for li, line in enumerate(sn.lines):
        m = re.search(r"(?<=[ (=])([A-Za-z_]\w*)$", line)
        if m and len(m.group(1)) >= 3 and not is_comment(line, sn.comment):
            by.setdefault(m.group(1), []).append((li, m.start(1), m.end(1)))
    cands = [w for w in by if LAST_SWAP.get(w) or rename(w)]
    if not cands:
        return None
    w = ctx.rng.choice(sorted(cands))
    new = LAST_SWAP.get(w) or rename(w)
    occ = by[w][:3]
    edits = [(li, s, e, new) for li, s, e in occ]
    first = f"A <C-w> {tok(new)} <Esc>"
    variants = [occ_steps(sn.lines, edits, lambda k, line, s, e: [(list(range(len(line))), first if k == 0 else again(ctx, first))])[0]]
    for cmd in ("cw", "ciw"):
        if cmd == "ciw" and not ctx.has("iw"):
            continue
        f2 = f"{cmd} {tok(new)} <Esc>"
        variants.append(occ_steps(sn.lines, edits, lambda k, line, s, e, f2=f2, cmd=cmd:
                                  [([s] if cmd == "cw" else list(range(s, e)), f2 if k == 0 else again(ctx, f2))])[0])
    expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
    goal = f"The last word of {lines_phrase([li + 1 for li, _, _ in occ])} becomes {code(new)}."
    return Plan("Ctrl-w", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


# ---------------------------------------------------------------------------------------------------------
# 09 Registers and macros

# (pattern a line must match, what it becomes, the macro body, what the goal says)
MACROS = [
    (re.compile(r"^(\s*)([A-Za-z_]\w*),$"), lambda m: f'{m[1]}"{m[2]}",',
     'I "\\"" <Esc> $ i "\\"" <Esc> j', "Quote each name: {a} becomes {b}."),
    (re.compile(r"^(\s*)pub (\w+): ([^,]+),$"), lambda m: f"{m[1]}{m[2]}: Option<{m[3]}>,",
     '^ dw w w i "Option<" <Esc> $ i ">" <Esc> j', "Make each field private and optional: {a} becomes {b}."),
    (re.compile(r"^(\s*)(.*\S)\.unwrap\(\);$"), lambda m: f"{m[1]}{m[2]}?;",
     '$ F. c% "?" <Esc> j', "Return the errors: {a} becomes {b}."),
    (re.compile(r'^(\s*)"(\w+)": (.+),$'), lambda m: f"{m[1]}{m[2]}={m[3]},",
     '^ x f" x r= l x j', "Turn the entries into keyword arguments: {a} becomes {b}."),
]


def b_macro(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(["rust", "python", "tsx"], lo=6, hi=40)
    if not sn:
        return None
    n = len(sn.lines)
    for rx, make, body, say in ctx.rng.sample(MACROS, len(MACROS)):
        runs = []
        for a in range(n):
            b = a
            while b < n and rx.match(sn.lines[b]):
                b += 1
            if b - a >= 4 and (a == 0 or not rx.match(sn.lines[a - 1])):
                runs.append((a, min(b, a + 8)))
        if not runs:
            continue
        a, b = ctx.rng.choice(runs)
        expect = [make(rx.match(l)) if a <= i < b else l for i, l in enumerate(sn.lines)]
        times = b - a - 1
        par = f"qa {body} q " + (f"{times}@a" if times > 1 else "@a")
        steps = [[Alt(whole_line(a, sn.lines[a]), par)]]
        goal = f"Lines {a + 1} to {b}: " + say.format(a=code(sn.lines[a].strip()), b=code(expect[a].strip()))
        return Plan("qa", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [steps], sn.source)
    return None


def b_append_register(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=10, hi=30)
    if not sn:
        return None
    full = [i for i, l in enumerate(sn.lines) if l.strip()]
    if len(full) < 6:
        return None
    y = ctx.rng.choice(full[len(full) // 2:])
    srcs = pick_lines(ctx.rng, [i for i in full if i < y - 1], 3, 3)
    if not srcs or any(b - a < 3 for a, b in zip(srcs, srcs[1:])) or y - srcs[-1] < 5:
        return None
    moved = [sn.lines[i] for i in srcs]
    expect = sn.lines[:y + 1] + moved + sn.lines[y + 1:]
    regs = [[Alt(whole_line(i, sn.lines[i]), '\\"ayy' if k == 0 else '\\"Ayy')] for k, i in enumerate(srcs)]
    regs.append([Alt(whole_line(y, sn.lines[y]), '\\"ap')])
    trips = []
    for k, i in enumerate(srcs):
        trips.append([Alt(whole_line(i, sn.lines[i]), "yy")])
        trips.append([Alt(whole_line(y + k, (sn.lines + moved)[y] if k == 0 else moved[k - 1]), "p")])
    goal = f"Copy lines {and_list([str(i + 1) for i in srcs])} below line {y + 1}, in that order."
    return Plan('"A', goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [regs, trips], sn.source)


def b_replace_line(ctx: Ctx) -> Plan | None:
    """Replace line y with a copy of line x: the yank survives the delete in `"0` (or the delete goes to
    the black hole `"_`)."""
    sn = ctx.snippet(lo=8, hi=30)
    if not sn:
        return None
    full = [i for i, l in enumerate(sn.lines) if l.strip()]
    if len(full) < 4:
        return None
    x, y = ctx.rng.sample(full, 2)
    if abs(x - y) < 3 or sn.lines[x] == sn.lines[y]:
        return None
    expect = list(sn.lines)
    expect[y] = sn.lines[x]
    wx, wy = whole_line(x, sn.lines[x]), whole_line(y, sn.lines[y])
    zero = [[Alt(wx, "yy")], [Alt(wy, 'dd \\"0P')]]
    hole = [[Alt(wx, "yy")], [Alt(wy, '\\"_dd P')]]
    # Without registers: delete first, then copy and put it where the deleted line was.
    yd = y if y < x else y
    after = x - 1 if x > y else x
    order = [[Alt(wy, "dd")], [Alt(whole_line(after, sn.lines[x]), "yy")],
             [Alt(whole_line(y, (sn.lines[:y] + sn.lines[y + 1:] + [""])[y]), "P")]]
    goal = f"Replace line {y + 1} with a copy of line {x + 1}."
    return Plan('"0', goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [zero, hole, order], sn.source)


# ---------------------------------------------------------------------------------------------------------
# 10 The command line

def _whole_renames(ctx: Ctx, lo: int, hi: int, minocc: int):
    sn = ctx.snippet(lo=lo, hi=hi)
    if not sn:
        return None
    text = "\n".join(sn.lines)
    ids = idents(sn.lines)
    cands = [n for n, occ in ids.items() if len(occ) >= minocc and rename(n) and rename(n) not in ids
             and text.count(n) == len(occ) and len(n) >= 3]
    if not cands:
        return None
    name = ctx.rng.choice(sorted(cands))
    return sn, ids, name, rename(name)


def b_subst_all(ctx: Ctx, prefer=":%s") -> Plan | None:
    got = _whole_renames(ctx, 10, 40, 3 if prefer == "Ctrl-r Ctrl-w" else 5)
    if not got:
        return None
    sn, ids, name, new = got
    if prefer == "Ctrl-r Ctrl-w" and len(name) < 8:
        return None
    edits = [(li, s, e, new) for li, s, e in ids[name]]
    expect = occ_steps(sn.lines, edits, lambda *a: [([0], "")])[1]
    cur = start_cursor(ctx.rng, sn.lines)
    typed = [[Alt([cur], f': "%s/{name}/{new}/g" <CR>')]]
    word = [[Alt([(li, c) for li, s, e in ids[name] for c in range(s, e)],
                 f': "%s/" <C-r><C-w> "/{new}/g" <CR>')]]
    first = f"cw {tok(new)} <Esc>"
    chain = occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])[0]
    variants = [word, typed, chain] if prefer == "Ctrl-r Ctrl-w" else [typed, word, chain]
    goal = f"Rename {code(name)} to {code(new)} everywhere ({len(edits)} places)."
    return Plan(prefer, goal, sn.lines, cur, expect, variants, sn.source)


def b_ctrl_r_ctrl_w(ctx):
    return b_subst_all(ctx, "Ctrl-r Ctrl-w")


def b_subst_line(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=6, hi=30)
    if not sn:
        return None
    cands = []
    for li, line in enumerate(sn.lines):
        for c, d in SWAP.items():
            cols = [i for i, ch in enumerate(line) if ch == c]
            if c == "'" and (sn.lang not in ("python", "tsx", "sql", "toml") or len(cols) % 2 or '"' in line):
                continue
            if c == "-" and (line.lstrip().startswith("-") or "->" in line or "--" in line):
                continue
            if len(cols) >= 4:
                cands.append((li, c, d, cols))
    if not cands:
        return None
    li, c, d, cols = ctx.rng.choice(cands)
    expect = list(sn.lines)
    expect[li] = sn.lines[li].replace(c, d)
    variants = [[[Alt(whole_line(li, sn.lines[li]), f': "s/{c}/{d}/g" <CR>')]]]
    edits = [(li, a, a + 1, d) for a in cols]
    if ctx.has("f"):
        def lead(k, line, s, e):
            if k == 0:
                return [(list(range(0, s)), f"f{c} r{d}")] if s > 0 else [([s], f"r{d}")]
            return [([s], again(ctx, f"r{d}"))]
        variants.append(occ_steps(sn.lines, edits, lead)[0])
    goal = f"Turn all {len(cols)} {code(c)} on line {li + 1} into {code(d)}."
    return Plan(":s", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, variants, sn.source)


def b_subst_range(ctx: Ctx) -> Plan | None:
    got = _whole_renames(ctx, 12, 40, 3)
    if not got:
        return None
    sn, ids, name, new = got
    occ = ids[name]
    lines_with = sorted({li for li, _, _ in occ})
    if len(lines_with) < 3:
        return None
    k = ctx.rng.randrange(1, len(lines_with) - 1)
    inside = lines_with[k:] if ctx.rng.random() < 0.5 else lines_with[:k + 1]
    if len(inside) < 2 or len(inside) == len(lines_with):
        return None
    a = inside[0] - ctx.rng.randint(0, 1) if inside[0] > 0 and inside[0] - 1 not in lines_with else inside[0]
    b = inside[-1]
    edits = [(li, s, e, new) for li, s, e in occ if a <= li <= b]
    expect = occ_steps(sn.lines, edits, lambda *x: [([0], "")])[1]
    cur = start_cursor(ctx.rng, sn.lines)
    sub = f"s/{name}/{new}/g"
    variants = [[[Alt([cur], f': "{a + 1},{b + 1}{sub}" <CR>')]],
                [[Alt(whole_line(a, sn.lines[a]), f': ".,+{b - a}{sub}" <CR>')]],
                [[Alt([], "", legs=[Leg(whole_line(a, sn.lines[a]), "V", True),
                                    Leg(whole_line(b, sn.lines[b]), f': "{sub}" <CR>')])]]]
    first = f"cw {tok(new)} <Esc>"
    variants.append(occ_steps(sn.lines, edits, lambda k, line, s, e: [([s], first if k == 0 else again(ctx, first))])[0])
    goal = f"Rename {code(name)} to {code(new)} on {lines_phrase(list(range(a + 1, b + 2)))} only."
    return Plan(":range", goal, sn.lines, cur, expect, variants, sn.source)


def _unique_pattern(text: str, others: list[str]) -> str | None:
    for n in range(3, len(text) + 1):
        for i in range(0, len(text) - n + 1):
            p = text[i:i + n]
            if safe(p) and p.strip() == p and not any(p in o for o in others):
                return p
    return None


def b_global(ctx: Ctx) -> Plan | None:
    if ctx.rng.random() < 0.6:
        sn = ctx.snippet(list(DEBUG), lo=8, hi=30)
        if not sn:
            return None
        dbg = ctx.rng.choice(DEBUG[sn.lang])
        n = len(sn.lines)
        gaps = pick_lines(ctx.rng, list(range(1, n + 1)), 3, 5)
        if not gaps or any(b - a < 2 for a, b in zip(gaps, gaps[1:])):
            return None
        pat = _unique_pattern(dbg, sn.lines)
        if not pat:
            return None
        start, at = [], []
        for i, l in enumerate(sn.lines + [None]):
            if i in gaps:
                ref = sn.lines[i] if i < n and sn.lines[i].strip() else sn.lines[i - 1]
                at.append(len(start))
                start.append(indent_of(ref) + dbg)
            if l is not None:
                start.append(l)
        cur = start_cursor(ctx.rng, start)
        variants = [[[Alt([cur], f': "g/{pat}/d" <CR>')]],
                    [[Alt(whole_line(li - k, start[li]), "dd" if k == 0 else again(ctx, "dd"))] for k, li in enumerate(at)]]
        goal = f"Delete every {code(dbg)} line ({len(at)} of them)."
        return Plan(":g", goal, start, cur, sn.lines, variants, sn.source)
    sn = ctx.snippet(lo=8, hi=25)
    if not sn:
        return None
    by = {}
    for li, l in enumerate(sn.lines):
        for w in set(IDENT.findall(l)):
            by.setdefault(w, set()).add(li)
    cands = [w for w, ls in by.items() if len(ls) >= 2 and len(sn.lines) - len(ls) >= 3 and len(w) >= 3
             and all(w in sn.lines[i] for i in ls) and sum(w in l for l in sn.lines) == len(ls)]
    if not cands:
        return None
    w = ctx.rng.choice(sorted(cands))
    expect = [l for l in sn.lines if w in l]
    cur = start_cursor(ctx.rng, sn.lines)
    goal = f"Keep only the lines with {code(w)}: delete the other {len(sn.lines) - len(expect)}."
    return Plan(":g", goal, sn.lines, cur, expect, [[[Alt([cur], f': "v/{w}/d" <CR>')]]], sn.source)


def b_norm(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=6, hi=30)
    if not sn:
        return None
    text = f" {sn.comment} TODO" if sn.comment else " (TODO)"
    cur = start_cursor(ctx.rng, sn.lines)
    first = f"A {tok(text)} <Esc>"
    if ctx.rng.random() < 0.5:
        n = len(sn.lines)
        runs = [(a, b) for a in range(n) for b in range(a + 3, min(n, a + 9))
                if all(sn.lines[i].strip() for i in range(a, b + 1))]
        if not runs:
            return None
        a, b = ctx.rng.choice(runs)
        chosen = list(range(a, b + 1))
        variants = [[[Alt([cur], f': "{a + 1},{b + 1}norm A{text}" <CR>')]],
                    [[Alt([], "", legs=[Leg(whole_line(a, sn.lines[a]), "V", True),
                                        Leg(whole_line(b, sn.lines[b]), f': "norm A{text}" <CR>')])]]]
        if ctx.has("Ctrl-v $A"):
            variants.append([[Alt([], "", legs=[Leg(whole_line(a, sn.lines[a]), "<C-v>", True),
                                                Leg(whole_line(b, sn.lines[b]), f"$A {tok(text)} <Esc>")])]])
        where = lines_phrase([i + 1 for i in chosen])
    else:
        by = {}
        for li, l in enumerate(sn.lines):
            for w in set(IDENT.findall(l)):
                by.setdefault(w, []).append(li)
        cands = [w for w, ls in by.items() if len(ls) >= 4 and len(w) >= 3 and safe(w)
                 and sum(w in l for l in sn.lines) == len(ls)]
        if not cands:
            return None
        w = ctx.rng.choice(sorted(cands))
        chosen = by[w]
        variants = [[[Alt([cur], f': "g/{w}/norm A{text}" <CR>')]]]
        where = f"every line with {code(w)}"
    variants.append([[Alt(whole_line(i, sn.lines[i]), first if k == 0 else again(ctx, first))]
                     for k, i in enumerate(chosen)])
    expect = [l + text if i in chosen else l for i, l in enumerate(sn.lines)]
    goal = f"Add {code(text.strip())} at the end of {where}."
    return Plan(":norm", goal, sn.lines, cur, expect, variants, sn.source)


def b_move_line(ctx: Ctx) -> Plan | None:
    from drills import _line_move
    plan = _line_move(ctx, ctx.rng.random() < 0.5, ex=True)
    if plan:
        plan.drill = ":m"
    return plan


# ---------------------------------------------------------------------------------------------------------
# 11 Jump and change lists

def b_change_back(ctx: Ctx) -> Plan | None:
    """Edit a line, copy a name from far away, and put it where the edit was."""
    sn = ctx.snippet(lo=15, hi=40)
    if not sn:
        return None
    full = [i for i, l in enumerate(sn.lines) if l.strip() and not is_comment(l, sn.comment)]
    if not full or not sn.comment:
        return None
    x = ctx.rng.choice(full)
    far = [(li, m.start(), m.end(), m.group()) for li, l in enumerate(sn.lines) if abs(li - x) >= 8
           for m in IDENT.finditer(l) if len(m.group()) >= 5 and m.group() not in KEYWORDS]
    if not far:
        return None
    sl, ss, se, w = ctx.rng.choice(far)
    note = f" {sn.comment} see "
    expect = list(sn.lines)
    expect[x] = sn.lines[x] + note + w
    src = [(sl, c) for c in range(ss, se)]
    end = len(sn.lines[x]) + len(note) - 1
    later = [[Alt(whole_line(x, sn.lines[x]), f"A {tok(note)} <Esc>")], [Alt(src, "yiw")], [Alt([(x, end)], "p")]]
    first = [[Alt(src, "yiw")], [Alt(whole_line(x, sn.lines[x]), f'A {tok(note)} <C-r>" <Esc>')]]
    goal = f"End line {x + 1} with {code(note.strip() + ' ' + w)}, the name copied from line {sl + 1}."
    return Plan("g;", goal, sn.lines, start_cursor(ctx.rng, sn.lines), expect, [later, first], sn.source)


# ---------------------------------------------------------------------------------------------------------
# 12 Windows, buffers and files (fixtures; pars worked out here)

def _names(ctx: Ctx, sn, k: int):
    """k other file names and texts, from other snippets, all different from sn's."""
    out, seen = [], {tail(sn.source)}
    for _ in range(k * 6):
        o = ctx.snippet(lo=3, hi=8)
        if not o:
            continue
        name = tail(o.source)
        if name not in seen and "." in name:
            seen.add(name)
            out.append((name, o.text()))
        if len(out) == k:
            return out
    return None


def b_win_split(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=8, hi=20)
    if not sn:
        return None
    cur = start_cursor(ctx.rng, sn.lines)
    keys, layout, win, say = ctx.rng.choice([
        ("<C-w>v", ["row", ["leaf", "leaf"]], 1, "two windows side by side, the cursor in the new left one"),
        ("<C-w>s", ["col", ["leaf", "leaf"]], 1, "two stacked windows, the cursor in the new top one"),
        ("<C-w>v <C-w>l", ["row", ["leaf", "leaf"]], 2, "two windows side by side, the cursor in the right one"),
        ("<C-w>s <C-w>j", ["col", ["leaf", "leaf"]], 2, "two stacked windows, the cursor in the bottom one"),
    ])
    to = ctx.rng.choice([i for i, l in enumerate(sn.lines) if l.strip() and abs(i - cur[0]) >= 2] or [cur[0]])
    move = vertical(cur[0], to, len(sn.lines) - 1)
    col = min(cur[1], max(0, len(sn.lines[to]) - 1))
    par = keys + (" " + move if move else "")
    name = tail(sn.source)
    goal = f"Split, then go to line {to + 1}. Ends: {say}, on line {to + 1}."
    extra = {"file": name, "layout": layout, "end_window": win, "target": [to + 1, col + 1]}
    return Plan("Ctrl-w s", goal, sn.lines, cur, sn.lines, [], sn.source, extra, keep_expect=False, fixed=par)


def b_win_arrange(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=5, hi=20)
    if not sn:
        return None
    cur = start_cursor(ctx.rng, sn.lines)
    name = tail(sn.source)
    windows, par, checks, say = ctx.rng.choice([
        (["vsplit"], "<C-w>o", {"layout": name}, "one window left: close the others with `Ctrl-w o`"),
        (["split", "vsplit"], "<C-w>o", {"layout": name}, "one window left: close the other two"),
        (["split"], "<C-w>c", {"layout": name}, "one window: close this one"),
        (["split", "resize 5"], "<C-w>=", {"equal": True}, "both windows the same height"),
        (["vsplit", "vertical resize 20"], "<C-w>=", {"equal": True}, "both windows the same width"),
        (["split"], "<C-w>T", {"tabs": 2}, "this window moved to a tab of its own"),
        (["split"], "<C-w>L", {"layout": ["row", ["leaf", "leaf"]], "end_window": 2},
         "the windows side by side, this one on the right"),
        (["split"], "<C-w>H", {"layout": ["row", ["leaf", "leaf"]], "end_window": 1},
         "the windows side by side, this one on the left"),
        (["vsplit"], "<C-w>J", {"layout": ["col", ["leaf", "leaf"]], "end_window": 2},
         "the windows stacked, this one at the bottom"),
        (["vsplit"], "<C-w>K", {"layout": ["col", ["leaf", "leaf"]], "end_window": 1},
         "the windows stacked, this one at the top"),
    ])
    extra = {"file": name, "windows": windows, **checks}
    goal = f"Ends: {say}."
    return Plan("Ctrl-w o", goal, sn.lines, cur, sn.lines, [], sn.source, extra, keep_expect=False, fixed=par)


def b_buffer(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=3, hi=12)
    if not sn:
        return None
    others = _names(ctx, sn, 3)
    if not others:
        return None
    me = tail(sn.source)
    names = [me] + [n for n, _ in others]
    target = ctx.rng.choice(others)[0]
    base = target.rsplit("/", 1)[-1]
    part = None
    for n in range(2, len(base) + 1):
        for i in range(0, len(base) - n + 1):
            p = base[i:i + n]
            if re.fullmatch(r"\w+", p) and sum(p in x for x in names) == 1:
                part = p
                break
        if part:
            break
    if not part:
        return None
    extra = {"file": me, "files": dict(others), "end_file": target, "end_alternate": me}
    goal = f"Switch to {code(target)} with `:b` and the shortest part of its name no other buffer has."
    return Plan(":b", goal, sn.lines, start_cursor(ctx.rng, sn.lines), sn.lines, [], sn.source, extra,
                keep_expect=False, fixed=f': "b {part}" <CR>')


def b_alternate(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=4, hi=15)
    if not sn:
        return None
    others = _names(ctx, sn, 1)
    if not others:
        return None
    alt, alt_text = others[0]
    alines = alt_text.removesuffix("\n").split("\n")
    xs = [i for i, l in enumerate(alines) if l.strip()]
    if not xs:
        return None
    x = ctx.rng.choice(xs)
    cur = start_cursor(ctx.rng, sn.lines)
    y = ctx.rng.choice(range(len(sn.lines)))
    there, back = vertical(0, x, len(alines) - 1), vertical(cur[0], y, len(sn.lines) - 1)
    par = " ".join(p for p in ["<C-^>", there, "yy", "<C-^>", back, "p"] if p)
    expect = sn.lines[:y + 1] + [alines[x]] + sn.lines[y + 1:]
    me = tail(sn.source)
    extra = {"file": me, "alternate": alt, "files": {alt: alt_text}, "end_file": me, "end_alternate": alt}
    goal = f"Copy line {x + 1} of the alternate file {code(alt)} below line {y + 1} here, and end back here."
    return Plan("Ctrl-^", goal, sn.lines, cur, expect, [], sn.source, extra, fixed=par)


PATH = re.compile(r"[\w.-]+(?:/[\w.-]+)+\.\w+")


def _gf(ctx: Ctx, split: bool) -> Plan | None:
    sn = ctx.snippet(lo=4, hi=15)
    if not sn or not sn.comment:
        return None
    others = _names(ctx, sn, 1)
    if not others:
        return None
    path, text = others[0]
    if "/" not in path:
        return None
    li = ctx.rng.randrange(len(sn.lines) + 1)
    ind = indent_of(sn.lines[li] if li < len(sn.lines) else sn.lines[-1])
    lines = sn.lines[:li] + [f"{ind}{sn.comment} see {path}"] + sn.lines[li:]
    s = lines[li].index(path)
    me = tail(sn.source)
    cols = [(li, c) for c in range(s, s + len(path))]
    if split:
        extra = {"file": me, "files": {path: text}, "end_file": path, "layout": ["col", [path, me]]}
        say = f"two stacked windows, {code(path)} in the new top one"
    else:
        extra = {"file": me, "files": {path: text}, "end_file": path, "end_alternate": me}
        say = f"the window shows {code(path)}"
    goal = f"Open the file named on line {li + 1}. Ends: {say}."
    return Plan("Ctrl-w f" if split else "gf", goal, lines, start_cursor(ctx.rng, lines), lines,
                [[[Alt(cols, "")]]], sn.source, extra, suffix="<C-w>f" if split else "gf", keep_expect=False)


def b_gf(ctx):
    return _gf(ctx, ctx.rng.random() < 0.4)


def b_edit_near(ctx: Ctx) -> Plan | None:
    sn = ctx.snippet(lo=3, hi=10)
    if not sn:
        return None
    me = tail(sn.source, 3)
    if me.count("/") < 2:
        return None
    head, base = me.rsplit("/", 1)
    stem, ext = base.rsplit(".", 1) if "." in base else (base, "")
    if not ext:
        return None
    if ctx.rng.random() < 0.5:
        new = f"{head}/{ctx.rng.choice(['mod', 'util', 'tests', 'types'])}.{ext}"
        short, word = f"%:h/{new.rsplit('/', 1)[1]}", "next to this file"
    else:
        new = f"{head}/{stem}_test.{ext}"
        short, word = f"%:r_test.{ext}", "beside this one"
    par = min([f': "e {short}" <CR>', f': "e {new}" <CR>'], key=par_cost)
    extra = {"file": me, "end_file": new, "end_alternate": me}
    goal = f"Open the new file {code(new)}, {word}."
    return Plan(":e %:h", goal, sn.lines, start_cursor(ctx.rng, sn.lines), sn.lines, [], sn.source, extra,
                keep_expect=False, fixed=par)
