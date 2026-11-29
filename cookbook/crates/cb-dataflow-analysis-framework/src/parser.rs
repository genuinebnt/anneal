//! A text format for hand-written CFGs, one block per line: `b0: a = 1; b = input; c = a + b; br b b1 b2`. The last
//! statement of a line is its terminator (`jump`, `br` or `ret`).

use crate::ir::{Block, Cfg, Instr, Op, Opnd, Term, Var};

fn var_of(s: &str) -> Var {
    let c = s.chars().next().unwrap();
    assert!(s.len() == 1 && ('a'..='d').contains(&c), "bad variable {s}");
    c as usize - 'a' as usize
}
fn opnd_of(s: &str) -> Opnd {
    s.parse::<i64>()
        .map(Opnd::I)
        .unwrap_or_else(|_| Opnd::V(var_of(s)))
}
pub(crate) fn parse_cfg(src: &str) -> Cfg {
    let lines: Vec<&str> = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let names: Vec<&str> = lines
        .iter()
        .map(|l| l.split(':').next().unwrap().trim())
        .collect();
    let target = |s: &str| {
        names
            .iter()
            .position(|n| *n == s)
            .unwrap_or_else(|| panic!("no block {s}"))
    };
    let mut blocks = vec![];
    for l in &lines {
        let body = l.split_once(':').unwrap().1;
        let mut stmts: Vec<&str> = body
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let t: Vec<&str> = stmts
            .pop()
            .expect("block needs a terminator")
            .split_whitespace()
            .collect();
        let term = match t[0] {
            "jump" => Term::Jump(target(t[1])),
            "br" => Term::Br(var_of(t[1]), target(t[2]), target(t[3])),
            "ret" => Term::Ret(var_of(t[1])),
            other => panic!("bad terminator {other}"),
        };
        let instrs = stmts
            .iter()
            .map(|s| {
                let w: Vec<&str> = s.split_whitespace().collect();
                let d = var_of(w[0]);
                match w.len() {
                    3 if w[2] == "input" => Instr::Input(d),
                    3 => match opnd_of(w[2]) {
                        Opnd::I(k) => Instr::Const(d, k),
                        Opnd::V(v) => Instr::Copy(d, v),
                    },
                    5 => {
                        let op = match w[3] {
                            "+" => Op::Add,
                            "-" => Op::Sub,
                            "*" => Op::Mul,
                            o => panic!("bad op {o}"),
                        };
                        Instr::Bin(d, op, opnd_of(w[2]), opnd_of(w[4]))
                    }
                    _ => panic!("bad statement {s}"),
                }
            })
            .collect();
        blocks.push(Block { instrs, term });
    }
    Cfg { blocks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_is_a_block_and_the_last_statement_its_terminator() {
        let cfg = parse_cfg("b0: a = 2; b = a * 3; c = input; br b b1 b0\nb1: d = b; ret d");
        assert_eq!(
            cfg.blocks[0].instrs,
            vec![
                Instr::Const(0, 2),
                Instr::Bin(1, Op::Mul, Opnd::V(0), Opnd::I(3)),
                Instr::Input(2)
            ]
        );
        assert_eq!(cfg.blocks[0].term, Term::Br(1, 1, 0));
        assert_eq!(cfg.blocks[1].instrs, vec![Instr::Copy(3, 1)]);
    }

    #[test]
    #[should_panic(expected = "bad variable e")]
    fn only_four_variables_exist() {
        parse_cfg("b0: e = 1; ret a");
    }
}
