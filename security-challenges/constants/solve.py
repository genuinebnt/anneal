"""SPOILER: find the altered table in any build of the program.

    python3 solve.py path/to/constants
"""
import sys
from pathlib import Path

from gen import standard_sbox


def altered(path):
    """{position: value} where the file's S-box differs from the real one."""
    data, real = Path(path).read_bytes(), standard_sbox()
    at = data.find(bytes(real[:8]))
    return {i: data[at + i] for i in range(256) if data[at + i] != real[i]}


if __name__ == "__main__":
    for position, value in altered(sys.argv[1]).items():
        print(f"{position:#04x} holds {value:#04x}")
