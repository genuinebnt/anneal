"""Send good and bad tickets round every build. Run `python3 build.py ferris` first."""
import os
import re
import subprocess
import sys
import tempfile
import unittest
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import gen  # noqa: E402
import solve  # noqa: E402

OUT = HERE.parent / ".build" / "ferris"
ZIPS = HERE.parent.parent / "content" / "security" / "files" / "ferris"
WALKTHROUGH = (HERE / "walkthrough.md").read_text()
ROWS = re.findall(r"\| `(\d+):(\d+)` \| `(\w+)` \| .*? \| (?:Yes: `(.+?)`|No) \|", WALKTHROUGH)
COMMANDS = {
    "linux-x64": [str(OUT / "linux-x64" / "ferris")],
    "linux-arm64": ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu", str(OUT / "linux-arm64" / "ferris")],
    "windows-x64": ["wine", str(OUT / "windows-x64" / "ferris.exe")],
}
# Wine crashes here unless it starts from a nearly empty environment.
ENV = {
    "PATH": os.environ["PATH"],
    "HOME": os.environ.get("HOME", "/root"),
    "WINEPREFIX": os.environ.get("WINEPREFIX", str(OUT.parent / "wine")),
    "WINEDEBUG": "-all",
    "LANG": "C.UTF-8",
}


def ride(target, *args, names=False):
    command = list(COMMANDS[target])
    if names:
        command[-1] = command[-1].replace("/ferris", "/ferris-names").replace("/ferris-names/", "/ferris/")
    p = subprocess.run([*command, *args], capture_output=True, encoding="utf-8", timeout=50, env=ENV)
    return p.returncode, p.stdout.replace("\r", ""), p.stderr.replace("\r", "")


def check(target, tickets):
    with tempfile.TemporaryDirectory() as d:
        Path(d, "tickets.txt").write_text("\n".join(tickets) + "\n", encoding="utf-8")
        with zipfile.ZipFile(ZIPS / f"ferris-{target}.zip") as z:
            Path(d, "check.py").write_bytes(z.read("ferris/check.py"))
        p = subprocess.run([sys.executable, "check.py", "tickets.txt", *COMMANDS[target]], cwd=d,
                           capture_output=True, encoding="utf-8", timeout=100, env=ENV)
        return p.returncode, p.stdout + p.stderr


class Ferris(unittest.TestCase):
    def test_every_ticket_reaches_its_ending_in_every_build(self):
        jobs = [(t, n, ticket, end) for t in COMMANDS for n in (False, True) for ticket, end in gen.endings().items()]
        with ThreadPoolExecutor(6) as pool:
            for (target, names, ticket, end), (status, out, err) in zip(
                    jobs, pool.map(lambda j: ride(j[0], j[2], names=j[1]), jobs)):
                with self.subTest(target, names=names, ticket=ticket):
                    self.assertEqual(status, 1 if end.startswith("Error") else 101)
                    self.assertIn(end + "\n" if end.startswith("Error") else f"panicked at {end}:\n", err)
                    self.assertEqual(out, "")

    def test_good_rides(self):
        for target in COMMANDS:
            with self.subTest(target):
                self.assertEqual(ride(target, "Ada:30:7:3"),
                                 (0, "[Ada] goes round 3 times at speed 8. Bell: 1.\n", ""))
                self.assertEqual(ride(target, "Ada:30:7:x")[0], 0)
                self.assertIn("usage", ride(target)[1])

    def test_walkthrough_tickets_earn_the_code(self):
        tickets = re.search(r"## The code\n\n```text\n(.*?)```", WALKTHROUGH, re.S)[1].splitlines()
        for target in COMMANDS:
            with self.subTest(target):
                status, out = check(target, tickets)
                self.assertEqual(status, 0, out)
                self.assertIn(f"Your code is {gen.code()}\n", out)

    def test_checker_withholds_the_code(self):
        tickets = list(gen.endings())
        for wrong in (tickets[:-1], [*tickets[:-1], "Ada:30:7:3"], [*tickets[:-1], tickets[0]]):
            status, out = check("linux-x64", wrong)
            self.assertEqual(status, 1)
            self.assertIn("9 of 10", out)
            self.assertNotIn("Your code", out)

    def test_walkthrough_table_lists_every_place(self):
        want = {(int(line), int(column)) for line, column, *_ in ROWS}
        self.assertEqual(len(want), 14)
        reached = {(int(a), int(b)): t for a, b, _, t in ROWS if t}
        self.assertEqual(len(reached), 8)
        for (line, column), ticket in reached.items():
            self.assertIn(f"ferris.rs:{line}:{column}:", ride("linux-x64", ticket)[2])
        for path in [*OUT.glob("linux-*/ferris*"), *OUT.glob("windows-*/ferris*")]:
            with self.subTest(path.parent.name + "/" + path.name):
                self.assertEqual(set(solve.places(path, "ferris.rs")), want)
        self.assertEqual(min(solve.places(OUT / "linux-x64" / "ferris", "ferris.rs").values()), 0x53850)

    def test_walkthrough_addresses(self):
        names = subprocess.run(["nm", "-C", str(OUT / "linux-x64" / "ferris-names")],
                               capture_output=True, text=True, check=True).stdout
        where = {m[2]: int(m[1], 16) for m in re.finditer(r"^(\w+) \w ferris::(\w+)$", names, re.M)}
        for text, name in (("the function at `0x%x`, which splits", "read_ticket"), ("`badge` is at `0x%x`", "badge"),
                           ("`room_left` at `0x%x`", "room_left"), ("`speed` at `0x%x`", "speed"),
                           ("`ring` at `0x%x`", "ring"), ("`echo` at `0x%x`", "echo")):
            self.assertIn(text % where[name], WALKTHROUGH)
        code = [(OUT / "linux-x64" / n).read_bytes()[where["read_ticket"] : where["room_left"] + 0x60]
                for n in ("ferris", "ferris-names")]
        self.assertEqual(code[0], code[1], "the two copies must have the same code")
        self.assertEqual((OUT / "linux-x64" / "ferris").read_bytes()[0x43020:][:9], b"ferris.rs")

    def test_six_places_cannot_be_reached(self):
        """The biggest numbers a ticket can hold, and every cabin, never stop anywhere new."""
        known = set(gen.endings().values())
        tickets = [f"{n}:{age}:{cabin}:{turns}" for n in ("Ada", "anna") for age in (12, 255)
                   for cabin in (*range(17), 255, 256) for turns in (0, 1, 5, 255, 256, 2**32)]
        with ThreadPoolExecutor(6) as pool:
            for ticket, (status, _, err) in zip(tickets, pool.map(lambda t: ride("linux-x64", t), tickets)):
                if status:
                    place = re.search(r"ferris\.rs:\d+:\d+", err)
                    self.assertIn(place[0] if place else err.strip(), known, ticket)

    def test_downloads_give_nothing_away(self):
        for path in ZIPS.glob("*.zip"):
            with zipfile.ZipFile(path) as z:
                self.assertEqual(len(z.namelist()), 3)
                for member in z.namelist():
                    data = z.read(member)
                    words = [gen.code(), "/home/", "/root/", "security-challenges"]
                    if "names" not in member:
                        words += ["room_left", "read_ticket"]
                    for word in words:
                        with self.subTest(path.name, member=member, word=word):
                            self.assertNotIn(word.encode(), data)


if __name__ == "__main__":
    unittest.main()
