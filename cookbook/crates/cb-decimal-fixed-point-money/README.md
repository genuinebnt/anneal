# cb-decimal-fixed-point-money

A small money library that never touches a float. Amounts are integer minor units (cents, yen, fils). Rates and
quotients are decimal fixed point. Every rounding names its mode, and every split of an amount adds back up to the
cent.

Each design choice comes with the check that justifies it. Rounding is checked exhaustively on small cases.
Allocation, decimal arithmetic, formatting and the ledger are checked on thousands of seeded random cases. The
pitfalls (where to round, and where `f64` goes wrong) are counted, not just claimed.

This was once a single 1,000-line example file. It is now a crate: the library in five short modules, and the checks
in their own folder. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-decimal-fixed-point-money   # run every check and print what each found
cargo test --release -p cb-decimal-fixed-point-money  # the same checks, one test each, plus unit tests
```

## Reading order

Read the library in the order a value moves through it.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the public API. |
| `src/rounding.rs` | `MoneyError`, the five rounding modes and `div_round`, the one place rounding happens. |
| `src/decimal.rs` | `Decimal`: coef / 10^scale. Exact add, subtract and multiply; division at an explicit scale and mode. |
| `src/money.rs` | `Currency` with its minor-unit digits, `Money` in minor units, and `allocate` by largest remainder. |
| `src/format.rs` | Three small locales. `format_money`, and `parse_money`, which refuses to round while it reads. |
| `src/ledger.rs` | A double-entry `Ledger`: entries must sum to zero, and a failed entry changes nothing. |

Then the checks.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The seeded generator, the list of checks and `run`, which the binary calls. |
| `src/checks/rounding.rs` | `div_round` against a float-and-exact-tie reference, the bias of half-up, allocation. |
| `src/checks/decimal.rs` | Random triples: exact arithmetic is associative, rounding after each multiply is not. |
| `src/checks/pitfalls.rs` | Tax per line or per invoice, monthly interest, conversion, and `f64` drift. |
| `src/checks/formatting.rs` | Fixed cases, then random amounts through format and parse in every locale. |
| `src/checks/ledger.rs` | Random postings with injected unbalanced and overflowing entries. |
| `src/main.rs` | The binary: runs the checks in order and prints their lines. |
| `tests/checks.rs` | One test for each check, and one that pins the numbers the binary prints. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Each module uses only the ones above it in the table: `decimal` builds on `rounding`, `money` on `decimal`, and so
on. Only the checks use several at once.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it found. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each
returns the lines it reports, and the binary prints them.

The binary threads one seeded generator through five checks in a row. A test that starts each check from the seed
draws different cases. So `tests/checks.rs` also runs the binary's exact sequence and checks the counts it prints.

## What is public

- `Decimal`, `Money`, `Currency` and the four currencies, `Round` and `ROUNDS`, `MoneyError`: the library itself.
  Their fields are not public: only the checks, inside the crate, read them.
- `allocate`, `format_money`, `parse_money`, `Locale` with the `EN_US` and `DE_DE` locales, and `Ledger`. The third
  locale, `FR_FR`, only serves the formatting check, so it stays inside the crate.
- `checks`, which the binary and the tests need.

`div_round` and `pow10` stay inside the crate. A caller rounds through `Decimal::rescale` or `checked_div`, which
always ask for a mode.
