"""Power Jungle drills for Vim Power section 17 (prose and comments)."""
import re

from power_lib import *  # noqa: F401,F403
from power_lib import Drill, Rep, Skip, code, label, snippet, start_at, unique_text

MARK = {"rust": "// ", "python": "# ", "toml": "# ", "yaml": "# ", "sql": "-- "}
LEAD = re.compile(r"^(\s*)(//(?![/!])|#(?!!))\s?(.*)$")


def _comment_lines(rng, corpus, langs=("rust", "python", "toml", "yaml")):
    sn = snippet(rng, corpus, 8, 40, langs=list(langs))
    found = [i for i, l in enumerate(sn.lines) if (m := LEAD.match(l)) and len(m.group(3)) >= 3 and len(l) <= 74]
    if not found:
        raise Skip
    return sn, rng.choice(found)


def _wrapped_ok(words, lead, new, tw, orig_n):
    return (all(l.startswith(lead) and len(l) <= tw for l in new) and len(new) >= 2
            and [w for l in new for w in l[len(lead):].split()] == words)


def gq_wrap(rng, corpus):
    sn, i = _comment_lines(rng, corpus)
    m = LEAD.match(sn.lines[i])
    tw = rng.choice([30, 36, 40, 50])
    if len(sn.lines[i]) <= tw + 4:
        raise Skip
    lead = sn.lines[i][: sn.lines[i].index(m.group(3))]
    words = m.group(3).split()
    if max(len(w) for w in words) + len(lead) > tw:
        raise Skip

    def want(o):
        new = o["lines"][i: i + len(o["lines"]) - len(sn.lines) + 1]
        rest = o["lines"][:i] + o["lines"][i + len(new):]
        return rest == sn.lines[:i] + sn.lines[i + 1:] and _wrapped_ok(words, lead, new, tw, 1)
    return Rep("gq", f"Rewrap this comment line to {tw} columns.", sn, (i + 1, 1), f': "setl tw={tw}" <CR> gqq', edit=True, want=want)


def gw_wrap(rng, corpus):
    sn, i = _comment_lines(rng, corpus)
    m = LEAD.match(sn.lines[i])
    tw = rng.choice([30, 36, 40])
    words = m.group(3).split()
    if len(sn.lines[i]) <= tw + 4 or len(words) < 6:
        raise Skip
    lead = sn.lines[i][: sn.lines[i].index(m.group(3))]
    if max(len(w) for w in words) + len(lead) > tw:
        raise Skip
    k = rng.randrange(len(words) - 3, len(words))
    w = words[k]
    if not re.fullmatch(r"[a-z]{4,}", w) or words.count(w) != 1:
        raise Skip
    new_w = rng.choice(["cold", "first", "later", "safe", "plain"])
    if new_w in words:
        raise Skip
    col = sn.lines[i].index(m.group(3)) + len(" ".join(words[:k])) + (1 if k else 0) + 1
    want_words = words[:k] + [new_w] + words[k + 1:]

    def want(o):
        new = o["lines"][i: i + len(o["lines"]) - len(sn.lines) + 1]
        return _wrapped_ok(want_words, lead, new, tw, 1)
    goal = f"Rewrap this comment line to {tw} columns, and change {code(w)} to {code(new_w)}."
    return Rep("gw", goal, sn, (i + 1, col), f': "setl tw={tw}" <CR> gwip cw "{new_w}" <Esc>'.replace("gwip", "gww"), edit=True, want=want)


def join_n(rng, corpus):
    sn = snippet(rng, corpus, 10, 36)
    n = rng.randint(3, 5)
    a = rng.randrange(len(sn.lines) - n)
    block = sn.lines[a: a + n]
    if not all(l.strip() for l in block) or any(re.match(r"\s*(//|#|\)|\]|\})", l) for l in block) or any(l.endswith(" ") for l in block):
        raise Skip
    joined = block[0] + "".join(" " + l.strip() for l in block[1:])
    if len(joined) > 150:
        raise Skip
    exp = sn.lines[:a] + [joined] + sn.lines[a + n:]
    return Rep("{n}J", "Join this line and " + (f"the {n - 1} lines below it" if n > 2 else "the next line") + " into one line.", sn, (a + 1, 1), f"{n}J", edit=True,
               want=lambda o: o["lines"] == exp)


def gc_lines(rng, corpus):
    sn = snippet(rng, corpus, 10, 36, langs=list(MARK))
    n = rng.randint(1, 4)
    a = rng.randrange(len(sn.lines) - n)
    block = sn.lines[a: a + n]
    if not all(l.strip() for l in block) or any(LEAD.match(l) or l.lstrip().startswith("--") for l in block):
        raise Skip
    mark = MARK[sn.lang]
    col = min(len(l) - len(l.lstrip(" ")) for l in block)
    exp = sn.lines[:a] + [l[:col] + mark + l[col:] for l in block] + sn.lines[a + n:]
    cmd = "gcc" if n == 1 else f"{n}gcc"
    what = "this line" if n == 1 else ("this line and the next line" if n == 2 else f"this line and the {n - 1} lines below it")
    return Rep("gc", f"Comment out {what}.", sn, (a + 1, 1), f': "setl ft={sn.lang}" <CR> {cmd}', edit=True,
               want=lambda o: o["lines"] == exp)


def dgc(rng, corpus):
    sn = snippet(rng, corpus, 10, 40, langs=["rust", "python"])
    lines = sn.lines
    cm = [bool(LEAD.match(l)) for l in lines]
    blocks, i = [], 0
    while i < len(lines):
        if cm[i]:
            j = i
            while j + 1 < len(lines) and cm[j + 1]:
                j += 1
            blocks.append((i, j))
            i = j + 1
        else:
            i += 1
    if not blocks:
        raise Skip
    a, b = rng.choice(blocks)
    cur = rng.randint(a, b)
    exp = lines[:a] + lines[b + 1:]
    goal = "Delete the block of comment lines this line is in."
    return Rep("dgc", goal, sn, start_at(rng, lines, cur), f': "setl ft={sn.lang}" <CR> dgc', edit=True,
               want=lambda o: o["lines"] == exp)


SECTION = dict(
    dir='17-prose-and-comments',
    title='Prose and comments',
    summary='Rewrap with `gq` and `gw`, join lines with `J`, and comment with `gc`.',
    drills=[
        Drill('gq', 'gqq', [81], gq_wrap),
        Drill('gw', 'gww', [81], gw_wrap),
        Drill('{n}J', '3J', [82], join_n),
        Drill('gc', 'gcc 3gcc', [83], gc_lines),
        Drill('dgc', 'dgc', [84], dgc),
    ],
)
