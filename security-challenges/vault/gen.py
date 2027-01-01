"""Constants for vault.cpp, the matching generator, and the fingerprints check.py needs."""
import hashlib
import random

M = 0xFFFFFFFF
GEAR, PIN, SPIN, SPRING, SEED = 0x2545F491, 0xC0DEC0DE, 11, 0x7A11ED00, 0x1F2E3D4C

UNDO = [
    lambda x: x * pow(GEAR, -1, 1 << 32) & M,
    lambda x: x ^ PIN,
    lambda x: (x >> SPIN | x << (32 - SPIN)) & M,
    lambda x: (x - SPRING) & M,
]


def serial(name):
    want = SEED
    for c in name.encode():
        want = (want * 33 & M) ^ c

    def undo(x, first):
        for i in reversed(range(4)):
            x = UNDO[(first + i) % 4](x)
        return x

    left = undo(want, want % 4)
    return f"{left:08X}-{undo(want ^ left, want % 4 + 1):08X}"


def names():
    """The same 100 names every time: a few people, then random letters."""
    pick = random.Random(12)
    made = ["".join(pick.choice("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
                    for _ in range(pick.randint(3, 16))) for _ in range(94)]
    return ["Ada Lovelace", "Grace Hopper", "a", "Alan", "Mel Kaye", "Genuine", *made]


def short(text):
    return hashlib.sha256(text.encode()).hexdigest()[:8]


def code():
    """check.py prints this from the player's own serials."""
    return "VAULT-" + hashlib.sha256("\n".join(map(serial, names())).encode()).hexdigest()[:10].upper()


def constants():
    return {
        "GEAR": hex(GEAR),
        "PIN": hex(PIN),
        "SPIN": str(SPIN),
        "SPRING": hex(SPRING),
        "SEED": hex(SEED),
        "NAMES": "".join(f'    ("{n}", "{short(n + ":" + serial(n))}"),\n' for n in names()),
        "CODE": code(),
    }
