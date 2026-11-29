//! RECIPE 500 (parsing): one expression language, four parsers (recursive descent, precedence climbing, Pratt, shunting-yard) that must agree.
//! LEVEL: advanced
//! Use in: the DSL / filter-expression layer, calculators, spreadsheet formulas, any "parse infix text" task.   Run: cargo run --release -p cb-expression-parsing-three-ways
//!
//! WHAT: a rich expression language: integers, variables, `+ - * / %`, `**` (right assoc), `== != < <= > >=` (NON-associative),
//!   `&& ||`, prefix `- !`, ternary `c ? a : b` (right assoc), calls `f(a, b)`, indexing `a[i]`, member access `a.b`.
//!   The same token stream is parsed by four algorithms and the ASTs are compared as fully parenthesised strings.
//! GRAMMAR (lowest to highest precedence; this is what recursive descent mirrors, one function per line):
//!     expr    := or ( '?' expr ':' expr )?                  -- right assoc: the else branch recurses into the same rule
//!     or      := and ( '||' and )*     and := cmp ( '&&' cmp )*
//!     cmp     := add ( CMPOP add )?                         -- `?` not `*`: `a < b < c` is rejected with a clear error
//!     add     := mul ( ('+'|'-') mul )*    mul := unary ( ('*'|'/'|'%') unary )*
//!     unary   := ('-'|'!') unary | power                    -- so `-2 ** 2` is -(2 ** 2), as in Python/maths
//!     power   := postfix ( '**' unary )?                    -- right operand is `unary`: `2 ** -1` works and `a ** b ** c` is right assoc
//!     postfix := primary ( '(' args ')' | '[' expr ']' | '.' ID )*      primary := NUM | ID | '(' expr ')'
//!   LEFT RECURSION: the natural rule `add := add '+' mul | mul` recurses forever in a top-down parser. Rewrite as `mul ('+' mul)*`
//!   and build the tree INSIDE the loop (`lhs = Bin(lhs, rhs)`), which keeps left associativity. RIGHT associativity needs no loop,
//!   just recursion on the right operand. Non-associative operators take `?` and then look for a second operator to reject it.
//! THE FOUR METHODS: (a) recursive descent: one function per level, easiest to read and to give good errors, but adding an operator
//!   means a new function; (b) precedence climbing: one function plus a table `(prec, assoc)`, the min-precedence argument replaces
//!   the per-level functions; (c) Pratt: binding powers (left, right) per operator, prefix/postfix/mixfix (ternary) are first class;
//!   (d) shunting-yard: an explicit operator stack that emits RPN. It has NO recursion at all, so depth is unbounded.
//! ERRORS are `Diag { span, message, expected }` rendered with a caret line; all methods report the same span for the same input
//!   (checked by 20 000 fuzzed strings). RECOVERY: on a bad statement we record the diagnostic, skip to the next `;` (stray `)` are skipped
//!   on the way) and keep parsing, so one run reports many errors. A lexer error inside a statement suppresses the parse cascade for it.
//! SAFETY: recursive parsers share a depth guard (MAX_DEPTH) so `((((...` gives an error instead of a stack overflow; left-assoc chains
//!   are loops, so a 100 000-token flat expression is parsed on a 512 KiB thread; dropping a 50 000-deep tree uses an explicit worklist.
//! EVALUATION is STRICT (`&&`, `||` and `?:` evaluate every operand) because RPN has no jumps; real languages compile to jumps (see
//!   toy_language_interpreter). Reference evaluator = tree walk; it must equal the RPN stack machine and the Rust oracle values.
//! COMMON USES: query-language WHERE clauses, spreadsheet formulas, feature-flag/rule expressions, calculators, template engines,
//!   config languages; learning which parser style to pick (Pratt for rich operator sets, shunting-yard when you want RPN or no recursion).
//! Read: Crafting Interpreters https://craftinginterpreters.com/parsing-expressions.html , Matklad "Simple but Powerful Pratt Parsing"
//!   https://matklad.github.io/2020/04/13/simple-but-powerful-pratt-parsing.html , Wikipedia "Shunting yard algorithm" https://en.wikipedia.org/wiki/Shunting_yard_algorithm

// Read the modules in pipeline order: token and diag (what every stage passes around), lexer, ast, then the four parsers
// in parser/ (recursive descent, precedence climbing, Pratt, shunting-yard), driver (one expression, or a program with
// error recovery) and eval (the tree walk and the RPN machine). The checks are in checks/.
mod ast; // the tree, the fully parenthesised printer and the minimal-parenthesis oracle
mod diag; // diagnostics and the caret renderer
mod driver; // one expression, or `;`-separated statements with recovery
mod eval; // tree walk (the reference) and the RPN stack machine
mod lexer; // source -> tokens, shared by all four parsers
mod parser; // the four methods behind one signature
mod token; // tokens and byte spans

pub mod checks;

/// How deep the recursive parsers may nest before they return an error instead of overflowing the stack.
pub const MAX_DEPTH: usize = 256;

/// The stack the checks expect (reserved, not used up front). The reference evaluator, `full` and the default `Drop`
/// of a tree are recursive on purpose: they are not what the checks test.
pub const CHECK_STACK: usize = 256 * 1024 * 1024;

/// Runs `f` on a thread with [`CHECK_STACK`] bytes of stack and returns what it returns. A panic in `f` (a failed
/// check) is passed on to the caller.
pub fn on_check_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let h = std::thread::Builder::new()
        .stack_size(CHECK_STACK)
        .spawn(f)
        .expect("spawn");
    match h.join() {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// The names of the four methods, in the order [`parenthesise`] returns their results.
pub const METHOD_NAMES: [&str; 4] = [
    parser::METHODS[0].0,
    parser::METHODS[1].0,
    parser::METHODS[2].0,
    parser::METHODS[3].0,
];

/// Parses `src` with each of the four methods. Each result is the fully parenthesised tree, or the rendered error.
pub fn parenthesise(src: &str) -> [Result<String, String>; 4] {
    parser::METHODS.map(|(_, m)| {
        driver::parse_one(src, m)
            .map(|e| ast::full(&e))
            .map_err(|d| diag::render(src, &d))
    })
}

/// Parses `src` (with the Pratt parser) and evaluates it with the tree walk. The variables are `a=3 b=-5 c=7 d=2
/// e=12`; the functions are `min`, `max`, `abs` and `sum`; the members are `.sq`, `.neg`, `.abs` and `.half`.
pub fn evaluate(src: &str) -> Result<i64, String> {
    let e = driver::parse_one(src, parser::m_pratt).map_err(|d| diag::render(src, &d))?;
    match eval::eval(&e)? {
        eval::Val::Int(n) => Ok(n),
        eval::Val::Func(f) => Err(format!("`{f}` is a function, not a number")),
    }
}
