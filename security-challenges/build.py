#!/usr/bin/env python3
"""Build one challenge for every system and pack what the player downloads.

    python3 build.py boss1

Needs gcc (with the 32-bit libraries), aarch64-linux-gnu-gcc, both mingw-w64 compilers and, for
macOS, `pip install ziglang`. Work files go to .build/, which git ignores. Only the zips,
challenge.toml and walkthrough.md are written to content/security.
"""
import hashlib
import importlib.util
import os
import re
import subprocess
import sys
import tomllib
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# mingw's strip writes the time into the file otherwise, and the same source should give the same zip.
os.environ["SOURCE_DATE_EPOCH"] = "1798761600"

HERE = Path(__file__).resolve().parent
CONTENT = HERE.parent / "content" / "security"
ZIG = os.environ.get("ZIG", f"{sys.executable} -m ziglang").split()

# zig's own linker packs its C++ library into the file and leaves rubbish in a symbol table, so C++
# programs for the Mac are linked by LLVM's linker against the library that macOS has.
LLD = os.environ.get("LLD", "ld64.lld-18")
LIBCXX = """--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '/usr/lib/libc++.1.dylib'
exports:
  - targets: [ x86_64-macos, arm64-macos ]
    symbols: [ __Znwm, __ZdlPvm, __ZTVN10__cxxabiv117__class_type_infoE,
               __ZTVN10__cxxabiv120__si_class_type_infoE ]
...
"""

RUST = os.environ.get("RUSTC", "rustc +1.101.0").split()
RUST_TARGETS = {  # our name: (Rust's name, what links it)
    "linux-x64": ("x86_64-unknown-linux-gnu", "gcc"),
    "linux-arm64": ("aarch64-unknown-linux-gnu", "aarch64-linux-gnu-gcc"),
    "windows-x64": ("x86_64-pc-windows-gnu", "x86_64-w64-mingw32-gcc"),
}

# name: (os, arch, format, compiler, strip command, flags)
CXX = {"gcc": "g++", "aarch64-linux-gnu-gcc": "aarch64-linux-gnu-g++", "cc": "c++",
       "x86_64-w64-mingw32-gcc": "x86_64-w64-mingw32-g++", "i686-w64-mingw32-gcc": "i686-w64-mingw32-g++"}
ELF = ["-fcf-protection=none"]
PE = ["-static-libgcc", "-Wl,--no-insert-timestamp", "-fcf-protection=none"]
# Clang would otherwise unroll small loops and fold the tables into plain comparisons, which gives the answer away.
MAC = ["-fno-sanitize=all", "-fno-unroll-loops"]
TARGETS = {
    "linux-x64": ("linux", "x64", "ELF", ["gcc"], ["strip"], ELF),
    "linux-x86": ("linux", "x86", "ELF", ["gcc", "-m32"], ["strip"], ELF),
    "linux-arm64": ("linux", "arm64", "ELF", ["aarch64-linux-gnu-gcc"], ["aarch64-linux-gnu-strip"], []),
    "windows-x64": ("windows", "x64", "PE", ["x86_64-w64-mingw32-gcc"], ["x86_64-w64-mingw32-strip"], PE),
    "windows-x86": ("windows", "x86", "PE", ["i686-w64-mingw32-gcc"], ["i686-w64-mingw32-strip"], PE),
    "macos-arm64": ("macos", "arm64", "Mach-O", [*ZIG, "cc", "-target", "aarch64-macos.13.0"], None, MAC),
    "macos-x64": ("macos", "x64", "Mach-O", [*ZIG, "cc", "-target", "x86_64-macos.13.0"], None, MAC),
}


def link_mac_cxx(compile_command, sources, out, arch):
    """Compile with zig, link with LLVM's linker, keep no names of our own."""
    env = subprocess.run([*ZIG, "env"], capture_output=True, text=True, check=True).stdout
    system = Path(re.search(r'\.lib_dir = "(.*?)"', env)[1]) / "libc" / "darwin" / "libSystem.tbd"
    stubs = out.parent / "stubs"
    stubs.mkdir(exist_ok=True)
    # LLVM 18 doesn't know this newer architecture and refuses the whole list because of it.
    (stubs / "libSystem.tbd").write_text(re.sub(r"(,\s*)?arm64e\.x1-\w+", "", system.read_text()))
    (stubs / "libc++.tbd").write_text(LIBCXX)
    objects = []
    for source in sources:
        objects.append(stubs / f"{source.stem}.o")
        subprocess.run([*compile_command, "-c", "-o", str(objects[-1]), str(source)], check=True)
    subprocess.run([LLD, "-arch", arch, "-platform_version", "macos", "13.0", "13.0", "-x", "-S",
                    "-unexported_symbol", "_main", "-adhoc_codesign", *map(str, objects),
                    str(stubs / "libc++.tbd"), str(stubs / "libSystem.tbd"), "-o", str(out)], check=True)


def load_gen(challenge):
    spec = importlib.util.spec_from_file_location("gen", HERE / challenge / "gen.py")
    gen = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gen)
    return gen


def render(challenge, work):
    """Fill the @NAME@ constants in the sources from the challenge's gen.py."""
    values = load_gen(challenge).constants()
    for source in [*(HERE / challenge).glob("*.c"), *(HERE / challenge).glob("*.cpp"),
                   *(HERE / challenge).glob("*.rs"),
                   *(HERE / challenge).glob("give/*")]:
        text = re.sub(r"@(\w+)@", lambda m: values[m[1]], source.read_text())
        (work / source.name).write_text(text)


def compile_rust(target, build, work, out):
    triple, linker = RUST_TARGETS[target]
    flags = ["--target", triple, "-C", f"linker={linker}", f"--remap-path-prefix={work}/=",
             "-C", f"strip={'symbols' if build['stripped'] else 'debuginfo'}"]
    if target.startswith("windows"):
        flags += ["-C", "link-arg=-Wl,--no-insert-timestamp"]
    subprocess.run([*RUST, *build["flags"], *flags, "-o", str(out), str(work / build["sources"][0])], check=True)


def compile_one(job):
    target, build, work = job
    compiler, strip, extra = TARGETS[target][3:]
    cxx = any(s.endswith(".cpp") for s in build["sources"])
    if cxx:
        compiler = [CXX.get(word, word) for word in compiler]
    out = work / target / (build["name"] + (".exe" if target.startswith("windows") else ""))
    out.parent.mkdir(parents=True, exist_ok=True)
    if build["sources"][0].endswith(".rs"):
        compile_rust(target, build, work, out)
        return out
    flags = [*build["flags"], *extra, f"-ffile-prefix-map={work}=."]
    sources = [work / s for s in build["sources"]]
    if cxx and target.startswith("macos"):
        link_mac_cxx([*compiler, *flags], sources, out, {"arm64": "arm64", "x64": "x86_64"}[target[6:]])
        return out
    if build["stripped"] and strip is None:
        flags += ["-Wl,-x", "-Wl,-s"]
    subprocess.run([*compiler, *flags, "-o", str(out), *map(str, sources)], check=True)
    if build["stripped"] and strip:
        subprocess.run([*strip, str(out)], check=True)
    return out


def pack(path, files):
    """Same input, same zip: fixed dates and order."""
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data, mode in sorted(files):
            info = zipfile.ZipInfo(name, (2027, 1, 1, 0, 0, 0))
            info.external_attr = (0o100000 | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data)


def main(challenge):
    config = tomllib.loads((HERE / challenge / "build.toml").read_text())
    work = HERE / ".build" / challenge
    work.mkdir(parents=True, exist_ok=True)
    render(challenge, work)

    jobs = [(t, b, work) for b in config["builds"] for t in b.get("targets", TARGETS)]
    with ThreadPoolExecutor() as pool:
        outputs = dict(zip([(t, b["name"]) for t, b, _ in jobs], pool.map(compile_one, jobs)))

    files = CONTENT / "files" / challenge
    files.mkdir(parents=True, exist_ok=True)
    downloads = []
    for target, (system, arch, fmt, *_) in TARGETS.items():
        members = []
        for build in config["builds"]:
            if (target, build["name"]) in outputs:
                path = outputs[target, build["name"]]
                members.append((f"{challenge}/{path.name}", path.read_bytes(), 0o755))
        if not members:
            continue
        for name in config.get("give", []):
            members.append((f"{challenge}/{name}", (work / name).read_bytes(), 0o644))
        zipped = files / f"{challenge}-{target}.zip"
        pack(zipped, members)
        data = zipped.read_bytes()
        letters = "".join(sorted({b["letter"] for b in config["builds"]}))
        downloads.append(
            f'[[downloads]]\nfile = "{zipped.name}"\nbuild = "{letters}"\nos = "{system}"\narch = "{arch}"\n'
            f'format = "{fmt}"\nbytes = {len(data)}\nsha256 = "{hashlib.sha256(data).hexdigest()}"\n'
            f'tested = "{config["tested"][target]}"\n'
        )

    page = CONTENT / "challenges" / challenge / "challenge.toml"
    page.parent.mkdir(parents=True, exist_ok=True)
    head = (HERE / challenge / "page.toml").read_text()
    answers = []
    for a in config["answers"]:
        text = a["text"].strip()
        if text == "{code}":
            text = load_gen(challenge).code()
        if not a.get("case_sensitive"):
            text = text.lower()
        digest = hashlib.sha256(f"{a['salt']}:{text}".encode()).hexdigest()
        answers.append(
            f'[[answers]]\nid = "{a["id"]}"\nprompt = "{a["prompt"]}"\nexample = "{a["example"]}"\n'
            f'case_sensitive = {str(bool(a.get("case_sensitive"))).lower()}\nsalt = "{a["salt"]}"\nsha256 = ["{digest}"]\n'
        )
    page.write_text("\n".join([head.rstrip() + "\n", *downloads, *answers]))
    tomllib.loads(page.read_text())
    (page.parent / "walkthrough.md").write_text((HERE / challenge / "walkthrough.md").read_text())
    print(f"{challenge}: {len(downloads)} downloads, {sum(f.stat().st_size for f in files.iterdir()) // 1024} KB")


if __name__ == "__main__":
    for name in sys.argv[1:] or sorted(p.parent.name for p in HERE.glob("*/build.toml")):
        main(name)
