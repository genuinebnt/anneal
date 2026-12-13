//! The limits: hostile nesting is an error in the recursive parsers (and fine in shunting-yard), a 100 000-token flat
//! expression parses on a 512 KiB stack, and a 100 000-long `**` chain is refused politely.

use crate::ast::{Expr, dismantle};
use crate::driver::{parse_one, parse_tokens};
use crate::eval::{Val, eval_rpn};
use crate::lexer::lex;
use crate::parser::shunting_yard::{m_shunt, shunt};
use crate::parser::{METHODS, m_pratt};

/// Returns the line about the flat expression.
pub fn check_depth_and_size() -> String {
    // (1) hostile nesting: the three recursive parsers return an error; shunting-yard just works.
    for depth in [100_000usize, 300] {
        let src = format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
        for (name, m) in METHODS {
            let r = parse_one(&src, m);
            match (name, &r) {
                ("shunting-yard", Ok(e)) => assert_eq!(*e, Expr::Num(1)),
                ("shunting-yard", Err(d)) => {
                    panic!("shunting-yard should have no depth limit: {}", d.message)
                }
                (_, Err(d)) => assert!(
                    d.message.contains("nested more than"),
                    "{name}: {}",
                    d.message
                ),
                (_, Ok(_)) => panic!("{name} accepted {depth} nested parens"),
            }
        }
    }
    let ok_src = format!("{}1{}", "(".repeat(100), ")".repeat(100));
    for (name, m) in METHODS {
        assert_eq!(
            parse_one(&ok_src, m),
            Ok(Expr::Num(1)),
            "{name}: 100 nested parens is fine"
        );
    }
    let unary = format!("{}1", "-".repeat(100_000));
    for (name, m) in [METHODS[0], METHODS[1], METHODS[2]] {
        assert!(
            parse_one(&unary, m)
                .unwrap_err()
                .message
                .contains("nested more than"),
            "{name}"
        );
    }
    // (2) 100k-token flat expressions on a deliberately tiny stack: proves left-assoc chains are loops, not recursion.
    let n = 50_000u64;
    let flat: String = (1..=n)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" + "); // 99 999 tokens
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            let (toks, diags) = lex(&flat);
            assert!(diags.is_empty());
            let want = (n * (n + 1) / 2) as i64;
            let mut nodes = vec![];
            for (name, m) in METHODS {
                let e = parse_tokens(&toks, m).unwrap_or_else(|d| panic!("{name}: {}", d.message));
                nodes.push((name, dismantle(e)));
            }
            let (rpn, _) = shunt(&toks, 0).expect("shunt");
            assert_eq!(eval_rpn(&rpn), Ok(Val::Int(want)));
            (toks.len(), nodes)
        })
        .expect("spawn");
    let (ntoks, nodes) = handle.join().expect("no stack overflow");
    assert!(ntoks > 99_000 && nodes.iter().all(|(_, c)| *c == 2 * n as usize - 1));
    let line = format!(
        "flat 1+2+...+{n}: {ntoks} tokens, {} AST nodes in each method, parsed on a 512 KiB stack, sum = {}",
        nodes[0].1,
        n * (n + 1) / 2
    );
    // (3) a right-assoc `**` chain 100k long: recursive parsers refuse politely, shunting-yard builds it.
    let pows = vec!["1"; 100_000].join(" ** ");
    assert!(
        parse_one(&pows, m_pratt)
            .unwrap_err()
            .message
            .contains("nested more than")
    );
    let e = parse_one(&pows, m_shunt).expect("shunt handles any depth");
    assert_eq!(dismantle(e), 199_999);
    line
}
