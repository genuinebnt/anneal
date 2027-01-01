"""Tables for constants.c, the altered S-box, and the message it encrypts."""
import math

KEY = bytes.fromhex("8f41c6d20b7e953ae86f147dba23905c" "3b9ad2517cf0464ee11d84a90ec25f73")
NAMES = ["chacha20", "md5", "rc4", "aes", "crc-32", "xtea", "sha-256", "sha-1"]
SWAP = (0x2F, 0xB4)  # these two S-box entries trade places
WORD = "PANGOLIN"
MESSAGE = f"Well spotted. A name only tells you what to check first. The word is {WORD}."


def standard_sbox():
    """The AES S-box: the inverse in GF(256), then an affine step."""
    box, p, q = [0x63] * 256, 1, 1
    while True:
        p = (p ^ p << 1 ^ (0x1B if p & 0x80 else 0)) & 0xFF
        for n in (1, 2, 4):
            q ^= q << n & 0xFF
        q ^= 0x09 if q & 0x80 else 0
        turn = lambda n: (q << n | q >> (8 - n)) & 0xFF  # noqa: E731, B023
        box[p] = q ^ turn(1) ^ turn(2) ^ turn(3) ^ turn(4) ^ 0x63
        if p == 1:
            return box


def altered_sbox():
    box = standard_sbox()
    a, b = SWAP
    box[a], box[b] = box[b], box[a]
    return box


def twice(x):
    return (x << 1 ^ (0x1B if x & 0x80 else 0)) & 0xFF


def aes_encrypt(text, sbox, key=KEY[16:]):
    """ECB with zero padding, like box 4."""
    words, rcon = [list(key[i : i + 4]) for i in range(0, 16, 4)], 1
    for i in range(4, 44):
        t = words[-1]
        if i % 4 == 0:
            t = [sbox[x] for x in t[1:] + t[:1]]
            t[0] ^= rcon
            rcon = twice(rcon)
        words.append([a ^ b for a, b in zip(words[i - 4], t)])
    keys = [sum(words[i : i + 4], []) for i in range(0, 44, 4)]
    text += bytes(-len(text) % 16)
    out = b""
    for at in range(0, len(text), 16):
        s = [a ^ b for a, b in zip(text[at : at + 16], keys[0])]
        for n in range(1, 11):
            s = [sbox[s[(i + 4 * (i % 4)) % 16]] for i in range(16)]
            if n < 10:
                mixed = []
                for c in range(0, 16, 4):
                    col = s[c : c + 4]
                    every = col[0] ^ col[1] ^ col[2] ^ col[3]
                    mixed += [col[i] ^ every ^ twice(col[i] ^ col[(i + 1) % 4]) for i in range(4)]
                s = mixed
            s = [a ^ b for a, b in zip(s, keys[n])]
        out += bytes(s)
    return out


def primes(count):
    found = []
    n = 2
    while len(found) < count:
        if all(n % p for p in found):
            found.append(n)
        n += 1
    return found


def cube_root_fraction(p):
    """The first 32 bits after the point, exactly."""
    low, high = 0, 1 << 40
    while high - low > 1:
        mid = (low + high) // 2
        low, high = (mid, high) if mid**3 <= p << 96 else (low, mid)
    return low & 0xFFFFFFFF


def constants():
    words = lambda xs: ", ".join(f"{x:#010x}" for x in xs)  # noqa: E731
    return {
        "KEY": ", ".join(map(hex, KEY)),
        "MD5_K": words(int(abs(math.sin(i + 1)) * 2**32) for i in range(64)),
        "SHA256_K": words(map(cube_root_fraction, primes(64))),
        "SBOX": ", ".join(map(hex, altered_sbox())),
        "SECRET": aes_encrypt(MESSAGE.encode(), altered_sbox()).hex(),
    }
