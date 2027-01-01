"""List every place where a Rust program can panic, in the files whose name ends as given.

    python3 solve.py path/to/program ferris.rs

A place is {pointer to the file name, its length, line, column}. Needs `pip install lief`.
"""
import struct
import sys

import lief


def places(path, source):
    """{(line, column): address} for one source file."""
    parsed = lief.parse(str(path))
    base = parsed.optional_header.imagebase if isinstance(parsed, lief.PE.Binary) else 0
    parts = [(base + s.virtual_address, bytes(s.content)) for s in parsed.sections if s.size]
    moved = {}
    if isinstance(parsed, lief.ELF.Binary):
        moved = {r.address: r.addend for r in parsed.dynamic_relocations}
    names = {low + data.find(source.encode()) for low, data in parts if source.encode() in data}
    found = {}
    for low, data in parts:
        for at in range(-low % 8, len(data) - 23, 8):
            pointer, length, line, column = struct.unpack_from("<QQII", data, at)
            if length == len(source) and moved.get(low + at, pointer) in names:
                found[line, column] = low + at
    return found


if __name__ == "__main__":
    for (line, column), address in sorted(places(sys.argv[1], sys.argv[2]).items()):
        print(f"{address:#x}  {sys.argv[2]}:{line}:{column}")
