"""Solve Night shift from the file alone: read both tables out of any build and invert them.

    python3 solve.py nightshift

Prints the badge and the walk. The safe changes every run, so safe_number() works it out from the
clock; the walkthrough reads it in a debugger instead.
"""
import sys
from collections import deque


def find_badge(data):
    """The table is the only run of 8 bytes that undoes to lower-case letters, followed by nothing printable."""
    undo = [lambda c: c ^ 0x21, lambda c: c - 7, lambda c: ~c, lambda c: c + 5]
    hits = set()
    for at in range(len(data) - 8):
        text = bytes(undo[i & 3](data[at + i]) & 0xFF for i in range(8))
        if text.isalpha() and text.islower():
            hits.add(text.decode())
    return hits


def find_walks(data):
    """Any 8 bytes that make a map with exactly one 16-step way from corner to corner."""
    hits = set()
    for at in range(len(data) - 8):
        rows = data[at : at + 8]
        if rows[0] & 0x80 or rows[7] & 1 or 0 in rows or len(set(rows)) < 7:
            continue
        queue, walks = deque([(0, 0, "")]), []
        while queue and len(walks) < 2:
            r, c, path = queue.popleft()
            if (r, c) == (7, 7) and len(path) == 16:
                walks.append(path)
            if len(path) + (7 - r) + (7 - c) > 16 or len(path) == 16:
                continue
            for m, dr, dc in (("u", -1, 0), ("d", 1, 0), ("l", 0, -1), ("r", 0, 1)):
                if 0 <= r + dr < 8 and 0 <= c + dc < 8 and not rows[r + dr] >> (7 - c - dc) & 1:
                    queue.append((r + dr, c + dc, path + m))
        if len(walks) == 1:
            hits.add(walks[0])
    return hits


def safe_number(now):
    m = 0xFFFFFFFF
    x = (now ^ 0x0DDBA115) & m
    x ^= x << 13 & m
    x ^= x >> 17
    x ^= x << 5 & m
    return x % 10000000


if __name__ == "__main__":
    data = open(sys.argv[1], "rb").read()
    print("badge", find_badge(data))
    print("walk ", find_walks(data))
