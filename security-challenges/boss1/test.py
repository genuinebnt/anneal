"""Play every build of Night shift, right and wrong. Run `python3 build.py boss1` first."""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import solve  # noqa: E402
from check_signature import problems  # noqa: E402
from gen import BADGE, CODE, MAP, shortest_walks  # noqa: E402

OUT = HERE.parent / ".build" / "boss1"
WALK = shortest_walks(MAP)[0]
RUNNERS = {
    "linux-x64": [],
    "linux-x86": [],
    "linux-arm64": ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"],
    "windows-x64": ["wine"],
    "windows-x86": ["wine"],
}
# Wine crashes here unless it starts from a nearly empty environment.
ENV = {
    "PATH": os.environ["PATH"],
    "HOME": os.environ.get("HOME", "/root"),
    "WINEPREFIX": os.environ.get("WINEPREFIX", str(OUT.parent / "wine")),
    "WINEDEBUG": "-all",
}


def play(target, badge=BADGE, number=None, walk=WALK):
    """One game. Without a number, use the clock to give the right one."""
    if target.startswith("macos"):
        from emulate_macho import run

        n = solve.safe_number(1234567890) if number is None else number
        return run(OUT / target / "nightshift", target[6:], f"{badge}\n{n}\n{walk}\n", 1234567890)
    name = "nightshift.exe" if target.startswith("windows") else "nightshift"
    p = subprocess.Popen(
        [*RUNNERS[target], str(OUT / target / name)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=ENV, text=True,
    )
    p.stdin.write(f"{badge}\n")
    p.stdin.flush()
    if number is None:
        # The number is fixed when the safe prompt appears, so read up to it and use that second.
        seen = ""
        while "Number: " not in seen and (c := p.stdout.read(1)):
            seen += c
        number = solve.safe_number(int(time.time()))
    else:
        seen = ""
    out, _ = p.communicate(f"{number}\n{walk}\n", timeout=50)
    return p.returncode, seen + out


def win(target):
    """The clock can tick between the safe's choice and ours, so allow three tries."""
    for _ in range(3):
        status, out = play(target)
        if "safe stays shut" not in out:
            break
    return status, out


TARGETS = [*RUNNERS, "macos-arm64", "macos-x64"]


class NightShift(unittest.TestCase):
    def each(self, play_one):
        with ThreadPoolExecutor(4) as pool:
            return dict(zip(TARGETS, pool.map(play_one, TARGETS)))

    def test_right_answers_win_everywhere(self):
        for target, (status, out) in self.each(win).items():
            with self.subTest(target):
                self.assertEqual(status, 0, out)
                self.assertIn(f"Your code is {CODE}\n", out.replace("\r", ""))

    def test_wrong_badge_number_and_walk_lose_everywhere(self):
        detour = WALK.replace("drrd", "rddr", 1)
        for wrong, message in (
            ({"badge": "owlnighs"}, "blinks red"),
            ({"badge": "owlnight!"}, "blinks red"),
            ({"number": 99999999}, "safe stays shut"),
        ):
            for target, (status, out) in self.each(lambda t: play(t, **wrong)).items():
                with self.subTest(target, **wrong):
                    self.assertEqual(status, 1)
                    self.assertIn(message, out)
                    self.assertNotIn("Your code is", out)
        for walk in (detour, WALK + "r", WALK[:-1], "d" * 16):
            for target in ("macos-arm64", "macos-x64"):
                status, out = play(target, walk=walk)
                self.assertEqual(status, 1, walk)
                self.assertIn("alarm", out)

    def test_nothing_is_given_away_by_strings_or_names(self):
        for path in OUT.glob("*/nightshift*"):
            data = path.read_bytes().lower()
            for word in (BADGE, WALK, CODE, "badge_want", "floor_map", "read_line", "/home/", "nightshift.c"):
                with self.subTest(path=path.parent.name, word=word):
                    self.assertNotIn(word.lower().encode(), data)
            self.assertIn(bytes(solve_table()), path.read_bytes(), path)

    def test_solver_finds_the_answers_in_every_build(self):
        for path in OUT.glob("*/nightshift*"):
            with self.subTest(path.parent.name):
                data = path.read_bytes()
                self.assertEqual(solve.find_badge(data), {BADGE})
                self.assertIn(WALK, solve.find_walks(data))

    def test_mac_signatures(self):
        for target in ("macos-arm64", "macos-x64"):
            # Only Apple silicon insists on a signature; our Intel build has none.
            allowed = [] if target == "macos-arm64" else ["no signature"]
            self.assertEqual(problems(OUT / target / "nightshift"), allowed, target)

    def test_walkthrough_addresses(self):
        """Each address in the walkthrough's table is the XOR straight after the number appears."""
        import capstone as cs

        modes = {
            "x64": (cs.CS_ARCH_X86, cs.CS_MODE_64),
            "x86": (cs.CS_ARCH_X86, cs.CS_MODE_32),
            "arm64": (cs.CS_ARCH_ARM64, cs.CS_MODE_ARM),
        }
        # How far each address is from its place in the file.
        shift = {"Linux": 0, "Mac": 0x100000000, "Windows x64": 0x140000C00, "Windows x86": 0x400C00}
        rows = re.findall(r"\| (\w+) (\w+) \| `(0x\w+)` \| `(\w+)` \|", (HERE / "walkthrough.md").read_text())
        self.assertEqual(len(rows), len(TARGETS))
        for system, arch, address, register in rows:
            arch = arch.lower()
            target = f"{system.lower().replace('mac', 'macos')}-{arch}"
            with self.subTest(target):
                at = int(address, 16) - shift.get(f"{system} {arch}", shift.get(system, 0))
                data = next((OUT / target).glob("nightshift*")).read_bytes()
                before = 4 if arch == "arm64" else 2
                code = list(cs.Cs(*modes[arch]).disasm(data[at - before : at + 4], 0))[:2]
                self.assertIn(code[0].mnemonic, ("sub", "msub"))
                self.assertIn(code[1].mnemonic, ("xor", "eor"))
                for line in code:
                    self.assertTrue(line.op_str.startswith(register + ","), line)

    @unittest.skipUnless(shutil.which("gdb"), "needs gdb")
    def test_safe_can_be_read_in_a_debugger(self):
        """Win the Linux x64 build the way the walkthrough says, with no use of the clock."""
        with tempfile.TemporaryDirectory() as d:
            fifo, script = f"{d}/in", f"{d}/solve.gdb"
            os.mkfifo(fifo)
            keep = os.open(fifo, os.O_RDWR)
            os.write(keep, f"{BADGE}\n".encode())
            walkthrough = (HERE / "walkthrough.md").read_text()
            steps = re.search(r"```console\n(\(gdb\) starti.*?)```", walkthrough, re.S)[1]
            commands = [line[6:] for line in steps.splitlines() if line.startswith("(gdb) ")]
            commands[0] += f" < {fifo}"
            Path(script).write_text(
                "\n".join(
                    [
                        "set debuginfod enabled off",
                        *commands,
                        f"python open('{fifo}','w').write(str(int(gdb.parse_and_eval('$eax')) & 0xffffffff) + '\\n{WALK}\\n')",
                        "continue",
                    ]
                )
            )
            r = subprocess.run(
                ["gdb", "-nx", "-batch", "-x", script, str(OUT / "linux-x64" / "nightshift")],
                capture_output=True, text=True, timeout=50,
            )
            os.close(keep)
            self.assertIn(CODE, r.stdout, r.stdout + r.stderr)


def solve_table():
    from gen import badge_table

    return badge_table(BADGE)


if __name__ == "__main__":
    unittest.main()
