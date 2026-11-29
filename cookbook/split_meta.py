#!/usr/bin/env python3
"""Examples that were split into a crate under crates/. One reader for every tool (layout.py, index.py, paths.py,
courses.py, check.sh, study.sh and tools/cookbook/code_pages.py), so they all agree on which crates are split examples.

A split crate's Cargo.toml has this table; nothing else marks it:

    [package.metadata.cookbook]
    example = "toy_language_interpreter"   # the old file stem: the name the indexes, paths and the page keep
    chapter = "capstones"                  # the old examples/<chapter>/ folder
    expect_exit = 0                        # optional: the exit code the binary must end with (the file's EXPECT-EXIT)
    overflow_checks = false                # optional: check.sh also runs the tests with overflow checks on (OVERFLOW-CHECKS)
    study_keep = ["src/demos.rs"]          # optional: more files `./study.sh --blank` keeps (the checks need them)

Cargo.toml is read with tomllib, so any valid TOML works (comments, blank lines, single quotes, inline tables). A table
that is there but incomplete is an error, never a crate silently left out.

    python3 split_meta.py      prints one line per split crate: <example> <chapter> crates/<folder> <expect_exit> <overflow_checks>
"""
import pathlib, sys, tomllib


def metadata(crate):
    """The [package.metadata.cookbook] table of the crate folder `crate`, or None when it has none."""
    manifest = pathlib.Path(crate) / "Cargo.toml"
    data = tomllib.loads(manifest.read_text())
    table = data.get("package", {}).get("metadata", {}).get("cookbook")
    if table is None:
        return None
    missing = [k for k in ("example", "chapter") if not isinstance(table.get(k), str) or not table[k]]
    if missing:
        raise ValueError(f"{manifest}: [package.metadata.cookbook] needs {' and '.join(missing)}")
    exit_code = table.get("expect_exit", 0)
    # bool is an int in Python: `expect_exit = true` must not pass as exit code 1
    if type(exit_code) is not int or not isinstance(table.get("overflow_checks", False), bool):
        raise ValueError(f"{manifest}: expect_exit is a number and overflow_checks is true or false")
    unknown = set(table) - {"example", "chapter", "expect_exit", "overflow_checks", "study_keep"}
    if unknown:
        raise ValueError(f"{manifest}: [package.metadata.cookbook] has unknown keys {sorted(unknown)}")
    keep = table.get("study_keep", [])
    if not (isinstance(keep, list) and all(isinstance(p, str) for p in keep)):
        raise ValueError(f"{manifest}: study_keep is a list of paths inside the crate")
    gone = [p for p in keep if not (pathlib.Path(crate) / p).is_file()]
    if gone:
        raise ValueError(f"{manifest}: study_keep names files that do not exist: {gone}")
    return table


def split_crates(root="."):
    """{example name: (chapter, "crates/<folder>")} for every split crate under `root`/crates, in folder order."""
    root = pathlib.Path(root)
    out = {}
    for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
        table = metadata(manifest.parent)
        if table is None:
            continue
        name = table["example"]
        if name in out:
            raise ValueError(f"two crates claim the example {name!r}: {out[name][1]} and crates/{manifest.parent.name}")
        out[name] = (table["chapter"], f"crates/{manifest.parent.name}")
    return out


if __name__ == "__main__":
    root = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else pathlib.Path(__file__).parent
    for name, (chapter, crate) in split_crates(root).items():
        table = metadata(root / crate)
        print(name, chapter, crate, table.get("expect_exit", 0), str(table.get("overflow_checks", False)).lower())
