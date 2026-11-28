#!/usr/bin/env python3
"""The scratch copy `./study.sh <name>` makes of an example that was split into a crate (see split_meta.py).

    python3 study_crate.py <cookbook root> <example name> <destination> [--blank]

The copy is renamed `<name>_mine`, loses its [package.metadata.cookbook] table (so no tool lists it) and gets an empty
[workspace] table (so it builds on its own, outside the cookbook's workspace). Dependencies written `workspace = true`
are replaced by the cookbook workspace's own entry, with the crate's extra keys (features, optional) merged in.

--blank: every function body in src/ becomes `todo!()`, except in the files that are the specification: lib.rs and
main.rs, checks.rs, anything under a checks/ or corpus/ folder, the files the table's `study_keep` names, and every
`#[cfg(test)]` module. tests/ is kept as it is. A `const fn` and a function returning `impl Trait` keep their bodies,
because `todo!()` cannot stand in for them. Then make the tests pass again.
"""
import pathlib, re, shutil, sys, tomllib

import split_meta

DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def toml_value(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(v)
    if isinstance(v, str):
        return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if isinstance(v, list):
        return "[" + ", ".join(toml_value(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{k} = {toml_value(x)}" for k, x in v.items()) + " }"
    raise TypeError(f"cannot write {v!r} as TOML")


def resolve_workspace_deps(manifest, workspace_manifest):
    """The text of `manifest` with every `workspace = true` dependency written out from `workspace_manifest`."""
    text = manifest
    data = tomllib.loads(manifest)
    shared = tomllib.loads(workspace_manifest).get("workspace", {}).get("dependencies", {})
    for table in DEP_TABLES:
        for name, spec in data.get(table, {}).items():
            if not (isinstance(spec, dict) and spec.get("workspace") is True):
                continue
            if name not in shared:
                raise SystemExit(f"{name} says workspace = true, but the cookbook's [workspace.dependencies] has no {name}")
            base = shared[name]
            full = {"version": base} if isinstance(base, str) else dict(base)
            for k, v in spec.items():
                if k == "features":
                    full["features"] = list(dict.fromkeys(full.get("features", []) + v))
                elif k != "workspace":
                    full[k] = v
            line = f"{name} = {toml_value(full)}"
            # `name = { workspace = true, ... }` or `name.workspace = true` (with optional `name.features = [...]` lines)
            pattern = re.compile(r"(?m)^%s\s*=\s*\{[^}\n]*\}[^\n]*$" % re.escape(name))
            if pattern.search(text):
                text = pattern.sub(line, text, count=1)
            else:
                dotted = re.compile(r"(?m)^%s\.[\w-]+\s*=.*\n?" % re.escape(name))
                first = dotted.search(text)
                if not first:
                    raise SystemExit(f"could not find how {name} is written in Cargo.toml")
                text = text[:first.start()] + line + "\n" + dotted.sub("", text[first.start():])
    assert tomllib.loads(text)  # still valid
    return text


def blank_bodies(src):
    """`src` with the body of every `fn` outside `#[cfg(test)]` modules replaced by `todo!()`."""
    out, i, n = [], 0, len(src)
    skip_until = -1  # end of a #[cfg(test)] module: copied as it is

    def skip_literal(j):
        """If a string, char literal or comment starts at j, the index after it, else None."""
        if src.startswith("//", j):
            k = src.find("\n", j)
            return n if k < 0 else k
        if src.startswith("/*", j):
            depth, k = 1, j + 2
            while k < n and depth:
                if src.startswith("/*", k):
                    depth, k = depth + 1, k + 2
                elif src.startswith("*/", k):
                    depth, k = depth - 1, k + 2
                else:
                    k += 1
            return k
        m = re.compile(r'b?r(#*)"').match(src, j)
        if m and (j == 0 or not (src[j - 1].isalnum() or src[j - 1] == "_")):
            end = src.find('"' + m[1], m.end())
            return n if end < 0 else end + 1 + len(m[1])
        if src[j] == '"' or src.startswith('b"', j) and (j == 0 or not src[j - 1].isalnum()):
            k = j + (2 if src[j] == "b" else 1)
            while k < n and src[k] != '"':
                k += 2 if src[k] == "\\" else 1
            return k + 1
        if src[j] == "'":
            m = re.compile(r"'(\\.[^']*|[^\\'])'").match(src, j)
            if m:
                return m.end()
        return None

    def matching_brace(j):
        depth, k = 0, j
        while k < n:
            lit = skip_literal(k)
            if lit is not None:
                k = lit
                continue
            if src[k] == "{":
                depth += 1
            elif src[k] == "}":
                depth -= 1
                if depth == 0:
                    return k
            k += 1
        raise ValueError("unbalanced braces")

    fn_head = re.compile(r"\bfn\s+\w+")
    test_mod = re.compile(r"#\[cfg\(test\)\]\s*(pub(\([^)]*\))?\s+)?mod\s+\w+\s*\{")
    while i < n:
        lit = skip_literal(i)
        if lit is not None:
            out.append(src[i:lit])
            i = lit
            continue
        m = test_mod.match(src, i)
        if m:
            end = matching_brace(m.end() - 1)
            out.append(src[i:end + 1])
            i = end + 1
            continue
        m = fn_head.match(src, i)
        if m and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            # the body is the first `{` after the signature outside brackets; a `;` first means no body (trait item)
            k, depth, body = m.end(), 0, None
            while k < n:
                lit = skip_literal(k)
                if lit is not None:
                    k = lit
                    continue
                c = src[k]
                if c in "([":
                    depth += 1
                elif c in ")]":
                    depth -= 1
                elif c == ";" and depth == 0:
                    break
                elif c == "{" and depth == 0:
                    body = k
                    break
                k += 1
            if body is None:
                out.append(src[i:k])
                i = k
                continue
            # left as written: a const fn cannot call todo!(), and todo!() is no value of an `impl Trait` return type
            line_start = src.rfind("\n", 0, i) + 1
            if re.search(r"\bconst\s+(unsafe\s+)?$", src[line_start:i]) or re.search(r"->\s*impl\b", src[m.end():body]):
                end = matching_brace(body) + 1
                out.append(src[i:end])
                i = end
                continue
            out.append(src[i:body] + '{ todo!("write me") }')
            i = matching_brace(body) + 1
            continue
        out.append(src[i])
        i += 1
    return "".join(out)


def is_spec(rel, keep=()):
    """Files --blank leaves alone: what states what the code must do."""
    parts = rel.parts
    return (parts[0] != "src" or rel.name in ("lib.rs", "main.rs", "checks.rs", "mod.rs") or "corpus" in parts
            or "checks" in parts or rel.as_posix() in keep)


def scratch_copy(root, name, dst, blank=False):
    root, dst = pathlib.Path(root), pathlib.Path(dst)
    crates = split_meta.split_crates(root)
    if name not in crates:
        raise SystemExit(f"{name} is not an example split into a crate")
    crate = root / crates[name][1]
    if dst.exists():
        raise SystemExit(f"{dst} already exists: remove it first")
    shutil.copytree(crate, dst, ignore=shutil.ignore_patterns("target", "Cargo.lock"))
    manifest = (dst / "Cargo.toml").read_text()
    manifest = resolve_workspace_deps(manifest, (root / "Cargo.toml").read_text())
    manifest = re.sub(r'(?m)^name = "[^"]*"', f'name = "{name}_mine"', manifest, count=1)
    # no cookbook table: the copy is not a split example; an empty [workspace]: it is not a member of the cookbook's
    manifest = re.sub(r"(?ms)^\[package\.metadata\.cookbook\].*?(?=^\[|\Z)", "", manifest).rstrip() + "\n\n[workspace]\n"
    (dst / "Cargo.toml").write_text(f"# SCRATCH COPY of {crates[name][1]}: edit freely. The original is untouched.\n" + manifest)
    blanked = []
    if blank:
        keep = set(split_meta.metadata(crate).get("study_keep", []))
        for f in sorted(dst.rglob("*.rs")):
            rel = f.relative_to(dst)
            if not is_spec(rel, keep):
                f.write_text(blank_bodies(f.read_text()))
                blanked.append(str(rel))
    return blanked


if __name__ == "__main__":
    root, name, dst = sys.argv[1:4]
    blanked = scratch_copy(root, name, dst, "--blank" in sys.argv[4:])
    if blanked:
        print("bodies left for you to write (todo!()):", ", ".join(blanked))
