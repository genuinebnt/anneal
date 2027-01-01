"""Compare every box of every build with the real algorithm. Run `python3 build.py constants` first."""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from cryptography.hazmat.decrepit.ciphers.algorithms import ARC4
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import gen  # noqa: E402
import solve  # noqa: E402
from check_signature import problems  # noqa: E402

OUT = HERE.parent / ".build" / "constants"
ZIPS = HERE.parent.parent / "content" / "security" / "files" / "constants"
WALKTHROUGH = (HERE / "walkthrough.md").read_text()
COMMANDS = {
    "linux-x64": [str(OUT / "linux-x64" / "constants")],
    "linux-arm64": ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu", str(OUT / "linux-arm64" / "constants")],
    "windows-x64": ["wine", str(OUT / "windows-x64" / "constants.exe")],
    "macos-arm64": [str(OUT / "macos-arm64" / "constants")],
}
# Wine crashes here unless it starts from a nearly empty environment.
ENV = {
    "PATH": os.environ["PATH"],
    "HOME": os.environ.get("HOME", "/root"),
    "WINEPREFIX": os.environ.get("WINEPREFIX", str(OUT.parent / "wine")),
    "WINEDEBUG": "-all",
}
# Each side of a padding boundary, and a whole number of blocks.
TEXTS = ["a", "abc", "sixteen letters!", "x" * 17, "y" * 55, "z" * 56, "w" * 64, "v" * 119, "u" * 176]


def box(target, number, *text):
    if target.startswith("macos"):
        from emulate_macho import run

        return run(COMMANDS[target][0], "arm64", args=(number, *text))
    p = subprocess.run([*COMMANDS[target], str(number), *text], capture_output=True, text=True, timeout=50, env=ENV)
    return p.returncode, p.stdout.replace("\r", "")


def xtea(text):
    """From the algorithm's published description, checked below against a known answer."""
    key, out, m = [int.from_bytes(gen.KEY[i : i + 4], "big") for i in range(0, 16, 4)], b"", 0xFFFFFFFF
    return b"".join(xtea_block(text[i : i + 8].ljust(8, b"\0"), key, m) for i in range(0, len(text), 8)) + out


def xtea_block(block, key, m=0xFFFFFFFF):
    a, b, total = int.from_bytes(block[:4], "big"), int.from_bytes(block[4:], "big"), 0
    for _ in range(32):
        a = a + (((b << 4 ^ b >> 5) + b) ^ (total + key[total & 3])) & m
        total = total + 0x9E3779B9 & m
        b = b + (((a << 4 ^ a >> 5) + a) ^ (total + key[total >> 11 & 3])) & m
    return a.to_bytes(4, "big") + b.to_bytes(4, "big")


def real(number, text):
    """What a library says box number should give."""
    def cipher(algorithm, mode=None):
        return Cipher(algorithm, mode).encryptor().update

    return {
        1: lambda: cipher(algorithms.ChaCha20(gen.KEY, bytes(16)))(text),
        2: lambda: hashlib.md5(text).digest(),
        3: lambda: cipher(ARC4(gen.KEY[:16]))(text),
        4: lambda: cipher(algorithms.AES(gen.KEY[16:]), modes.ECB())(text + bytes(-len(text) % 16)),
        5: lambda: zlib.crc32(text).to_bytes(4, "big"),
        6: lambda: xtea(text),
        7: lambda: hashlib.sha256(text).digest(),
        8: lambda: hashlib.sha1(text).digest(),
    }[number]()


class Constants(unittest.TestCase):
    def test_references(self):
        known = xtea_block(bytes.fromhex("4142434445464748"), [0x00010203, 0x04050607, 0x08090A0B, 0x0C0D0E0F])
        self.assertEqual(known.hex(), "497df3d072612cb5")
        self.assertEqual(gen.aes_encrypt(b"sixteen letters!", gen.standard_sbox()), real(4, b"sixteen letters!"))

    def test_every_box_is_real_except_the_fourth(self):
        jobs = [(t, n, text) for t in COMMANDS for n in range(1, 9) for text in (TEXTS if t != "windows-x64" else TEXTS[1:7])]
        with ThreadPoolExecutor(6) as pool:
            for (target, number, text), (status, out) in zip(jobs, pool.map(lambda j: box(*j), jobs)):
                with self.subTest(target, box=number, length=len(text)):
                    self.assertEqual(status, 0)
                    want = real(number, text.encode())
                    if number == 4:
                        self.assertNotEqual(out.strip(), want.hex())
                        want = gen.aes_encrypt(text.encode(), gen.altered_sbox())
                    self.assertEqual(out.strip(), want.hex())

    def test_bad_arguments(self):
        for target in COMMANDS:
            for number, *text in (["0", "a"], ["9", "a"], ["12", "a"], ["1"], ["1", ""], ["1", "x" * 177]):
                with self.subTest(target, box=number):
                    status, out = box(target, number, *text)
                    self.assertEqual(status, 2)
                    self.assertIn("usage", out)

    def test_only_two_entries_of_one_table_are_altered(self):
        real_box = gen.standard_sbox()
        self.assertEqual(sorted(real_box), list(range(256)))
        a, b = gen.SWAP
        for target, command in COMMANDS.items():
            with self.subTest(target):
                self.assertEqual(solve.altered(command[-1]), {a: real_box[b], b: real_box[a]})

    def test_real_aes_cannot_read_any_block_of_the_message(self):
        secret = bytes.fromhex((OUT / "message.txt").read_text())
        plain = Cipher(algorithms.AES(gen.KEY[16:]), modes.ECB()).decryptor().update(secret)
        padded = gen.MESSAGE.encode().ljust(len(secret), b"\0")
        for at in range(0, len(secret), 16):
            self.assertNotEqual(plain[at : at + 16], padded[at : at + 16])

    def test_walkthrough_decrypts_the_message(self):
        script = next(s for s in re.findall(r"```python\n(.*?)```", WALKTHROUGH, re.S) if "undo" in s)
        with tempfile.TemporaryDirectory() as d, zipfile.ZipFile(ZIPS / "constants-linux-x64.zip") as z:
            z.extractall(d)
            Path(d, "decrypt.py").write_text(script)
            p = subprocess.run([sys.executable, "decrypt.py", "constants/constants", "constants/message.txt"],
                               cwd=d, capture_output=True, text=True, timeout=50)
        self.assertEqual(p.stdout, gen.MESSAGE + "\n", p.stderr)
        self.assertIn(gen.MESSAGE, WALKTHROUGH)

    def test_walkthrough_table(self):
        data = (OUT / "linux-x64" / "constants").read_bytes()
        rows = re.findall(r"\| (\d) \| `(0x\w+)` \| .*? \| (.*?) \| `([\w-]+)` \|", WALKTHROUGH)
        self.assertEqual([name for *_, name in rows], gen.NAMES)
        listed = tomllib.loads((HERE / "build.toml").read_text())["answers"][0]["text"]
        self.assertEqual(listed.split(), gen.NAMES)
        choices = re.findall(r"`([\w-]+)`", (HERE / "page.toml").read_text().split("between them:")[1].split("\n")[0])
        self.assertLess(set(gen.NAMES), set(choices))
        self.assertEqual(len(choices), 13)
        relocations = subprocess.run(["readelf", "-rW", str(OUT / "linux-x64" / "constants")],
                                     capture_output=True, text=True, check=True).stdout
        starts = [int(a, 16) for a in re.findall(r"^0+4d[6-9]\w .* (\w+)$", relocations, re.M)]
        self.assertEqual(starts, [int(address, 16) for _, address, *_ in rows])
        ends = {a: min([b for b in starts if b > a], default=a + 0x310) for a in starts}
        for number, address, clue, _ in rows:
            at = int(address, 16)
            body = data[at : ends[at]]
            for value in re.findall(r"`(0x\w{8})`", clue):
                with self.subTest(box=number, value=value):
                    raw = int(value, 16).to_bytes(4, "little")
                    self.assertIn(raw, body if value not in ("0xd76aa478", "0x428a2f98") else data)
        self.assertEqual(data[0x3380:0x33A0], gen.KEY)
        self.assertEqual(data[0x33A0:0x33B0], gen.KEY[16:])
        self.assertEqual(data[0x3160:0x3260], bytes(gen.altered_sbox()))

    def test_downloads_give_nothing_away(self):
        for path in ZIPS.glob("*.zip"):
            with zipfile.ZipFile(path) as z:
                self.assertEqual(len(z.namelist()), 2)
                data = b"".join(map(z.read, z.namelist())).lower()
            for word in ("chacha", "aes128", "sha256", "xtea", "pangolin", "sbox", "/home/", "/root/"):
                with self.subTest(path.name, word=word):
                    self.assertNotIn(word.encode(), data)

    def test_mac_signature(self):
        self.assertEqual(problems(COMMANDS["macos-arm64"][0]), [])


if __name__ == "__main__":
    unittest.main()
