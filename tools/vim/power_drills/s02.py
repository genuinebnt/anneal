"""Power Jungle drills for Vim Power section 02 (places you have been)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, far_word, label, snippet, start_at, unique_text


def trips(rng, corpus):
    sn = snippet(rng, corpus, 24, 40)
    a = rng.randrange(len(sn.lines))
    if not sn.lines[a].strip():
        raise Skip
    b, w = far_word(rng, sn.lines, a)
    cur = start_at(rng, sn.lines, a)
    if rng.random() < 0.5:
        par = f'A " // a" <Esc> / "{w}" <CR> A " // b" <Esc> <C-o> A " // c" <Esc>'
        goal = f"Add `// a` at the end of this line and `// b` at the end of the line with `{w}`, then come back and add `// c` here."
    else:
        par = f'/ "{w}" <CR> dd <C-o> dd'
        goal = f"Delete the line with `{w}`, then come back and delete this line too."
    return Rep("Ctrl-o", goal, sn, cur, par, edit=True)


def gd_move(rng, corpus):
    sn = snippet(rng, corpus, 14, 36, langs=["rust"])
    decls = [(li, m.group(2)) for li, l in enumerate(sn.lines) if (m := re.match(r"\s*let (mut )?([a-z_][a-z0-9_]*)\b", l))]
    rng.shuffle(decls)
    for li, name in decls:
        uses = [u for u in range(li + 3, len(sn.lines)) if re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u])]
        first = [u for u in range(len(sn.lines)) if re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u])][0]
        if uses and first == li and len(name) >= 3:
            u = rng.choice(uses)
            col = re.search(rf"(?<![\w]){name}(?![\w])", sn.lines[u]).start() + 1
            want = lambda o, li=li: o["cursor"][0] == li + 1  # noqa: E731
            return Rep("gd", f"To where {code(name)} is declared.", sn, (u + 1, col), "gd", want=want)
    raise Skip


def gi_back(rng, corpus):
    sn = snippet(rng, corpus, 14, 40)
    a = rng.randrange(len(sn.lines))
    if not sn.lines[a].strip():
        raise Skip
    first = rng.choice([" // see", " // TODO", " // note", " // fix"])
    rest = rng.choice([" below", " later", " here", " now"])
    where = rng.choice(["G", "gg", "/", "}"])
    if where == "/":
        b, w = far_word(rng, sn.lines, a)
        move, phrase = f'/ "{w}" <CR>', f"the line with `{w}`"
    else:
        move, phrase = where, {"G": "the last line", "gg": "the first line", "}": "the next blank line"}[where]
    return Rep("gi", f"Add `{first}` at the end of this line, go to {phrase}, then come back and add `{rest}` right after it.",
               sn, start_at(rng, sn.lines, a), f'A "{first}" <Esc> {move} gi "{rest}" <Esc>', edit=True)


def change_marks(rng, corpus):
    sn = snippet(rng, corpus, 26, 40)
    a = rng.randrange(0, 8)
    if not sn.lines[a].strip() or not sn.lines[a + 1].strip():
        raise Skip
    dist = rng.randint(6, min(18, len(sn.lines) - a - 4))
    base = f"yj {dist}j p"
    kind = rng.choice(["first", "last", "norm", "append"])
    cur = start_at(rng, sn.lines, a)
    if kind == "first":
        return Rep("`[", "Copy this line and the next, paste them below, and jump to the first line you pasted.",
                   sn, cur, base + " `[")
    if kind == "last":
        return Rep("']", "Copy this line and the next, paste them below, and jump to the last line you pasted.",
                   sn, cur, base + " ']")
    if kind == "norm":
        return Rep("'[,']", "Copy this line and the next, paste them below, and put `// ` before each pasted line.",
                   sn, cur, base + ''' ":'[,']norm I// " <CR>''', edit=True)
    return Rep("'[,']", "Copy this line and the next, paste them below, and put `;` at the end of each pasted line.",
               sn, cur, base + ''' ":'[,']norm A;" <CR>''', edit=True)


SECTION = dict(
    dir='02-places-you-have-been',
    title='Places you have been',
    summary='Round trips with `Ctrl-o`, `gd`, `gi` and the marks of the text you just changed.',
    drills=[
        Drill('Ctrl-o', 'Ctrl-o', [6], trips),
        Drill('gd', 'gd', [7], gd_move),
        Drill('gi', 'gi', [8], gi_back),
        Drill('`[', "`[ '] :'[,']", [9], change_marks),
    ],
)
