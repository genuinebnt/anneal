"""SPOILER: read the keys and the order of the four tumblers out of a built Vault door.

    python3 solve.py path/to/vault "Ada Lovelace"

Follows the constructor the way a person would: four objects, each with a key at 8 and a vtable at 0,
then names each vtable's third function from the one instruction that does the work.
"""
import sys

import capstone as cs
import lief

KIND = {"mul": "gear", "eor": "pin", "ror": "spin", "add": "spring"}
M = 0xFFFFFFFF


def load(path):
    """(address, bytes) of the code, and a function that reads a pointer from the loaded file."""
    parsed = lief.parse(str(path))
    if isinstance(parsed, lief.ELF.Binary):
        text = parsed.get_section(".text")
        moved = {r.address: r.addend for r in parsed.dynamic_relocations if r.addend}
        return text.virtual_address, bytes(text.content), lambda at: moved.get(at, 0)
    text = parsed.get_section("__text")
    parts = [(s.virtual_address, bytes(s.content)) for s in parsed.segments]

    def pointer(at):
        data = next((d[at - low : at - low + 8] for low, d in parts if low <= at < low + len(d)), b"")
        return int.from_bytes(data, "little")

    return text.virtual_address, bytes(text.content), pointer


def tumblers(path):
    """[(kind, key)] in the order the vault holds them, and the seed of the name hash."""
    base, code, pointer = load(path)
    md = cs.Cs(cs.CS_ARCH_ARM64, cs.CS_MODE_ARM)
    md.skipdata = True
    lines = list(md.disasm(code, base))
    at = {line.address: i for i, line in enumerate(lines)}

    found, seed, regs = [], None, {}
    key = None
    for i, line in enumerate(lines):
        ops = [o.strip() for o in line.op_str.replace("[", "").replace("]", "").split(",")]
        number = lambda text: int(text.lstrip("#"), 0)  # noqa: E731
        reg = ops[0][1:]
        if line.mnemonic == "mov" and ops[1].startswith("#"):
            regs[reg] = number(ops[1])
        elif line.mnemonic == "movk" and reg in regs:
            regs[reg] = regs[reg] & 0xFFFF | number(ops[1]) << 16
            # The hash multiplies by 33 soon after its seed is made.
            if any(l.mnemonic == "add" and l.op_str.endswith("lsl #5") for l in lines[i : i + 5]):
                seed = regs[reg]
        elif line.mnemonic in ("adr", "adrp"):
            regs[reg] = number(ops[1])
        elif line.mnemonic == "add" and ops[-1].startswith("#") and ops[1][1:] in regs:
            regs[reg] = regs[ops[1][1:]] + number(ops[2])
        elif line.mnemonic == "ldr" and len(ops) == 3 and ops[1][1:] in regs and ops[2].startswith("#"):
            regs[reg] = pointer(regs[ops[1][1:]] + number(ops[2]))
        elif line.mnemonic == "str" and ops[1:] == ["x0", "#8"] and ops[0][0] == "w":
            key = regs.get(reg)
        elif line.mnemonic == "str" and ops[1:] == ["x0"] and ops[0][0] == "x" and key is not None:
            turn = pointer(regs[reg] + 16)
            if turn in at:
                work = [l.mnemonic for l in lines[at[turn] : at[turn] + 4] if l.mnemonic in KIND]
                found.append((KIND[work[0]], key))
            key = None
    return found, seed


def serial(path, name):
    rack, want = tumblers(path)
    undo = {
        "gear": lambda x, k: x * pow(k, -1, 1 << 32) & M,
        "pin": lambda x, k: x ^ k,
        "spin": lambda x, k: (x >> k | x << (32 - k)) & M,
        "spring": lambda x, k: (x - k) & M,
    }
    for c in name.encode():
        want = (want * 33 & M) ^ c

    def back(x, first):
        for i in reversed(range(4)):
            kind, key = rack[(first + i) % 4]
            x = undo[kind](x, key)
        return x

    left = back(want, want % 4)
    return f"{left:08X}-{back(want ^ left, want % 4 + 1):08X}"


if __name__ == "__main__":
    print(serial(sys.argv[1], sys.argv[2]))
