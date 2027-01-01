"""Check the ad-hoc signature inside a Mach-O file: every page must match its stored hash.

Apple silicon kills a program whose signature is missing or wrong, so a broken one must not ship.
"""
import hashlib
import struct
from pathlib import Path


def problems(path):
    data = Path(path).read_bytes()
    count, at, where = struct.unpack_from("<I", data, 16)[0], 32, None
    for _ in range(count):
        cmd, size = struct.unpack_from("<II", data, at)
        if cmd == 0x1D:  # LC_CODE_SIGNATURE
            where = struct.unpack_from("<I", data, at + 8)[0]
        at += size
    if where is None:
        return ["no signature"]
    magic, _, blobs = struct.unpack_from(">III", data, where)
    if magic != 0xFADE0CC0:
        return ["the signature block is damaged"]
    for i in range(blobs):
        kind, offset = struct.unpack_from(">II", data, where + 12 + 8 * i)
        if kind == 0:
            base = where + offset
            break
    else:
        return ["no code directory"]
    hashes, _, _, slots, limit = struct.unpack_from(">IIIII", data, base + 16)
    width, kind, _, shift = struct.unpack_from("BBBB", data, base + 36)
    if kind != 2 or limit != where:
        return [f"unexpected hash type {kind} or length {limit}"]
    bad = []
    for n in range(slots):
        page = data[n << shift : min((n + 1) << shift, limit)]
        if hashlib.sha256(page).digest()[:width] != data[base + hashes + n * width :][:width]:
            bad.append(f"page {n} doesn't match its hash")
    return bad
