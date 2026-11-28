# Splitting a long Cookbook example into a crate

This guide is for agents who split a long single-file example into a crate, or a long file inside a crate into several
files. The pilot was `examples/capstones/toy_language_interpreter.rs` (3,836 lines). It became
`cookbook/crates/cb-toy-language-interpreter/`. Copy that crate's shape.

Two rules matter more than the rest:

1. **Behaviour stays identical.** The same checks pass. `cargo run` prints the same output, apart from timings. Moving
   code must not change any logic. A clippy fix is fine when it changes no behaviour.
2. **Every address stays the same.** The page id, the old example name in the indexes and paths, and the links from
   series and tracks all keep working.

## 0. When not to split, and what to split into

Split a file only when it is long **and** has parts a reader would want to read one at a time. Leave it as one file when:

- it is under about 800 lines, or one idea that reads top to bottom (a single algorithm with its checks);
- most of its length is one table or one test corpus (cutting it gives one big file and some crumbs);
- the split would leave modules that each need most of the others (a tangle is harder to read than one file).

What a long file becomes depends on what it is:

- **One program in stages** (an interpreter, a database, a server): one crate, one module per stage. This guide.
- **A collection of separate topics** (a "tour" of unrelated APIs, a set of interview questions, a zoo of small
  algorithms): **one example file per topic**, each with its own header, in the same chapter. Not a crate: topics that
  never call each other gain nothing from a crate. Each new file gets its own page through `outline.json` (new page
  ids, so check that nothing links the old page id, or keep the old file as the first topic under the old name).

**Header numbers for new topic files.** Every example file's first line is `//! RECIPE NN (category): title` (or
`CAPSTONE NN`). `layout.py` makes the number the example's id (`r2101`, `c16`) in INDEX.md, so each number must be
used once. Keep the old file's number on the topic that keeps the old name. Give every other new file a number from
its chapter's range below (no existing file uses a number above 1213, so the ranges are free):

| Chapter | Numbers |
|---|---|
| `language` | 2100 to 2199 |
| `std_tour` | 2200 to 2299 |
| `crate_tour` | 2300 to 2399 |
| `unsafe_ffi` | 2400 to 2499 |
| `memory` | 2500 to 2599 |
| `errors` | 2600 to 2699 |
| `patterns` | 2700 to 2799 |
| `concurrency` | 2800 to 2899 |
| `async` | 2900 to 2999 |
| `data_structures` | 3000 to 3099 |
| `algorithms` | 3100 to 3199 |
| `math_science` | 3200 to 3299 |
| `graphics` | 3300 to 3399 |
| `compilers_runtimes` | 3400 to 3499 |
| `text_and_parsing` | 3500 to 3599 |
| `encoding_compression` | 3600 to 3699 |
| `cryptography` | 3700 to 3799 |
| `networking` | 3800 to 3899 |
| `web` | 3900 to 3999 |
| `os_and_storage` | 4000 to 4099 |
| `database` | 4100 to 4199 |
| `microservices` | 4200 to 4299 |
| `distributed` | 4300 to 4399 |
| `search_vectors` | 4400 to 4499 |
| `hpc` | 4500 to 4599 |
| `perf` | 4600 to 4699 |
| `interview` | 4700 to 4799 |
| `dev_tools` | 4800 to 4899 |
| `capstones` | 4900 to 4999 |

So that two agents in one chapter never pick the same number, the lead gives each agent a block of ten inside its
chapter's range in the brief (for example `algorithms` 3110 to 3119 to the second agent working in `algorithms`). With
no block named, take the first ten of the range and say so in your report. `python3 index.py` stops with an error
naming both files if two examples share a number, so the lead's merge run catches any clash. A split *crate* keeps
the old file's number and needs no new one.

## 1. Naming

| What | Rule | Pilot |
|---|---|---|
| Folder | `cookbook/crates/cb-<stem with - for _>/` | `crates/cb-toy-language-interpreter/` |
| Package | the folder's name | `cb-toy-language-interpreter` |
| Library | `[lib] name = "<old stem>"` | `toy_language_interpreter` |
| Binary | the default, `src/main.rs`, named after the package | `cargo run --release -p cb-toy-language-interpreter` |
| Page id | unchanged: the slug of the old stem | `toy-language-interpreter` |

Every split crate's `Cargo.toml` carries this table. The tools read it, so never leave it out:

```toml
[package.metadata.cookbook]
example = "toy_language_interpreter"   # the old file stem
chapter = "capstones"                  # the old examples/<chapter>/ folder
```

Two optional keys copy the old file's check.sh markers:

```toml
expect_exit = 1          # the file had //! EXPECT-EXIT: 1: check.sh expects the binary to exit with 1
overflow_checks = true   # the file had //! OVERFLOW-CHECKS (ray_tracer): check.sh runs the tests again with
                         # overflow checks on for this package only (--config profile.release.package.<pkg>.overflow-checks=true)
study_keep = ["src/demos.rs"]   # files outside src/checks/ that the checks need: ./study.sh --blank keeps them
```

`./study.sh <stem> --blank` keeps `lib.rs`, `main.rs`, `checks.rs`, everything under `src/checks/` and `src/corpus/`,
and the `study_keep` files, and blanks the rest. So put what states the behaviour (checks, scenarios, demos the checks
run) in `src/checks/`, or name it in `study_keep`.

`cookbook/split_meta.py` is the one reader of this table (tomllib, so any valid TOML works). Every tool goes through
it: `layout.py`, `index.py`, `paths.py`, `courses.py`, `check.sh`, `study.sh` and `tools/cookbook/code_pages.py`. An
incomplete table or an unknown key is an error, never a crate silently left out. `python3 split_meta.py` lists what
it sees; run it after you write the table.

Put `[package]` first, because `check.sh` takes the first `name =` line as the package name. Add a `description`,
because INDEX.md shows it.

**Dependencies.** A std-only file gets no `[dependencies]`. A file that uses crates (`mini_redis`: tokio,
parking_lot, crossbeam-channel; `typeahead_service`: axum, reqwest, serde, serde_json, tokio; `event_sourced_ledger`:
serde, serde_json, thiserror) lists exactly the crates its code names, copying the version **and features** from
`cookbook/Cargo.toml`'s `[dependencies]` line by line (for example
`tokio = { version = "1", features = ["rt-multi-thread", "macros", "sync", "time", "io-util", "net"] }`, trimmed to the
features the code needs, then `cargo build` to prove nothing is missing). Same version requirements mean `Cargo.lock`
gains no second copy of anything. Find the crates the file uses with
`python3 -c "import re,sys; sys.path.insert(0,'cookbook'); from layout import parse; print(parse('cookbook/examples/<ch>/<stem>.rs')['crates'])"`.
Async tests need `#[tokio::test]` (features `macros` and `rt`); a test that binds a port binds `127.0.0.1:0`.

## 2. Layout and size

Aim for **150 to 500 lines per file**. A file of 60 to 120 lines is fine when it is one clear idea (the pilot's
`bytecode.rs` and `driver.rs`). Never go over 500. Split by what a learner expects: one stage or concept per module,
named the usual way (`lexer`, `parser`, `ast`, `resolver`, `interp`, `vm`, `errors`, ...). The file's own
`// ====` banners are usually the right cut lines.

```text
crates/cb-<name>/
  Cargo.toml            the metadata table above
  README.md             what it is, how to run and test it, a reading-order table, what is public and why
  src/lib.rs            the file's //! header, the module list, the public API, the limit constants
  src/main.rs           the demo: what the old main() printed (only if the file had a main that printed)
  src/<stage>.rs        one per stage; unit tests at the bottom in #[cfg(test)] mod tests
  src/corpus/           data both the binary and the tests use (hand-written cases, generators), if any
  src/checks.rs         the checks, only if the binary must still run them (see section 4)
  tests/<topic>.rs      integration tests: one #[test] per check, plus the public API used the way a reader would
```

## 3. The header in src/lib.rs

Copy the old file's `//!` header **verbatim** to the top of `src/lib.rs`. That covers the `RECIPE`/`CAPSTONE NN (cat):`
line, `LEVEL:`, `Use in:`, `COMMON USES:`, the notes and the `Read:` links. Then make these changes and no others:

- Change `Run: cargo run --release --example <stem>` to `Run: cargo run --release -p cb-<name>`.
- Drop the `#![allow(dead_code)]`. A crate warns about dead code, so if something is dead, find out why. In the pilot
  nothing was dead.
- After the header, add ordinary `//` comments, not `//!`. `header_of` in `tools/cookbook/code_pages.py` stops at the
  first line that is not `//!`, `#![` or blank. Anything you add inside the header ends up in the page's text the next
  time the converter runs.

The tools read this header: `layout.parse` (INDEX.md, the chapter READMEs) reads the first 60 lines, `paths.py`
reads the first **12** (the `LEVEL:` line must be among them) and `code_pages.read_notes` (the page text) reads the
whole `//!` block.

`rustfmt` sorts `mod` lines alphabetically. So write the reading order as a comment above the list, and put a short
`//` comment at the end of each `mod` line.

## 4. Tests and the binary

The single file proved itself by running `main()`: asserts, then a printed report. Two cases:

- **The page tells readers to `cargo run` it, and the report counts what the checks did.** In the pilot, these were
  lines like "34 programs on the tree-walker" and "300 generated programs (8607 lines)". Then the binary must still run
  the checks. Put them in `src/checks.rs` as `pub fn`s in the library. Each returns its counts and panics with the old
  message on failure. `src/main.rs` calls them and prints the same lines. `tests/checks.rs` has one `#[test]` for each.
  Data both sides need (the case tables, the random-program generator) goes in `src/corpus/`.
- **Otherwise**, move the asserts straight into `tests/*.rs`. The binary keeps only the demo, or goes away if the old
  `main` only checked things.

Either way:

- Add a few unit tests at the bottom of the stage modules (`#[cfg(test)] mod tests { use super::*; ... }`). Test
  behaviour the header promises, such as "nested comments", "panic-mode recovery reports every bad statement" or
  "classes are unsupported in the VM". The pilot added 12. New tests add checks. Never drop an old one.
- If `main` ran on a big thread (`stack_size`), export the size as a `pub const` and a helper. Integration tests need
  it too. The pilot uses `INTERPRETER_STACK` and `on_interpreter_stack(f)`, which re-raises a panic so a failed check
  fails its test.
- The binary keeps the old exit behaviour. In the pilot, a panic on the interpreter thread still exits with code 1.

## 5. Visibility

- Modules are private (`mod lexer;`). Only what `main.rs` and `tests/` use is `pub`, re-exported from `lib.rs`
  (`pub use driver::{run_source, Backend, Outcome};`). In the pilot that was `checks` and `corpus` (both `pub mod`),
  the limit constants and `Diag`.
- An item used by another module is `pub(crate)`. Everything else stays private. That includes fields and methods: make
  one `pub(crate)` only when another module needs it.
- When another module builds a struct by naming all its fields, add a `pub(crate) fn new(...)` instead of opening the
  fields. The pilot does this for `Parser::new(toks)` and `Resolver::new()`.
- Never put a private type in a `pub` signature. When the binary needs only part of an internal function, add a narrow
  `pub` wrapper. The pilot's `diagnose(src)` returns just the diagnostics of `front_end`, so the AST stays private.
- Shared aliases go where their type lives. In the pilot, `Ev<X> = Result<X, RtErr>` moved to `errors.rs` so the VM
  does not import it from the interpreter.
- Imports go in two groups: `std` first, then `crate::`. Merge them (`use crate::ast::{Expr, Stmt};`) and run `rustfmt`.
- Keep the module graph a chain: each stage uses only stages before it. Types that several stages share go in the
  earliest module that needs them. In the pilot, `Env`, `NativeFn`, `VmClosure` and `Upv` moved into `value.rs`, so
  `value` no longer imports `interp`, `natives` or `bytecode`'s closures. A cycle that is in the domain may stay, and
  the README says why (the pilot's `value` <-> `bytecode`: constants are values, a closure holds compiled code). List
  the edges with
  `cd src && for f in *.rs */*.rs; do echo "$f: $(grep -oE 'crate::[a-z_]+' $f | sort -u | tr '\n' ' ')"; done`.

## 6. How to cut it (mechanics that worked)

1. Copy the old file to your folder (`original.rs`). Build and run it, and save the output (`before.out`).
2. Write a small script that slices `original.rs` by line ranges into the module files. It adds each module's `//!`
   doc (from the banner and the header's pipeline notes) and the `std` imports the module's text needs. It marks every
   top-level item `pub(crate)` for now. The pilot's script is `split1-out/split.py` in the scratchpad.
3. Build with `--message-format=json` and fix errors in a loop. For "cannot find X", add `use crate::<module>::X`
   (map each name to the module that defines it). For private field or method errors (E0616, E0451, E0624), make that
   field or method `pub(crate)`. The pilot's loop is `split1-out/fix.py`. `use` errors (E0432) stop rustc early, so fix
   them by hand first.
4. Then narrow the visibility: a top-level `pub(crate)` item whose name no other file mentions becomes private again.
5. Move the old `main` and its helpers to `src/main.rs`, and the checks to `src/checks.rs` or `tests/`.
6. Run `rustfmt --edition 2024 src/lib.rs src/main.rs tests/*.rs` and `cargo clippy -p <crate> --all-targets -- -D warnings`.
7. Run `cargo run --release -p <crate>` and diff its output against `before.out`. Normalise the timing lines first:

   ```sh
   norm() { sed -E 's/tree-walk [0-9.]+[µm]?s, bytecode VM [0-9.]+[µm]?s \([0-9.]+x\)/T/; s/passed in [0-9.]+[µm]?s/T/' "$1"; }
   diff <(norm before.out) <(norm after.out) && echo IDENTICAL
   ```

   The pilot's patterns are shown. Adapt them to the timing lines of your file.

## 7. What to update

Search first: `git grep -n "<stem>"` and `git grep -n "<stem>.rs"`. Then go through this list.

| Where | What to do |
|---|---|
| `cookbook/examples/<chapter>/<stem>.rs` | `git rm` it. |
| `cookbook/Cargo.toml`, `Cargo.lock` | Run `python3 gen_manifest.py` locally so cargo builds, but **do not stage either file** (see "Working in parallel"). |
| `tools/cookbook/outline.json` | **Do not edit it.** Put the change in your report for the lead: the recipe entry `"examples/<chapter>/<stem>.rs"` becomes `"crates/cb-<name>"` (under `recipes`, never `crates`, or a second page appears), or, for a collection split, the new files' entries in order. |
| `content/cookbook/<subject>/<page>.toml` | Replace `code = [...]` with the crate's files, in the order `code_pages.crate_files` gives: `src/lib.rs`, `src/main.rs`, `README.md`, `Cargo.toml`, then the files in the order the README names them (write the README's reading-order table first, stages before checks), then the rest by path. Generate the list, don't type it (snippet below). Keep `kind` and the page text. Pages are hand-edited after conversion, so never re-run the converter just for this. |
| `content/cookbook/lessons/<subject>/<page>.toml` | For each `walkthrough` block, set `file =` to the new file that holds those lines, using the full `crates/cb-<name>/src/x.rs` path from `code`, and recompute `lines = "a-b"` in that file. The loader rejects a `file` that is not in `code`, and a range past the file's end. Check each `compare` block that quotes the old code. |
| `content/series/*.toml` | A `source = "examples/.../<stem>.rs"` field becomes the path, inside `cookbook/`, of the new file that holds the item the note is about: `source = "crates/cb-mini-async-runtime/src/mpsc.rs"`, never the crate folder. |
| `content/tracks/*/problems/*/problem.toml` | `[[cookbook]] page =` uses the page id, which does not change. Fix only notes that mention the old file by path. |
| INDEX.md, `examples/<chapter>/README.md`, `paths/**`, `courses/**`, `cookbook/crates/README.md` | Generated or shared: **the lead updates them** after merging (see "Working in parallel"). You may run `python3 index.py` to look, then `git checkout` the results. |
| `cookbook/check.sh`, `study.sh` | Nothing to change. check.sh runs `cargo test --release -p` for every crate, and builds and runs the binary of every split crate (`expect_exit`, `overflow_checks`). `./study.sh <stem> [--blank]` copies a split crate to `examples/scratch/<stem>_mine/` (`study_crate.py`): it builds on its own, `workspace = true` dependencies are written out from the cookbook workspace, and `--blank` turns the stage modules' function bodies into `todo!()`. Try `./study.sh <stem> --blank` and `cargo test --no-run --manifest-path examples/scratch/<stem>_mine/Cargo.toml --target-dir target`: it must compile. Then delete `examples/scratch/`. |
| READMEs and docs that link the old path | Point them at the crate folder. Leave historical records alone (for example "lines read" in `docs/rust-practice/BUILD_YOUR_OWN.md`). |

The page's `code` list:

```sh
python3 -c "import sys, pathlib; sys.path.insert(0, 'tools/cookbook'); import code_pages; \
print('code = [' + ', '.join(f'\"{f}\"' for f in code_pages.crate_files(pathlib.Path('cookbook'), 'cb-<name>')) + ']')"
```

### Working in parallel

Several agents split files at the same time, on separate worktrees. Some files are shared, and an edit to them from
every agent conflicts on every merge. So:

- **Agents edit only** their crate or new files, the deletion of their example, their own page TOML
  (`content/cookbook/...`), their lesson, series and track lines, and docs that name their file.
- **Agents never edit** `tools/cookbook/outline.json`, `cookbook/crates/README.md`, `cookbook/Cargo.lock`,
  `cookbook/INDEX.md`, `cookbook/Cargo.toml` or the generated `*.md` (`examples/*/README.md`, `paths/**`,
  `courses/**`, `examples/interview/QUESTIONS.md`). To build locally you may run `python3 gen_manifest.py` (cargo
  needs it once the example is deleted), but run `git checkout cookbook/Cargo.toml cookbook/Cargo.lock` before you
  `git add`: nothing of these files may be staged.
- **Agents list the edits those files need in their report**, for the lead to make: the `outline.json` entry, the line
  for `crates/README.md`, the header numbers they used, and any new dependency.
- **The lead merges** the branches, makes the `outline.json` and `crates/README.md` edits from the reports, then
  once: `cd cookbook && python3 gen_manifest.py && python3 index.py`, lets cargo rewrite `Cargo.lock` with one
  `cargo build`, and stages all of them together. The generated files were regenerated once with the pilot, so the lead's run shows only the merged
  changes; no delta method is needed.

## 8. Splitting a long file inside an existing crate

Example: `crates/cb-compiler/src/sema/check.rs`, 2,401 lines. It holds one `Checker<'m>` struct and one big
`impl Checker<'_>`.

- **Turn the file into a folder module, in the crate's own style.** cb-compiler uses `mod.rs` files (`sema/mod.rs`,
  `syntax/mod.rs`), so make `sema/check/mod.rs`. The path `sema::check` stays the same, so nothing outside the module
  changes.
- **Keep in `mod.rs`** lines 1 to 148: the shared types (`FnSig`, `LocalInfo`, `Scope`, `LoopCtx`, `Why`), the
  `Checker` struct, the entry point `run` and the helpers `peel` and `plural`, plus `erase_vars` (line 2396 on).
- **Cut at check.rs's own banners**, one child file per banner, each with its own `impl Checker<'_> { ... }` block
  (Rust allows any number). Check the line numbers again before you cut:

  | File | Banner (line) | Holds |
  |---|---|---|
  | `driver.rs` | driver (149) | `check_bodies` to `finish`, `check_main`, `check_const_cycles`, `warn_unused_items` (to 489) |
  | `scopes.rs` | scopes and locals (490) | `push_scope`, `pop_scope`, `new_local`, `scope_insert`, `lookup_local`, ... (to 619) |
  | `unification.rs` | unification helpers (620) | `fresh`, `shallow`, `demand`, `fresh_args`, ... (to 714) |
  | `blocks.rs` | blocks and statements (715) | `check_block`, the statements, `check_let` (to 850) |
  | `expr.rs` | expressions (851) | `check_expr`, the big dispatcher (853 to about 1110) |
  | `control.rs` | still expressions | `needs_annotation`, `outside_loop`, `check_break`, `check_if`, `check_match`, `check_unary`, `binary_ty` (about 1111 to 1378): the expressions banner alone is 528 lines, over the limit |
  | `names.rs` | names (1379) | `unresolved`, `check_name`, `instantiate`, `check_variant_value` (to 1604) |
  | `calls.rs` | calls (1605) | `check_args`, `check_call`, `check_variant_ctor`, `check_method`, `check_builtin` (to 1965) |
  | `places.rs` | places and assignment (1966) | `check_place`, `place_inner`, `invalid_target`, `check_assign` (to 2130) |
  | `fields.rs` | structs and fields (2131) | `check_field`, `field_of`, `check_struct_lit` (to 2395) |

  `check_expr` and `check_block` call almost everything and almost everything calls them back: that recursion is the
  checker's shape, not a tangle, so it stays.
- **Privacy.** A child module sees its parent's private items, so `Checker`'s fields need no change when its methods
  move into `check/*.rs`. Methods are different. `sema/pattern.rs`, a sibling of `check`, has its own
  `impl Checker` and calls `demand`, `shallow`, `fresh`, `fresh_args`, `new_local` and `resolve_variant`, which are
  `pub(super)` (visible in `sema`) today. Moved one level down, `pub(super)` would mean "visible in `check`" and
  pattern.rs would stop compiling. Write those six as **`pub(in crate::sema)`**: the same reach as before. The other
  `pub(super)` methods (`check_expr`, `check_block`, `push_scope`, `pop_scope`, `scope_insert`, `lookup_local`) and any
  method called only from a sibling file inside `check/` become `pub(super)`. Don't widen anything else.
  Find pattern.rs's calls with `grep -on 'self\.[a-z_]*(' crates/cb-compiler/src/sema/pattern.rs | sort -u`.
- **Update** the page's `code` list in `content/cookbook/compilers/cb-compiler.toml`: replace
  `crates/cb-compiler/src/sema/check.rs` with the new files, in `crate_files` order. Also update the file list in its
  "What is in it" section (the ```text block). Then fix `crates/cb-compiler/docs/ARCHITECTURE.md` (it names
  `src/sema/check.rs`), `cookbook/practice/crate_cb-compiler.md`, and any walkthrough, series `source` or note that
  names the file.
- **Prove it:** `cargo test --release -p cb-compiler` (it has golden UI tests: they must pass without `BLESS=1`), clippy
  with `-D warnings`, and the same page and e2e checks as below.

## 9. The code viewer

`web/src/pages/cookbook/CodeViewer.tsx` shows a project of more than one file as a tree. It groups files by folder and
sorts the folders by name, so the root (`README.md`, `Cargo.toml`) comes first, then `src`, `src/<sub>` and `tests`.
Inside a folder, files keep their order in `code`, which follows the README's reading order: so in `src/` the
stages come in pipeline order and `checks.rs` comes after them. The first file in `code` (`src/lib.rs`) opens first.
`crates/cb-<name>/` is removed from every path because all the files share it (`attach_code` in
`crates/content/src/cookbook.rs`). On a page whose `kind` is not `project`, the viewer folds the opening `//!` notes,
because the page already shows them. A split example keeps its kind (`capstone`, `recipe`), so `lib.rs` opens at the
module list. At 390 px the fold button's label ("Show the file's opening notes, lines 1 to 32") runs past
the right edge of the code area. That is the viewer's own control on every page, not page content; leave it to a
viewer change.

## 10. The checks to run and report

Use your own target folder, database and port. Every cargo command that may reach a database gets both overrides.

```sh
S=<scratchpad>; DB=postgres://anneal:anneal@127.0.0.1:55439/<yours>
CFG=(--config "env.DATABASE_URL.value=\"$DB\"" --config "env.ANNEAL_DATABASE_URL.value=\"$DB\"")
export CARGO_TARGET_DIR=$S/target-<yours>

# the crate
(cd cookbook && cargo run --release -j 2 -p cb-<name> > $S/after.out)    # diff against before.out, as in section 6
(cd cookbook && cargo test --release -j 2 -p cb-<name>)
(cd cookbook && cargo clippy -j 2 -p cb-<name> --all-targets -- -D warnings)
(cd cookbook && CARGO_BUILD_JOBS=2 CHECK_LOG_DIR=$S/<logs> ./check.sh)      # every example and crate

# content and tools
cargo "${CFG[@]}" build -j 2 --bin anneal --bin anneal-api && $CARGO_TARGET_DIR/debug/anneal validate
python3 -m unittest discover -s tools/cookbook -p 'test_*.py'
cargo "${CFG[@]}" test -j 2 -p anneal-content
cargo "${CFG[@]}" test -j 2 -p anneal-api --test series

# the page in a browser (build web/ first: pnpm install --frozen-lockfile --prefer-offline && pnpm build)
ANNEAL_MODEL=$HOME/.cache/anneal/models/bge-small-en-v1.5 ANNEAL_DATABASE_URL=$DB ANNEAL_SANDBOX=host \
  ANNEAL_ADDR=127.0.0.1:<port> ANNEAL_WEB_DIST=web/dist $CARGO_TARGET_DIR/debug/anneal-api &
(cd web && E2E_CHROME=1 E2E_BASE_URL=http://127.0.0.1:<port> pnpm exec playwright test e2e/cookbook.spec.ts \
  -g "Every cookbook page renders with its code" --output=$S/<pw>)
```

Then open `/cookbook/p/<page-id>` at 1440 and 390 px wide, in dark and light, and check four things. The tree shows
the project, the root files come first, `lib.rs` opens first, and the page does not scroll sideways. A Playwright
script that takes the four screenshots is in the pilot's folder (`split1-out/shots.mjs`).

Also run the tool tests: `cd cookbook && python3 -m unittest test_split_meta` (the shared reader, layout, study.sh's
copy and `--blank`, and index.py, paths.py and courses.py run on a copy of the cookbook).

Before you report, `git add` the crate, the deletion and every edited file except the shared ones in "Working in
parallel". Do not commit unless you were asked to.
