//! The syntax tree, and three walks over it. `full` prints every operator node in its own parentheses, so two trees are
//! equal exactly when their strings are. `source_of` prints the fewest parentheses the precedence rules need: an
//! oracle written independently of the parsers. `dismantle` drops a deep tree without recursion.

use crate::token::K;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnOp {
    Neg,
    Not,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}
pub(crate) const BIN_OPS: [BinOp; 14] = [
    BinOp::Or,
    BinOp::And,
    BinOp::Eq,
    BinOp::Ne,
    BinOp::Lt,
    BinOp::Le,
    BinOp::Gt,
    BinOp::Ge,
    BinOp::Add,
    BinOp::Sub,
    BinOp::Mul,
    BinOp::Div,
    BinOp::Rem,
    BinOp::Pow,
];

impl UnOp {
    fn sym(self) -> &'static str {
        if self == UnOp::Neg { "-" } else { "!" }
    }
}
impl BinOp {
    pub(crate) fn sym(self) -> &'static str {
        match self {
            BinOp::Or => "||",
            BinOp::And => "&&",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Pow => "**",
        }
    }
    /// Precedence levels: 1 ternary, 2 `||`, 3 `&&`, 4 comparison, 5 additive, 6 multiplicative, 7 unary, 8 `**`, 9 postfix/atoms.
    pub(crate) fn prec(self) -> u8 {
        match self {
            BinOp::Or => 2,
            BinOp::And => 3,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 4,
            BinOp::Add | BinOp::Sub => 5,
            BinOp::Mul | BinOp::Div | BinOp::Rem => 6,
            BinOp::Pow => 8,
        }
    }
    pub(crate) fn is_cmp(self) -> bool {
        self.prec() == 4
    }
}
pub(crate) fn bin_of(k: &K) -> Option<BinOp> {
    Some(match k {
        K::OrOr => BinOp::Or,
        K::AndAnd => BinOp::And,
        K::EqEq => BinOp::Eq,
        K::Ne => BinOp::Ne,
        K::Lt => BinOp::Lt,
        K::Le => BinOp::Le,
        K::Gt => BinOp::Gt,
        K::Ge => BinOp::Ge,
        K::Plus => BinOp::Add,
        K::Minus => BinOp::Sub,
        K::Star => BinOp::Mul,
        K::Slash => BinOp::Div,
        K::Percent => BinOp::Rem,
        K::StarStar => BinOp::Pow,
        _ => return None,
    })
}
pub(crate) fn un_of(k: &K) -> Option<UnOp> {
    match k {
        K::Minus => Some(UnOp::Neg),
        K::Bang => Some(UnOp::Not),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Expr {
    Num(i64),
    Var(String),
    Un(UnOp, Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Tern(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Member(Box<Expr>, String),
}

pub(crate) fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::Bin(op, Box::new(l), Box::new(r))
}
pub(crate) fn un(op: UnOp, x: Expr) -> Expr {
    Expr::Un(op, Box::new(x))
}

/// Fully parenthesised form: every operator node gets its own parens, so two ASTs are equal iff these strings are.
pub(crate) fn full(e: &Expr) -> String {
    match e {
        Expr::Num(n) => n.to_string(),
        Expr::Var(v) => v.clone(),
        Expr::Un(op, x) => format!("({}{})", op.sym(), full(x)),
        Expr::Bin(op, l, r) => format!("({} {} {})", full(l), op.sym(), full(r)),
        Expr::Tern(c, t, f) => format!("({} ? {} : {})", full(c), full(t), full(f)),
        Expr::Call(c, a) => format!(
            "{}({})",
            full(c),
            a.iter().map(full).collect::<Vec<_>>().join(", ")
        ),
        Expr::Index(b, i) => format!("{}[{}]", full(b), full(i)),
        Expr::Member(b, n) => format!("{}.{n}", full(b)),
    }
}

/// Minimal-parenthesis source for a tree: an INDEPENDENT oracle of the precedence rules (it only adds parens when needed).
/// `min` is the lowest precedence level the context accepts without parentheses.
pub(crate) fn source_of(e: &Expr, min: u8) -> String {
    let (s, level) = match e {
        Expr::Num(n) => (n.to_string(), 9),
        Expr::Var(v) => (v.clone(), 9),
        Expr::Un(op, x) => (format!("{}{}", op.sym(), source_of(x, 7)), 7),
        Expr::Bin(op, l, r) => {
            let p = op.prec();
            // `**`: left operand must be postfix-level (so `(-a) ** b` needs parens), right is `unary`.
            let (lm, rm) = match op {
                BinOp::Pow => (9, 7),
                o if o.is_cmp() => (p + 1, p + 1), // non-associative: a comparison operand needs parens
                _ => (p, p + 1),                   // left associative
            };
            (
                format!("{} {} {}", source_of(l, lm), op.sym(), source_of(r, rm)),
                p,
            )
        }
        Expr::Tern(c, t, f) => (
            format!(
                "{} ? {} : {}",
                source_of(c, 2),
                source_of(t, 1),
                source_of(f, 1)
            ),
            1,
        ),
        Expr::Call(c, a) => {
            let args: Vec<String> = a.iter().map(|x| source_of(x, 1)).collect();
            (format!("{}({})", source_of(c, 9), args.join(", ")), 9)
        }
        Expr::Index(b, i) => (format!("{}[{}]", source_of(b, 9), source_of(i, 1)), 9),
        Expr::Member(b, n) => (format!("{}.{n}", source_of(b, 9)), 9),
    };
    if level < min { format!("({s})") } else { s }
}

/// Drop a deep tree without recursion (the default recursive Drop would overflow the stack on a 50 000-deep chain).
pub(crate) fn dismantle(e: Expr) -> usize {
    let (mut work, mut nodes) = (vec![e], 0);
    while let Some(x) = work.pop() {
        nodes += 1;
        match x {
            Expr::Un(_, a) | Expr::Member(a, _) => work.push(*a),
            Expr::Bin(_, a, b) | Expr::Index(a, b) => work.extend([*a, *b]),
            Expr::Tern(a, b, c) => work.extend([*a, *b, *c]),
            Expr::Call(c, args) => {
                work.push(*c);
                work.extend(args);
            }
            Expr::Num(_) | Expr::Var(_) => {}
        }
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(s: &str) -> Expr {
        Expr::Var(s.into())
    }

    #[test]
    fn the_oracle_adds_parentheses_only_where_precedence_needs_them() {
        let left = bin(BinOp::Sub, bin(BinOp::Sub, var("a"), var("b")), var("c"));
        let right = bin(BinOp::Sub, var("a"), bin(BinOp::Sub, var("b"), var("c")));
        assert_eq!(source_of(&left, 0), "a - b - c");
        assert_eq!(source_of(&right, 0), "a - (b - c)");
        assert_eq!(full(&right), "(a - (b - c))");
        // `**` is right associative, so the parentheses move to the other side
        let pow = bin(BinOp::Pow, bin(BinOp::Pow, var("a"), var("b")), var("c"));
        assert_eq!(source_of(&pow, 0), "(a ** b) ** c");
    }

    #[test]
    fn dismantle_drops_a_deep_tree_without_recursion() {
        let mut e = Expr::Num(1);
        for _ in 0..200_000 {
            e = un(UnOp::Neg, e);
        }
        assert_eq!(dismantle(e), 200_001);
    }
}
