"""Run a small command-line Mach-O program without a Mac.

It maps the segments into Unicorn and answers the handful of C library calls our programs make, so
it tests the program's own code but not Apple's loader, signature check or C library. Anything it
doesn't know stops with an error rather than guessing. Needs `pip install unicorn lief`.
"""
import re
import struct

import lief
from unicorn import UC_ARCH_ARM64, UC_ARCH_X86, UC_HOOK_CODE, UC_MODE_64, UC_MODE_ARM, Uc
from unicorn import arm64_const as A
from unicorn import x86_const as X

STACK, HOOKS, DATA, END, HEAP = 0x7F0000000, 0x600000000, 0x610000000, 0x620000000, 0x630000000


def run(path, arch, stdin="", now=0, args=()):
    """Return (exit status, output)."""
    fat = lief.MachO.parse(str(path))
    binary = fat.at(0)
    arm = arch == "arm64"
    uc = Uc(UC_ARCH_ARM64, UC_MODE_ARM) if arm else Uc(UC_ARCH_X86, UC_MODE_64)
    segments = [s for s in binary.segments if s.name != "__PAGEZERO" and s.virtual_size]
    low = min(s.virtual_address for s in segments)
    high = max(s.virtual_address + s.virtual_size for s in segments)
    uc.mem_map(low, (high - low + 0xFFFF) & ~0xFFFF)
    for seg in segments:
        uc.mem_write(seg.virtual_address, bytes(seg.content))
    for base in (STACK, HOOKS, DATA, END, HEAP):
        uc.mem_map(base, 0x10000)

    hooks = {}
    for i, bind in enumerate(binary.bindings):
        name = bind.symbol.name
        if name in ("___stdinp", "___stdoutp", "___stack_chk_guard"):
            target = DATA + 16 * i
            uc.mem_write(target, struct.pack("<Q", 0x1111 * (i + 1)))
        else:
            target = HOOKS + 16 * i
            hooks[target] = name
        uc.mem_write(bind.address, struct.pack("<Q", target))

    argregs = (
        [getattr(A, f"UC_ARM64_REG_X{i}") for i in range(8)]
        if arm
        else [X.UC_X86_REG_RDI, X.UC_X86_REG_RSI, X.UC_X86_REG_RDX, X.UC_X86_REG_RCX, X.UC_X86_REG_R8, X.UC_X86_REG_R9]
    )
    ret, pc, sp = (
        (A.UC_ARM64_REG_X0, A.UC_ARM64_REG_PC, A.UC_ARM64_REG_SP)
        if arm
        else (X.UC_X86_REG_RAX, X.UC_X86_REG_RIP, X.UC_X86_REG_RSP)
    )
    lines = stdin.splitlines(keepends=True)
    out, done, heap = [], [], [HEAP]

    def text(p):
        data = b""
        while not data.endswith(b"\0"):
            data += uc.mem_read(p + len(data), 1)
        return data[:-1].decode("latin-1")

    def call(name, a):
        if name == "_puts":
            out.append(text(a[0]) + "\n")
        elif name == "_putchar":
            out.append(chr(a[0] & 0xFF))
        elif name == "_printf":
            # Apple passes the extra arguments on the stack on ARM64, and in registers on x64.
            extra = iter(a[1:] if not arm else struct.unpack("<8Q", uc.mem_read(uc.reg_read(sp), 64)))

            def one(m):
                v = next(extra)
                return text(v) if m[2] == "s" else ("%" + m[1] + m[2].replace("u", "d")) % (v & 0xFFFFFFFF)

            out.append(re.sub(r"%(\d*)([sdux])", one, text(a[0])))
        elif name == "_fflush":
            return 0
        elif name == "_fgets":
            if not lines:
                return 0
            line = lines.pop(0)[: (a[1] & 0xFFFFFFFF) - 1]
            uc.mem_write(a[0], line.encode() + b"\0")
            return a[0]
        elif name == "_strlen":
            return len(text(a[0]))
        elif name == "_strcspn":
            s, stop = text(a[0]), text(a[1])
            return next((i for i, c in enumerate(s) if c in stop), len(s))
        elif name == "_strtoul":
            m = re.match(r"\s*(\d+)", text(a[0]))
            return int(m[1]) if m else 0
        elif name == "_time":
            return now
        elif name in ("_malloc", "__Znwm"):
            at = heap[0]
            heap[0] += (a[0] + 31) & ~15
            return at
        elif name in ("_memcpy", "___memcpy_chk"):
            uc.mem_write(a[0], bytes(uc.mem_read(a[1], a[2])))
            return a[0]
        elif name == "_bzero":
            uc.mem_write(a[0], bytes(a[1]))
        elif name in ("_free", "__ZdlPvm"):
            return 0
        else:
            raise NotImplementedError(f"{path} calls {name}")
        return 1

    def step(_, address, size, __):
        if address == END:
            done.append(uc.reg_read(ret) & 0xFF)
            uc.emu_stop()
        elif address in hooks:
            value = call(hooks[address], [uc.reg_read(r) for r in argregs])
            uc.reg_write(ret, value)
            if arm:
                uc.reg_write(pc, uc.reg_read(A.UC_ARM64_REG_LR))
            else:
                top = uc.reg_read(sp)
                uc.reg_write(pc, struct.unpack("<Q", uc.mem_read(top, 8))[0])
                uc.reg_write(sp, top + 8)

    for base in (HOOKS, END):
        uc.hook_add(UC_HOOK_CODE, step, begin=base, end=base + 0xFFFF)

    top = STACK + 0xE000
    pointers = []
    for i, arg in enumerate((str(path), *args)):
        uc.mem_write(STACK + 0xE800 + 256 * i, str(arg).encode() + b"\0")
        pointers.append(STACK + 0xE800 + 256 * i)
    uc.mem_write(STACK + 0xE400, struct.pack(f"<{len(pointers) + 1}Q", *pointers, 0))
    uc.reg_write(argregs[0], len(pointers))
    uc.reg_write(argregs[1], STACK + 0xE400)
    if arm:
        uc.reg_write(sp, top)
        uc.reg_write(A.UC_ARM64_REG_LR, END)
    else:
        uc.reg_write(sp, top - 8)
        uc.mem_write(top - 8, struct.pack("<Q", END))
    uc.emu_start(binary.entrypoint, 0, timeout=20_000_000)
    if not done:
        raise RuntimeError(f"{path} didn't finish")
    return done[0], "".join(out)
