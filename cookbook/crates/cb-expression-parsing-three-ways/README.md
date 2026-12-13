# cb-expression-parsing-three-ways

One small expression language, parsed four ways: recursive descent, precedence climbing, Pratt and shunting-yard. The
four parsers read the same tokens and must build the same tree. The checks prove it on hand-written tables, on 5,000
generated expressions and on 20,000 mutated strings.

The language has integers, variables, `+ - * / %`, `**`, comparisons, `&& ||`, prefix `- !`, the ternary `c ? a : b`,
calls, indexing and member access. Errors come with a span and a caret line, and a program of `;`-separated statements
recovers after each bad one.

This was once a single 1,850-line example file. It is now a crate, with one module for each stage and one file for
each parser, so you can read one method at a time. The behaviour and the checks are the same as before. `src/lib.rs`
keeps the original header: the grammar, the four methods, the error and safety rules and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-expression-parsing-three-ways   # run every check, then print the comparison table
cargo test --release -p cb-expression-parsing-three-ways  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/token.rs` | Tokens and byte spans. |
| `src/diag.rs` | Diagnostics, and the renderer that prints the source line with a caret under the span. |
| `src/lexer.rs` | Source text to tokens. A bad character is a diagnostic, and lexing goes on. |
| `src/ast.rs` | The tree, the fully parenthesised printer, and the minimal-parenthesis printer the checks use as an oracle. |
| `src/parser/mod.rs` | What the four parsers share: the cursor, the depth guard, the postfix loop and the `Method` signature. |
| `src/parser/recursive_descent.rs` | Method (a): one function per grammar rule. |
| `src/parser/precedence_climbing.rs` | Method (b): one function and a precedence table. |
| `src/parser/pratt.rs` | Method (c): binding powers, with prefix, postfix and the ternary in one loop. |
| `src/parser/shunting_yard.rs` | Method (d): an operator stack that emits RPN, with no recursion at all. |
| `src/driver.rs` | One expression, or a program of statements with error recovery. |
| `src/eval.rs` | Two evaluators that must agree: a tree walk and a stack machine over RPN. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/generator.rs` | Seeded random expressions from the grammar, and mutations of their text. |
| `src/checks/cases.rs` | The precedence table, evaluation results, exact error spans and the recovery program. |
| `src/checks/random.rs` | Generated expressions through all four parsers and both evaluators, and the fuzz run. |
| `src/checks/limits.rs` | Hostile nesting, a 100,000-token flat expression on a small stack, and a long `**` chain. |
| `src/checks/report.rs` | The demo and the comparison table. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages before it. `eval.rs` comes after the parsers because the
stack machine runs the RPN that shunting-yard emits.

## How the table counts lines

The comparison table shows how many lines of code each parser takes. Each parser file marks its code with
`// SECTION-BEGIN <name>` and `// SECTION-END <name>`, and `src/checks/report.rs` counts the lines between them that
are not blank and not comments. The unit tests sit after the end marker, so they do not count.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there and both call it.

The checks run on a thread with a 256 MB stack (`on_check_stack`). The reference evaluator, the printer and the
default `Drop` of a tree are recursive on purpose. That memory is reserved, not used up front.

## What is public

Most of the crate is `pub(crate)`: a stage is visible to the other stages, but not to the outside world. The public
API is small:

- `parenthesise` parses one string with all four methods; `METHOD_NAMES` names them in the same order.
- `evaluate` parses and evaluates one string.
- `checks`, `on_check_stack` and `MAX_DEPTH` are what the binary and the tests need.
