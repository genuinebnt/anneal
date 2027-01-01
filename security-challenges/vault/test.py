"""Open Vault door with right and wrong serials. Run `python3 build.py vault` first."""
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import solve  # noqa: E402
from check_signature import problems  # noqa: E402
from emulate_macho import run as run_macho  # noqa: E402
from gen import GEAR, PIN, SEED, SPIN, SPRING, code, names, serial  # noqa: E402

OUT = HERE.parent / ".build" / "vault"
ZIPS = HERE.parent.parent / "content" / "security" / "files" / "vault"
LINUX, MAC = OUT / "linux-arm64" / "vault", OUT / "macos-arm64" / "vault"
QEMU = ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"]
WALKTHROUGH = (HERE / "walkthrough.md").read_text()
KEYGEN = re.search(r"```python\n(.*?)```", WALKTHROUGH, re.S)[1]


def linux(*args):
    p = subprocess.run([*QEMU, str(LINUX), *args], capture_output=True, text=True, timeout=30)
    return p.returncode, p.stdout


def mac(*args):
    return run_macho(MAC, "arm64", args=args)


class Vault(unittest.TestCase):
    def test_generated_serials_open_both_builds(self):
        for play in (linux, mac):
            with ThreadPoolExecutor(4) as pool:
                for name, got in zip(names(), pool.map(lambda n: play(n, serial(n)), names())):
                    with self.subTest(play.__name__, name=name):
                        self.assertEqual(got, (0, f"The vault opens. Welcome, {name}.\n"))

    def test_wrong_serials_stay_shut(self):
        good = serial("Alan")
        left, right = good.split("-")
        other = serial("Ada Lovelace").split("-")
        shut = [f"{left}-{other[1]}", f"{other[0]}-{right}", f"{right}-{left}", "00000000-00000000"]
        broken = [good.lower(), good[:-1], good + "0", good.replace("-", "_"), "", "-", left]
        for play in (linux, mac):
            for text, message in [*((s, "stays shut") for s in shut), *((s, "isn't a serial") for s in broken)]:
                with self.subTest(play.__name__, serial=text):
                    status, out = play("Alan", text)
                    self.assertEqual(status, 1)
                    self.assertIn(message, out)
            self.assertEqual(play("Alan")[0], 2)

    def test_solver_reads_the_keys_from_both_files(self):
        want = [("gear", GEAR), ("pin", PIN), ("spin", SPIN), ("spring", SPRING)]
        for path in (LINUX, MAC):
            with self.subTest(path.parent.name):
                self.assertEqual(solve.tumblers(path), (want, SEED))
                self.assertEqual(solve.serial(path, "Ada Lovelace"), serial("Ada Lovelace"))

    def check(self, source):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "keygen.py").write_text(source)
            with zipfile.ZipFile(ZIPS / "vault-linux-arm64.zip") as z:
                Path(d, "check.py").write_bytes(z.read("vault/check.py"))
            return subprocess.run([sys.executable, "check.py", sys.executable, "keygen.py"],
                                  cwd=d, capture_output=True, text=True, timeout=60)

    def test_checker_takes_the_walkthrough_generator(self):
        p = self.check(KEYGEN)
        self.assertEqual((p.returncode, p.stdout), (0, f"All 100 are right. Your code is {code()}\n"), p.stderr)

    def test_checker_refuses_a_wrong_or_broken_generator(self):
        for source, message in (
            (KEYGEN.replace("want % 4 + 1", "want % 4"), "0 right, then a wrong serial"),
            (KEYGEN.replace("argv[-1]", "argv[-1][:15]"), "right, then a wrong serial"),
            ("raise SystemExit('no')", "stopped with an error"),
        ):
            with self.subTest(message):
                self.assertNotEqual(source, KEYGEN)
                p = self.check(source)
                self.assertEqual(p.returncode, 1)
                self.assertIn(message, p.stderr)
                self.assertNotIn("VAULT-", p.stdout + p.stderr)

    def test_downloads_give_nothing_away(self):
        for path in ZIPS.glob("*.zip"):
            with zipfile.ZipFile(path) as z:
                self.assertEqual(sorted(z.namelist()), ["vault/check.py", "vault/vault"])
                data = b"".join(map(z.read, z.namelist()))
            for word in (code(), serial("Ada Lovelace"), "measure", "read_hex", "vault.cpp", "/home/", "0x2545"):
                with self.subTest(path.name, word=word):
                    self.assertNotIn(word.encode(), data)
            # The walkthrough says the class names survive stripping.
            for word in ("4Gear", "3Pin", "4Spin", "6Spring", "7Tumbler"):
                self.assertIn(word.encode(), data)

    def test_mac_signature(self):
        self.assertEqual(problems(MAC), [])

    def test_walkthrough_addresses(self):
        import capstone as cs

        first = {  # the first instructions of each function, Linux then Mac
            "Multiply": ("ldr mul ret",) * 2, "XOR": ("ldr eor ret",) * 2, "Add": ("ldr add ret",) * 2,
            "Rotate": ("ldr neg ror ret",) * 2, "`measure`": ("mov ldrb cbz mov movk add", "mov mov movk ldrb cbz add"),
            "`main`": ("sub stp", "sub stp stp add cmp"), "Constructor": ("stp", "stp stp add mov mov bl mov movk"),
            "`open`": ("stp", "stp"), "`run`": ("stp", "stp"),
        }
        rows = re.findall(r"\| ([`\w]+) \| `(0x\w+)` \| `(0x1000\w+)` \|", WALKTHROUGH)
        self.assertEqual({r[0] for r in rows}, set(first))
        for path, column in ((LINUX, 0), (MAC, 1)):
            base, text, _ = solve.load(path)
            md = cs.Cs(cs.CS_ARCH_ARM64, cs.CS_MODE_ARM)
            calls = {int(l.op_str[1:], 0) for l in lines(md, text, base) if l.mnemonic == "bl"}
            for name, *addresses in rows:
                with self.subTest(path.parent.name, function=name):
                    at = int(addresses[column], 16)
                    want = first[name][column].split()
                    got = [l.mnemonic for l in md.disasm(text[at - base :][: 4 * len(want)], at)]
                    self.assertEqual(got, want)
                    if name in ("`open`", "`run`", "`measure`"):
                        self.assertIn(at, calls)

    def test_walkthrough_vtables(self):
        base, _, pointer = solve.load(LINUX)
        rows = re.findall(r"\| \d \| `(0x\w+)` \| `(0x\w+)` \|", WALKTHROUGH)
        self.assertEqual(len(rows), 4)
        data = LINUX.read_bytes()
        for (table, turn), name in zip(rows, (b"4Gear", b"3Pin", b"4Spin", b"6Spring")):
            table = int(table, 16)
            self.assertEqual(pointer(table + 16), int(turn, 16))
            text = pointer(pointer(table - 8) + 8)  # record, then its name
            self.assertEqual(data[text : text + len(name) + 1], name + b"\0")

    @unittest.skipUnless(shutil.which("gdb-multiarch"), "needs gdb-multiarch")
    def test_walkthrough_debugger_steps(self):
        """Ada starts at the addition and wraps round, as the walkthrough says."""
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        waiting = subprocess.Popen([*QEMU, "-g", str(port), str(LINUX), "Ada Lovelace", "0" * 8 + "-" + "0" * 8],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(1)
            steps = re.search(r"\$ gdb-multiarch ./vault\n(.*?)```", WALKTHROUGH, re.S)[1]
            steps = [line[6:] for line in steps.splitlines() if line.startswith("(gdb) ")]
            steps = [s.replace(":1234", f":{port}").replace("0x7fac447d0bc0", "$entry") for s in steps]
            steps[2] += "\npython import re; gdb.set_convenience_variable('entry', int(re.search(" \
                        "r'Entry point: (0x\\w+)', gdb.execute('info files', to_string=True))[1], 16))"
            steps += ["continue", steps[-1]]
            with tempfile.NamedTemporaryFile("w", suffix=".gdb") as f:
                f.write("\n".join(["set debuginfod enabled off", *steps, "kill"]))
                f.flush()
                p = subprocess.run(["gdb-multiarch", "-nx", "-batch", "-x", f.name, str(LINUX)],
                                   capture_output=True, text=True, timeout=50)
        finally:
            waiting.kill()
            waiting.wait()
        self.assertEqual(re.findall(r"\$\d+ = (0x\w+)", p.stdout), ["0xe70", "0xe7c"], p.stdout + p.stderr)


def lines(md, text, base):
    md.skipdata = True
    yield from md.disasm(text, base)
    md.skipdata = False


if __name__ == "__main__":
    unittest.main()
