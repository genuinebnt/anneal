//! RECIPE 893 (math_science): money done right: integer minor units, decimal fixed point, rounding modes, allocation, ledgers.
//! LEVEL: intermediate
//! Use in: billing, invoicing, payments, accounting ledgers, tax and interest calculation, anything where "the cents must add up".   Run: cargo run --release -p cb-decimal-fixed-point-money
//! COMMON USES: payment processors (amounts as integer minor units), invoice/tax engines (per-line vs per-invoice rounding rules), double-entry ledgers and bank cores, splitting a bill or a fee between parties, currency conversion with differing exponents (JPY 0, USD 2, KWD 3).
//! Course: Fowler, "Patterns of Enterprise Application Architecture" (Money pattern, allocation); double-entry bookkeeping as an invariant (sum of postings is zero).
//!
//! WHAT: a small money library plus the property tests that justify each design choice.
//!   * `Currency` carries its exponent (minor-unit digits); `Money` is an `i64` of minor units. No floats anywhere.
//!   * `Decimal { coef: i128, scale }` is decimal fixed point (value = coef / 10^scale) with checked add/sub/mul/div
//!     and a typed `MoneyError` instead of silent wrap or panics. Division takes an explicit target scale AND rounding mode:
//!     there is no "default" rounding, because the legally correct mode depends on the jurisdiction and contract.
//!   * `div_round` implements HalfUp (ties away from zero), HalfEven (banker's), Floor, Ceil and TowardZero once, and is
//!     verified EXHAUSTIVELY for n in -60..=60 and every divisor +-1..=12 against a floating-point floor and an exact tie test.
//!   * `allocate` splits an amount by weights with the LARGEST REMAINDER method so the shares sum EXACTLY to the total
//!     (3000 random cases: sum equals total, every share is floor or ceil of the exact share, sign symmetric).
//!   * Order pitfalls: rounding each invoice line vs rounding the invoice total; (a*b)*c vs a*(b*c) after rounding; compound
//!     interest rounded each period; HalfUp vs HalfEven bias on 1000 ties.
//!   * Formatting/parsing with locales-lite (US `1,234.56`, DE `1.234,56 EUR`, JPY with no decimals); parse refuses
//!     input with more fraction digits than the currency allows rather than silently rounding.
//!   * A double-entry `Ledger`: every entry must have postings that sum to zero; posting is atomic (a failed entry changes
//!     nothing, including on overflow), so the sum of all balances is always zero, checked over 3000 random entries.
//!   * f64 comparison: 0.01 added a million times drifts, `format!("{:.2}", 1.005)` gives 1.00, and counted disagreements with decimal.
//! WHY: a double cannot represent 0.10 (see `floating_point_ieee754`), and the errors are small enough to pass casual
//! testing and large enough to fail an audit. Integers are exact, fast and hashable; the only decisions left are rounding
//! mode and WHERE to round, which must be written down and tested.
//! Read: https://martinfowler.com/eaaCatalog/money.html and https://en.wikipedia.org/wiki/Rounding and
//! https://en.wikipedia.org/wiki/Quota_method (largest remainder) and https://en.wikipedia.org/wiki/Double-entry_bookkeeping
//! TRY NEXT:
//!   - [S] Add `HalfDown` and `AwayFromZero` to `Round`; predict which of the 5 existing modes each equals on ties for negative numbers, then extend `exhaustive_rounding` to prove it.
//!   - [S] Predict whether `allocate` with weights [1,1,1] of 100 gives [34,33,33] or [33,33,34], then change the tie-break in the sort to "highest index first" and see which invariants still hold (which ones are about fairness, which about the sum?).
//!   - [M] Add `Money::checked_convert_via(rate_table, mode)` for triangular conversion USD -> EUR -> JPY and measure the round-trip loss in minor units over 3000 random amounts; what is the max loss for JPY (exp 0)?
//!   - [M] Make `Ledger::post` return the per-account balances before/after as an audit record, and add an `undo(entry_id)` that posts the reversed entry; assert total stays 0 and balances return to the original.
//!   - [A] PROJECT: combine with `amortized_analysis_online_algorithms` or `parallel_prefix_scan_reduction`: build a bank statement that computes running balances with a parallel prefix scan over i64 postings, and assert it equals the sequential `Ledger` balances (integers make the parallel result bit-identical, unlike floats).
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the library in the order a value moves through it: rounding (the error type and the one rounding function),
// decimal (fixed point built on it), money (a currency's minor units, and allocation), format (text in and out),
// ledger (entries that must balance). The checks that justify each choice are in checks/.
pub mod checks;
mod decimal; // Decimal: coef / 10^scale, checked arithmetic, explicit rounding
mod format; // locales, format_money, parse_money
mod ledger; // the double-entry Ledger
mod money; // Currency, Money, allocate
mod rounding; // MoneyError, Round, div_round

pub use decimal::Decimal;
pub use format::{DE_DE, EN_US, Locale, format_money, parse_money};
pub use ledger::Ledger;
pub use money::{Currency, EUR, JPY, KWD, Money, USD, allocate};
pub use rounding::{MoneyError, ROUNDS, Round};
