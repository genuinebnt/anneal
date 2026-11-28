"""How hard a key sequence is to type, in tenths of a plain keystroke.

Par in the Vim tutor is the route that is easiest to type, not the one with the fewest keys. Every key costs
by reach: letters 1.0, digits 1.3 (the number row), capitals 1.5, the shifted number-row symbols `$ ^ % * #`
1.8, pinky keys `[ ] ' - =` 1.2 and their shifted forms `{ } " _ + |` 1.7, `:` 1.5, `< > ?` 1.6, Ctrl and Alt
chords 1.6, Esc 1.5, Enter 1.2, Space 0.8. Pressing the key you just pressed again costs 0.6: `jj` is a quick
double tap, so `jjj` (2.2) beats `3j` (2.3) but `4j` (2.3) beats `jjjj` (2.8). tools/vim/par_search.lua has the
same table; keep the two in step.

Par balances easy with fast: on top of the reach of each key, every separate command costs 0.3 (the time to
decide on it, after the keystroke-level model's mental step). A run of the same key (`jjj`) is one decision.
So `5b` (2.3 + 0.3) beats `2G 5w` (5.1 + 0.6), and `jj` (1.6 + 0.3) beats `2j` (2.3 + 0.3).
"""
DECIDE = 3
# A route counts as easier than par only when it is at least this much cheaper (half a keystroke): smaller
# differences are noise, and both routes are fine.
MARGIN = 5
import re

NAMED = {"<Esc>": 15, "<CR>": 12, "<Enter>": 12, "<Space>": 8, " ": 8, "<BS>": 14, "<Tab>": 13, "<lt>": 16}


def key_cost(k: str) -> int:
    if k in NAMED:
        return NAMED[k]
    if k.startswith("<") and len(k) > 1:
        return 16  # Ctrl, Alt, Shift chords and other named keys
    if k.islower():
        return 10
    if k.isupper():
        return 15
    if k.isdigit():
        return 13
    if k in "!@#$%^&*()":
        return 18
    if k in "[]'-=\\":
        return 12
    if k == "`":
        return 13
    if k == ";":
        return 10
    if k in ",.":
        return 11
    if k == "/":
        return 12
    if k in '{}"_+|~':
        return 17
    if k == ":":
        return 15
    if k in "<>?":
        return 16
    return 12


def keys_of(notation: str) -> list[str]:
    return re.findall(r"<[^>]+>|.", notation)


def effort10(notation: str) -> int:
    """Effort of a key string in Vim notation (`3w`, `f(`, `<C-d>`, `cw`), in tenths."""
    total, prev = 0, None
    for k in keys_of(notation):
        total += 6 if k == prev else key_cost(k)
        prev = k
    return total


def run_cost10(tokens: list[str]) -> int:
    """Cost of a run of commands (par tokens): their typing effort plus one decision per command, where a
    command repeated straight after itself is the same decision."""
    total, prev = effort10("".join(tokens)), None
    for t in tokens:
        if t != prev:
            total += DECIDE
        prev = t
    return total
