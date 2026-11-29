//! Stages 1 and 2: a tiny lexer and a recursive-descent parser for facts, rules, `not`, `!=`, aggregate heads and a
//! goal, then the safety check: every variable in the head, under `not` or in `!=` must occur in a positive atom.

use std::collections::{HashMap, HashSet};

use crate::program::{AggKind, Atom, Interner, Lit, Program, Rule, Term};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Id(String),
    Int(i64),
    LP,
    RP,
    Comma,
    Dot,
    Imp,
    Bang,
    Neq,
    Query,
}
fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < cs.len() {
        let c = cs[i];
        match c {
            _ if c.is_whitespace() => i += 1,
            '%' => {
                while i < cs.len() && cs[i] != '\n' {
                    i += 1;
                }
            }
            '(' => (out.push(Tok::LP), i += 1).1,
            ')' => (out.push(Tok::RP), i += 1).1,
            ',' => (out.push(Tok::Comma), i += 1).1,
            '.' => (out.push(Tok::Dot), i += 1).1,
            ':' if cs.get(i + 1) == Some(&'-') => (out.push(Tok::Imp), i += 2).1,
            '?' if cs.get(i + 1) == Some(&'-') => (out.push(Tok::Query), i += 2).1,
            '!' if cs.get(i + 1) == Some(&'=') => (out.push(Tok::Neq), i += 2).1,
            '!' => (out.push(Tok::Bang), i += 1).1,
            _ if c.is_ascii_digit()
                || (c == '-' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit())) =>
            {
                let st = i;
                i += 1;
                while i < cs.len() && cs[i].is_ascii_digit() {
                    i += 1;
                }
                let t: String = cs[st..i].iter().collect();
                out.push(Tok::Int(t.parse().map_err(|_| format!("bad integer {t}"))?));
            }
            _ if c.is_alphabetic() || c == '_' => {
                let st = i;
                while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                out.push(Tok::Id(cs[st..i].iter().collect()));
            }
            _ => return Err(format!("unexpected character `{c}`")),
        }
    }
    Ok(out)
}
struct Parser<'a> {
    toks: Vec<Tok>,
    i: usize,
    vars: HashMap<String, usize>,
    names: &'a mut Interner,
}
impl Parser<'_> {
    fn peek(&self, k: usize) -> Option<&Tok> {
        self.toks.get(self.i + k)
    }
    fn eat(&mut self, t: Tok) -> Result<(), String> {
        if self.peek(0) == Some(&t) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected {t:?}, found {:?}", self.peek(0)))
        }
    }
    fn term(&mut self) -> Result<Term, String> {
        match self.toks.get(self.i).cloned() {
            Some(Tok::Int(n)) => (self.i += 1, Ok(Term::Const(n))).1,
            Some(Tok::Id(s)) => {
                self.i += 1;
                if s.chars().next().is_some_and(|c| c.is_uppercase()) {
                    let n = self.vars.len();
                    Ok(Term::Var(*self.vars.entry(s).or_insert(n)))
                } else {
                    Ok(Term::Const(self.names.sym(&s)))
                }
            }
            t => Err(format!("expected a term, found {t:?}")),
        }
    }
    fn atom(&mut self) -> Result<Atom, String> {
        let Some(Tok::Id(pred)) = self.toks.get(self.i).cloned() else {
            return Err(format!("expected predicate, found {:?}", self.peek(0)));
        };
        self.i += 1;
        self.eat(Tok::LP)?;
        let mut args = vec![];
        if self.peek(0) != Some(&Tok::RP) {
            loop {
                args.push(self.term()?);
                if self.peek(0) == Some(&Tok::Comma) {
                    self.i += 1;
                } else {
                    break;
                }
            }
        }
        self.eat(Tok::RP)?;
        Ok(Atom { pred, args })
    }
    /// Head atom, allowing one aggregate argument like `count(Y)`.
    fn head(&mut self) -> Result<(Atom, Option<(usize, AggKind)>), String> {
        let Some(Tok::Id(pred)) = self.toks.get(self.i).cloned() else {
            return Err("expected head predicate".into());
        };
        self.i += 1;
        self.eat(Tok::LP)?;
        let (mut args, mut agg) = (vec![], None);
        loop {
            let kind = match (self.peek(0), self.peek(1)) {
                (Some(Tok::Id(s)), Some(Tok::LP)) => match s.as_str() {
                    "count" => Some(AggKind::Count),
                    "min" => Some(AggKind::Min),
                    "max" => Some(AggKind::Max),
                    "sum" => Some(AggKind::Sum),
                    _ => return Err(format!("unknown aggregate `{s}`")),
                },
                _ => None,
            };
            if let Some(k) = kind {
                if agg.is_some() {
                    return Err("at most one aggregate per rule head".into());
                }
                self.i += 2;
                let t = self.term()?;
                if !matches!(t, Term::Var(_)) {
                    return Err("aggregate argument must be a variable".into());
                }
                self.eat(Tok::RP)?;
                agg = Some((args.len(), k));
                args.push(t);
            } else {
                args.push(self.term()?);
            }
            if self.peek(0) == Some(&Tok::Comma) {
                self.i += 1;
            } else {
                break;
            }
        }
        self.eat(Tok::RP)?;
        Ok((Atom { pred, args }, agg))
    }
    fn lit(&mut self) -> Result<Lit, String> {
        let is_not = matches!((self.peek(0), self.peek(1)), (Some(Tok::Id(s)), Some(Tok::Id(_))) if s == "not");
        if is_not || self.peek(0) == Some(&Tok::Bang) {
            self.i += 1;
            return Ok(Lit::Neg(self.atom()?));
        }
        if matches!(
            (self.peek(0), self.peek(1)),
            (Some(Tok::Id(_)), Some(Tok::LP))
        ) {
            return Ok(Lit::Pos(self.atom()?));
        }
        let a = self.term()?;
        self.eat(Tok::Neq)?;
        Ok(Lit::Neq(a, self.term()?))
    }
}
pub(crate) fn parse(src: &str) -> Result<Program, String> {
    let toks = lex(src)?;
    let mut names = Interner::default();
    let mut p = Parser {
        toks,
        i: 0,
        vars: HashMap::new(),
        names: &mut names,
    };
    let (mut rules, mut facts, mut query) = (vec![], vec![], None);
    let mut arities: HashMap<String, usize> = HashMap::new();
    let note = |a: &Atom, ar: &mut HashMap<String, usize>| -> Result<(), String> {
        match ar.insert(a.pred.clone(), a.args.len()) {
            Some(old) if old != a.args.len() => Err(format!(
                "predicate `{}` used with arities {old} and {}",
                a.pred,
                a.args.len()
            )),
            _ => Ok(()),
        }
    };
    while p.i < p.toks.len() {
        p.vars.clear();
        if p.peek(0) == Some(&Tok::Query) {
            p.i += 1;
            let a = p.atom()?;
            p.eat(Tok::Dot)?;
            note(&a, &mut arities)?;
            query = Some(a);
            continue;
        }
        let (head, agg) = p.head()?;
        note(&head, &mut arities)?;
        if p.peek(0) == Some(&Tok::Dot) {
            p.i += 1;
            let mut vals = vec![];
            for t in &head.args {
                match t {
                    Term::Const(c) if agg.is_none() => vals.push(*c),
                    _ => return Err(format!("fact `{}` must be ground", head.pred)),
                }
            }
            facts.push((head.pred.clone(), vals));
            continue;
        }
        p.eat(Tok::Imp)?;
        let mut body = vec![];
        loop {
            let l = p.lit()?;
            if let Lit::Pos(a) | Lit::Neg(a) = &l {
                note(a, &mut arities)?;
            }
            body.push(l);
            if p.peek(0) == Some(&Tok::Comma) {
                p.i += 1;
            } else {
                break;
            }
        }
        p.eat(Tok::Dot)?;
        let rule = Rule {
            head,
            agg,
            body,
            nvars: p.vars.len(),
        };
        check_safe(&rule)?;
        rules.push(rule);
    }
    Ok(Program {
        rules,
        facts,
        query,
        names,
    })
}
pub(crate) fn vars_of(ts: &[Term]) -> impl Iterator<Item = usize> + '_ {
    ts.iter()
        .filter_map(|t| if let Term::Var(v) = t { Some(*v) } else { None })
}
fn check_safe(r: &Rule) -> Result<(), String> {
    let pos: HashSet<usize> = r
        .body
        .iter()
        .filter_map(|l| if let Lit::Pos(a) = l { Some(a) } else { None })
        .flat_map(|a| vars_of(&a.args))
        .collect();
    let bad = |what: &str, v: usize| {
        Err(format!(
            "unsafe rule for `{}`: variable #{v} in {what} is not bound by a positive body atom",
            r.head.pred
        ))
    };
    for v in vars_of(&r.head.args) {
        if !pos.contains(&v) {
            return bad("the head", v);
        }
    }
    for l in &r.body {
        match l {
            Lit::Neg(a) => {
                for v in vars_of(&a.args) {
                    if !pos.contains(&v) {
                        return bad("a negated atom", v);
                    }
                }
            }
            Lit::Neq(x, y) => {
                for v in vars_of(&[*x, *y]) {
                    if !pos.contains(&v) {
                        return bad("a `!=` test", v);
                    }
                }
            }
            Lit::Pos(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_rules_negation_and_a_goal_parse() {
        let p = parse("e(1,2). q(3). % a comment\np(X,Y) :- e(X,Y), not q(X), X != Y. ?- p(1,X).")
            .unwrap();
        assert_eq!((p.facts.len(), p.rules.len()), (2, 1));
        assert_eq!(p.rules[0].body.len(), 3);
        assert!(matches!(p.rules[0].body[1], Lit::Neg(_)));
        assert!(matches!(p.rules[0].body[2], Lit::Neq(..)));
        assert!(p.query.is_some());
    }

    #[test]
    fn an_aggregate_head_records_its_position_and_kind() {
        let p = parse("e(1,2). n(X, count(Y)) :- e(X,Y).").unwrap();
        assert_eq!(p.rules[0].agg, Some((1, AggKind::Count)));
    }

    #[test]
    fn lexing_and_safety_errors_say_what_is_wrong() {
        assert!(
            parse("p(1) & q(2).")
                .err()
                .unwrap()
                .contains("unexpected character")
        );
        assert!(parse("p(X) :- not q(X).").err().unwrap().contains("unsafe"));
    }
}
