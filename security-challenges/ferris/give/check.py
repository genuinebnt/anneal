#!/usr/bin/env python3
"""Check your tickets for Ferris wheel.

    python3 check.py tickets.txt ./ferris

Put one ticket on each line of tickets.txt, in any order, and your own command for the program after
it. The program is run once per ticket. This file holds only short fingerprints of the endings, so
reading it won't help you. The code at the end is made from the endings you reached.
"""
import hashlib
import re
import subprocess
import sys
from pathlib import Path

ENDINGS = {
@ENDINGS@}


def ending(command, ticket):
    """Where the program stopped, or its error, or None if the ride went well."""
    run = subprocess.run([*command, ticket], capture_output=True, encoding="utf-8", errors="replace", timeout=20)
    if run.returncode == 0:
        return None
    place = re.search(r"panicked at (\S+?:\d+:\d+)", run.stderr)
    return place[1] if place else run.stderr.strip()


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    try:
        tickets = Path(sys.argv[1]).read_text(encoding="utf-8-sig").splitlines()
    except (OSError, UnicodeDecodeError) as problem:
        sys.exit(f"I can't read {sys.argv[1]}: {problem}")
    reached = {}
    for ticket in filter(str.strip, tickets):
        try:
            end = ending(sys.argv[2:], ticket)
        except OSError as problem:
            sys.exit(f"I can't run {sys.argv[2]}: {problem}")
        if end is None:
            note = "a good ride, so it doesn't count"
        elif hashlib.sha256(end.encode()).hexdigest()[:8] not in ENDINGS:
            sys.exit(f"{ticket!r} stopped the program in a way I don't know:\n{end}")
        elif end in reached:
            note = f"the same ending as {reached[end]!r}"
        else:
            reached[end] = ticket
            note = end
        print(f"{ticket!r}: {note}")
    print(f"\nYou have reached {len(reached)} of {len(ENDINGS)} endings.")
    if len(reached) < len(ENDINGS):
        sys.exit(1)
    code = hashlib.sha256("\n".join(sorted(reached)).encode()).hexdigest()[:10].upper()
    print(f"Your code is FERRIS-{code}")


if __name__ == "__main__":
    main()
