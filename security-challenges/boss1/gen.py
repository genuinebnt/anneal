"""Work out the constant tables for nightshift.c and check that it has one answer."""
from collections import deque

BADGE = "owlnight"
CODE = "NIGHT-OWL-CLOCKS-OUT"

# 0 is floor, 1 is a wall. Start top left, leave bottom right.
MAP = """
01110000
00010110
11000010
11011010
11010010
11010111
11010001
11011100
""".split()


def badge_table(text):
    steps = [lambda c: c ^ 0x21, lambda c: c + 7, lambda c: ~c, lambda c: c - 5]
    return [steps[i & 3](ord(c)) & 0xFF for i, c in enumerate(text)]


def shortest_walks(grid):
    """Every shortest walk from corner to corner."""
    moves = {"u": (-1, 0), "d": (1, 0), "l": (0, -1), "r": (0, 1)}
    queue, found, best, seen = deque([((0, 0), "")]), [], None, {(0, 0): 0}
    while queue:
        (r, c), path = queue.popleft()
        if best is not None and len(path) > best:
            break
        if (r, c) == (7, 7):
            found.append(path)
            best = len(path)
            continue
        for m, (dr, dc) in moves.items():
            n = (r + dr, c + dc)
            if 0 <= n[0] < 8 and 0 <= n[1] < 8 and grid[n[0]][n[1]] == "0":
                if seen.get(n, 99) >= len(path) + 1:
                    seen[n] = len(path) + 1
                    queue.append((n, path + m))
    return found



def encode(text, badge, walk):
    """The closing line, hidden with a key that only the right answers produce."""
    k = 0x1505
    for c in badge + walk:
        k = (k * 33 + ord(c)) & 0xFFFFFFFF
    out = []
    for c in text:
        out.append(ord(c) ^ (k >> 11 & 0xFF))
        k = (k * 1103515245 + 12345) & 0xFFFFFFFF
    return out


def constants():
    walks = shortest_walks(MAP)
    assert len(walks) == 1, "the hall must have exactly one shortest way through"
    table = lambda values: ", ".join(f"0x{v:02x}" for v in values)
    return {
        "BADGE": table(badge_table(BADGE)),
        "MAP": table(int(row, 2) for row in MAP),
        "STEPS": str(len(walks[0])),
        "CLOSING": table(encode(CODE, BADGE, walks[0])),
    }
