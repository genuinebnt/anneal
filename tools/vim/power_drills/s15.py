"""Power Jungle drills for Vim Power section 15 (the command-line window)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, start_at, unique_text

WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]{3,11}")


def _words(lines):
    """Words with the lines they occur in (as substrings), words that are one word everywhere only."""
    out = {}
    for line in lines:
        for w in set(WORD.findall(line)):
            out.setdefault(w, [])
    for w in out:
        out[w] = [i for i, l in enumerate(lines) if w in l]
    return out


def q_colon(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    ws = {w: ls for w, ls in _words(sn.lines).items() if 1 <= len(ls) <= 5}
    if len(ws) < 2:
        raise Skip
    w1, w2 = rng.sample(sorted(ws), 2)
    if w1 in w2 or w2 in w1:
        raise Skip
    exp = []
    for l in sn.lines:
        if w1 in l:
            l += " (x)"
        if w2 in l:
            l += " (x)"
        exp.append(l)
    par = f': "g/{w1}/s/$/ (x)/" <CR> q: k f/ l cw "{w2}" <CR>'
    return Rep("q:", f"Add ` (x)` to the end of every line that contains {code(w1)}, then to every line that contains {code(w2)}.",
               sn, start_at(rng, sn.lines), par, edit=True, want=lambda o: o["lines"] == exp)


def q_slash(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    ws = {w: ls for w, ls in _words(sn.lines).items() if len(ls) == 1}
    if len(ws) < 2:
        raise Skip
    w1, w2 = rng.sample(sorted(ws), 2)
    a, b = ws[w1][0], ws[w2][0]
    if a == b or w1 in w2 or w2 in w1:
        raise Skip
    exp = [l for i, l in enumerate(sn.lines) if i not in (a, b)]
    par = f'/ "{w1}" <CR> dd q/ k cw "{w2}" <CR> dd'
    return Rep("q/", f"Search for {code(w1)} and delete that line, then search for {code(w2)} and delete that line too.",
               sn, start_at(rng, sn.lines), par, edit=True, want=lambda o: o["lines"] == exp)


def at_colon(rng, corpus):
    sn = snippet(rng, corpus, 20, 40)
    n = len(sn.lines)
    a = rng.randrange(n - 4)
    gaps = [rng.choice([1, 3, 4, 5, 6, 8]) for _ in range(2)]
    b, c = a + gaps[0], a + gaps[0] + gaps[1]
    if c >= n or not all(unique_text(sn.lines, i) for i in (a, b, c)):
        raise Skip
    if rng.random() < 0.5:
        cmd, fix, what = "s/^/> /", (lambda l: "> " + l), "Put `> ` at the start of"
    else:
        cmd, fix, what = "s/$/ <-/", (lambda l: l + " <-"), "Put ` <-` at the end of"
    exp = [fix(l) if i in (a, b, c) else l for i, l in enumerate(sn.lines)]
    jump = lambda g: "j" if g == 1 else f"{g}j"  # noqa: E731
    par = f': "{cmd}" <CR> {jump(gaps[0])} @: {jump(gaps[1])} @@'
    goal = f"{what} these three lines: {label(sn.lines[a])}, {label(sn.lines[b])} and {label(sn.lines[c])}."
    return Rep("@:", goal, sn, start_at(rng, sn.lines, a), par, edit=True, want=lambda o: o["lines"] == exp)


def ctrl_p(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    n = len(sn.lines)
    li = rng.randrange(n - 3)
    cand = [w for w in set(WORD.findall(sn.lines[li])) if sum(1 for l in sn.lines[li + 1:] if w in l) >= 2]
    if not cand:
        raise Skip
    w = rng.choice(sorted(cand))
    new = f"new_{w}"
    exp = [l.replace(w, new) if i >= li else l for i, l in enumerate(sn.lines)]
    par = f': "s/{w}/{new}/g" <CR> j : <C-p> <C-b> ".,$" <CR>'
    goal = f"Rename {code(w)} to {code(new)} on this line, then on every line below it to the end of the file."
    return Rep("Ctrl-p", goal, sn, (li + 1, 1), par, edit=True, want=lambda o: o["lines"] == exp)


TOKEN = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:[.:-]+[A-Za-z0-9_]+)+")


def ctrl_r_a(rng, corpus):
    sn = snippet(rng, corpus, 14, 36)
    toks = {}
    for i, l in enumerate(sn.lines):
        for m in re.finditer(r"(?<!\S)(\S+)(?!\S)", l):
            if TOKEN.fullmatch(m.group(1)):
                toks.setdefault(m.group(1), []).append((i, m.start() + 1))
    rng.shuffle(items := sorted(toks.items()))
    for tok, places in items:
        lines_with = [i for i, l in enumerate(sn.lines) if tok in l]
        whole = sum(len(re.findall(r"(?<!\S)" + re.escape(tok) + r"(?!\S)", l)) for l in sn.lines)
        loose = sum(l.count(tok) for l in sn.lines)
        anychar = sum(len(re.findall(re.escape(tok).replace(r"\.", "."), l)) for l in sn.lines)
        if len(lines_with) >= 2 and whole == loose == anychar and "/" not in tok and 4 <= len(tok) <= 24:
            i, col = rng.choice(places)
            exp = [l.replace(tok, tok + "_x") for l in sn.lines]
            par = ': "%s/" <C-r><C-a> "/&_x/g" <CR>'
            return Rep("Ctrl-r Ctrl-a", f"Add `_x` to the end of every {code(tok)} in the file.", sn, (i + 1, col), par,
                       edit=True, want=lambda o: o["lines"] == exp)
    raise Skip


SECTION = dict(
    dir='15-the-command-line-window',
    title='The command-line window',
    summary='Edit and repeat commands: `q:` and `q/`, `@:`, recalling the line you type, and the WORD under the cursor.',
    drills=[
        Drill('q:', 'q: k', [71], q_colon),
        Drill('q/', 'q/ k', [71], q_slash),
        Drill('@:', '@: @@', [72], at_colon),
        Drill('Ctrl-p', 'Ctrl-p Ctrl-b', [73], ctrl_p),
        Drill('Ctrl-r Ctrl-a', 'Ctrl-r Ctrl-a', [74], ctrl_r_a),
    ],
)
