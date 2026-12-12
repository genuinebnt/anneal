"""Power Jungle drills for Vim Power section 14 (forced motions and sections)."""
import dataclasses
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, snippet, start_at, unique_text


def _block_end(lines, i, col):
    """The line where the bracket at (i, col) closes, or None."""
    pair = {"{": "}", "(": ")", "[": "]"}[lines[i][col]]
    depth = 0
    for j in range(i, len(lines)):
        for k in range(col if j == i else 0, len(lines[j])):
            ch = lines[j][k]
            if ch == lines[i][col]:
                depth += 1
            elif ch == pair:
                depth -= 1
                if depth == 0:
                    return j
    return None


def d_vpct(rng, corpus):
    sn = snippet(rng, corpus, 10, 36)
    cands = []
    for i, l in enumerate(sn.lines):
        first = [(k, ch) for k, ch in enumerate(l) if ch in "([{"]
        if first and first[0][1] == "{" and l.rstrip().endswith("{"):
            j = _block_end(sn.lines, i, first[0][0])
            if j is not None and j > i + 1 and j - i < 14:
                cands.append((i, j))
    if not cands:
        raise Skip
    i, j = rng.choice(cands)
    lines = sn.lines[:i] + sn.lines[j + 1:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("dV%", f"Delete the block that opens on this line, every line of it, to its closing brace.", sn, (i + 1, 1), "dV%", edit=True, want=want)


def d_vpara(rng, corpus):
    sn = snippet(rng, corpus, 10, 36)
    cands = []
    for i, l in enumerate(sn.lines):
        if not l.strip() or i == 0 or not sn.lines[i - 1].strip():
            continue
        j = next((k for k in range(i + 1, len(sn.lines)) if not sn.lines[k].strip()), None)
        if j is not None and j - i >= 2:
            cands.append((i, j))
    if not cands:
        raise Skip
    i, j = rng.choice(cands)
    lines = sn.lines[:i] + sn.lines[j + 1:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("dV}", "Delete this line and the rest of the paragraph, with the blank line after it.", sn, (i + 1, 1), "dV}", edit=True, want=want)


def d_vj(rng, corpus):
    sn = snippet(rng, corpus, 8, 28)
    cands = []
    for i in range(len(sn.lines) - 1):
        a, b = sn.lines[i], sn.lines[i + 1]
        for m in re.finditer(r"\b\w", a):
            c = m.start()
            if c > 2 and len(b) > c and b[c - 1] != " " or False:
                pass
            if c >= 4 and len(b) > c + 2 and len(a) > c + 3:
                cands.append((i, c))
    if not cands:
        raise Skip
    i, c = rng.choice(cands)
    a, b = sn.lines[i], sn.lines[i + 1]
    lines = sn.lines[:i] + [a[:c] + b[c:]] + sn.lines[i + 2:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    word = re.match(r"\w+", a[c:]).group()
    return Rep("dvj", f"Delete from {code(word)} on this line down to the same column on the next line (the character there stays), joining the two lines.",
               sn, (i + 1, c + 1), "dvj", edit=True, want=want)


def d_block(rng, corpus):
    sn = snippet(rng, corpus, 8, 28)
    n = rng.randint(2, 4)
    cands = []
    for i in range(len(sn.lines) - n):
        for c in (0, 1, 2, 3):
            if all(len(sn.lines[i + k]) > c + 1 for k in range(n + 1)):
                cands.append((i, c))
    if not cands:
        raise Skip
    i, c = rng.choice(cands)
    lines = list(sn.lines)
    for k in range(n + 1):
        lines[i + k] = lines[i + k][:c] + lines[i + k][c + 1:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("d<C-v>j", f"Delete the single character under the cursor on this line and on the {n} lines below it.", sn, (i + 1, c + 1),
               f"d<C-v>{n}j", edit=True, want=want)


# ----------------------------------------------------------------------------------------- sentences
POOL = [
    "Backups run nightly at three.", "Each run starts in a fresh container.", "The runner has no network and no clock.",
    "Output is cut off at one megabyte.", "A run past its time limit is killed.", "Progress is stored in one database.",
    "Nothing is deleted without a copy.", "Restoring a backup replaces the live data.", "Stop the API before you restore.",
    "Test a restore every quarter.", "Retries are capped at five.", "A failed job is never retried by itself.",
    "The queue is drained on shutdown.", "Logs are kept for a week.", "Every reply carries a request id.",
    "Tokens expire after an hour.", "Rate limits reset each minute.", "Uploads are checked before they are stored.",
    "Old reports are archived monthly.", "The cache is rebuilt on start.", "Settings live in one file.",
    "Changes are applied in order.", "Reads never block writes.", "A crash loses at most one second of work.",
]


def _prose(rng, corpus):
    from corpus import Snippet
    parts = rng.sample(POOL, rng.randint(3, 5))
    line = " ".join(parts)
    sn = Snippet([line], "markdown", "content/vim/README.md:1")
    starts, pos = [], 0
    for p in parts:
        starts.append(pos)
        pos += len(p) + 1
    return sn, 0, parts, starts


def s_next(rng, corpus):
    sn, i, parts, starts = _prose(rng, corpus)
    k = rng.randint(1, min(3, len(parts) - 1))
    want = lambda o: o["cursor"] == [i + 1, starts[k] + 1]  # noqa: E731
    return Rep(")", f"Move to the start of sentence number {k + 1}.", sn, (i + 1, 1), ")" * k, want=want)


def s_das(rng, corpus):
    sn, i, parts, starts = _prose(rng, corpus)
    k = rng.randint(1, max(1, len(parts) - 2))
    cur = (i + 1, starts[k] + 1 + rng.randrange(0, len(parts[k])))
    lines = list(sn.lines)
    lines[i] = " ".join(parts[:k] + parts[k + 1:])
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("das", f"Delete the sentence the cursor is in ({code(parts[k][:24] + '…')}).", sn, cur, "das", edit=True, want=want)


def s_cis(rng, corpus):
    sn, i, parts, starts = _prose(rng, corpus)
    k = rng.randint(0, len(parts) - 2)
    new = rng.choice(["Nothing else changes.", "See the notes.", "This is covered later.", "It is set once."])
    cur = (i + 1, starts[k] + 1 + rng.randrange(0, len(parts[k])))
    lines = list(sn.lines)
    lines[i] = " ".join(parts[:k] + [new] + parts[k + 1:])
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("cis", f"Rewrite the sentence the cursor is in ({code(parts[k][:24] + '…')}) as {code(new)}", sn, cur,
               f'cis "{new}" <Esc>', edit=True, want=want)


# ----------------------------------------------------------------------------------------- brackets
def b_close(rng, corpus):
    sn = snippet(rng, corpus, 8, 28)
    cands = []
    for i, l in enumerate(sn.lines):
        for m in re.finditer(r"\(", l):
            depth, k = 0, m.start()
            for q in range(k, len(l)):
                depth += (l[q] == "(") - (l[q] == ")")
                if depth == 0:
                    break
            else:
                continue
            inner = l[k + 1:q]
            for w in re.finditer(r"\b\w", inner):
                c = k + 1 + w.start()
                if c > k + 1 and "(" not in l[k + 1:c] and ")" not in l[k + 1:c] and q - c >= 3:
                    cands.append((i, c, q))
    if not cands:
        raise Skip
    i, c, q = rng.choice(cands)
    lines = list(sn.lines)
    lines[i] = lines[i][:c] + lines[i][q:]
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("d])", "Delete from here to the closing parenthesis of the call, keeping the parenthesis.", sn, (i + 1, c + 1), "d])", edit=True, want=want)


def b_open(rng, corpus):
    sn = snippet(rng, corpus, 10, 36, langs=["rust", "typescript", "python"])
    cands = []
    for i, l in enumerate(sn.lines):
        if not l.startswith(" ") or not l.strip() or l.strip() in "{}":
            continue
        ind = len(l) - len(l.lstrip())
        j = next((k for k in range(i - 1, -1, -1) if sn.lines[k].rstrip().endswith("{") and len(sn.lines[k]) - len(sn.lines[k].lstrip()) < ind), None)
        if j is not None and i - j < 12:
            cands.append((i, j))
    if not cands:
        raise Skip
    i, j = rng.choice(cands)
    want = lambda o: o["cursor"][0] == j + 1 and sn.lines[j][o["cursor"][1] - 1] == "{"  # noqa: E731
    return Rep("[{", "Jump to the brace that opens the block this line is in.", sn, (i + 1, 1 + len(sn.lines[i]) - len(sn.lines[i].lstrip())), "[{", want=want)


def b_method(rng, corpus):
    sn = snippet(rng, corpus, 14, 40, langs=["rust"])
    fns = [i for i, l in enumerate(sn.lines) if re.match(r"\s+(pub )?(async )?fn .*\{$", l)]
    if len(fns) < 2:
        raise Skip
    a, b = fns[0], fns[1]
    if b - a < 3:
        raise Skip
    fwd = rng.random() < 0.5
    if fwd:
        cur, tgt, par, goal = (a + 2, 1 + len(sn.lines[a + 1]) - len(sn.lines[a + 1].lstrip())), b, "]m", "Jump to the opening brace of the next method."
    else:
        cur, tgt, par, goal = (b + 2 if b + 1 < len(sn.lines) else b + 1, 1), b, "[m", "Jump to the opening brace of the method this line is in."
        if b + 1 >= len(sn.lines) or not sn.lines[b + 1].strip():
            raise Skip
    want = lambda o: o["cursor"][0] == tgt + 1 and sn.lines[tgt][o["cursor"][1] - 1] == "{"  # noqa: E731
    return Rep("]m", goal, sn, cur, par, want=want)


# ----------------------------------------------------------------------------------------- g_ and go
def _trail(rng, sn):
    lines = [l + ("  " if l.strip() and rng.random() < 0.7 else "") for l in sn.lines]
    return dataclasses.replace(sn, lines=lines)


def g_end(rng, corpus):
    for _ in range(30):
        try:
            return g_end1(rng, corpus)
        except Skip:
            pass
    raise Skip


def g_end1(rng, corpus):
    sn = _trail(rng, snippet(rng, corpus, 6, 20))
    cands = [i for i, l in enumerate(sn.lines) if l.endswith("  ") and len(l.rstrip()) > 6 and "=" in l.rstrip()[:-1]]
    if not cands:
        raise Skip
    i = rng.choice(cands)
    l = sn.lines[i]
    k = l.index("=") + 2
    if k >= len(l.rstrip()):
        raise Skip
    new = rng.choice(["0", "true", "none", "42"])
    lines = list(sn.lines)
    lines[i] = l[:k] + new + "  "
    want = lambda o: o["lines"] == lines  # noqa: E731
    return Rep("cg_", f"Replace everything from the cursor to the end of the line's text with {code(new)}, keeping the spaces that end the line.", sn,
               (i + 1, k + 1), f'cg_ "{new}" <Esc>', edit=True, want=want)


def g_move(rng, corpus):
    sn = _trail(rng, snippet(rng, corpus, 6, 20))
    cands = [i for i, l in enumerate(sn.lines) if l.endswith("  ") and len(l.rstrip()) > 6]
    if not cands:
        raise Skip
    i = rng.choice(cands)
    want = lambda o: o["cursor"] == [i + 1, len(sn.lines[i].rstrip())]  # noqa: E731
    return Rep("g_", "Go to the last character of this line that is not a space.", sn, (i + 1, 1), "g_", want=want)


def go_byte(rng, corpus):
    sn = snippet(rng, corpus, 8, 24)
    i = rng.randrange(1, len(sn.lines))
    if not sn.lines[i].strip():
        raise Skip
    cols = [m.start() for m in re.finditer(r"\b\w", sn.lines[i])]
    c = rng.choice(cols)
    n = sum(len(l) + 1 for l in sn.lines[:i]) + c + 1
    want = lambda o: o["cursor"] == [i + 1, c + 1]  # noqa: E731
    return Rep("{n}go", f"The tool reports a problem at byte {n} of the file (the first byte is 1). Put the cursor there.", sn, (1, 1), f"{n}go", want=want)


SECTION = dict(
    dir='14-forced-motions-and-sections',
    title='Forced motions and sections',
    summary='Forced motions, sentences, blocks and methods, and the end of the text and byte offsets.',
    drills=[
        Drill('dV%', 'dV%', [66], d_vpct),
        Drill('dV}', 'dV}', [66], d_vpara),
        Drill('dvj', 'dvj', [66], d_vj),
        Drill('d<C-v>j', 'd Ctrl-v j', [66], d_block),
        Drill(')', '( )', [67], s_next),
        Drill('das', 'das', [67], s_das),
        Drill('cis', 'cis', [67], s_cis),
        Drill('d])', 'd]) [{', [68], b_close),
        Drill('[{', '[{', [68], b_open),
        Drill(']m', '[m ]m', [68], b_method),
        Drill('cg_', 'g_ cg_', [69], g_end),
        Drill('g_', 'g_', [69], g_move),
        Drill('{n}go', '{n}go', [69], go_byte),
    ],
)
