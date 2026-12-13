//! A tiny GraphQL front end: a lexer (punctuation, names, ints, strings, `$variables`, `#` comments, commas as
//! whitespace) and a recursive-descent parser for one query: an optional name, variables with defaults (their types
//! are skipped), and nested selection sets with aliases and arguments.

use std::collections::HashMap;

use serde_json::{Value, json};
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
    Punct(char),
    Name(String),
    Int(i64),
    Str(String),
    Var(String),
}
pub(crate) fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() || c == ',' {
            i += 1;
        } else if c == '#' {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
        } else if "{}():[]!=".contains(c) {
            out.push(Tok::Punct(c));
            i += 1;
        } else if c == '$' || c.is_alphabetic() || c == '_' {
            let var = c == '$';
            let s = if var { i + 1 } else { i };
            i = s;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let w: String = cs[s..i].iter().collect();
            out.push(if var { Tok::Var(w) } else { Tok::Name(w) });
        } else if c.is_ascii_digit() || c == '-' {
            let s = i;
            i += 1;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            out.push(Tok::Int(
                cs[s..i]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .map_err(|_| "bad number".to_string())?,
            ));
        } else if c == '"' {
            let mut s = String::new();
            i += 1;
            while i < cs.len() && cs[i] != '"' {
                if cs[i] == '\\' {
                    i += 1;
                }
                s.push(cs[i]);
                i += 1;
            }
            if i >= cs.len() {
                return Err("Syntax Error: unterminated string".into());
            }
            i += 1;
            out.push(Tok::Str(s));
        } else {
            return Err(format!("Syntax Error: unexpected character `{c}`"));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub(crate) enum Arg {
    Lit(Value),
    Var(String),
}
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub(crate) alias: Option<String>,
    pub(crate) name: String,
    pub(crate) args: Vec<(String, Arg)>,
    pub(crate) sel: Vec<Field>,
}
#[derive(Debug)]
pub(crate) struct Doc {
    pub(crate) name: Option<String>,
    pub(crate) defaults: HashMap<String, Value>,
    pub(crate) sel: Vec<Field>,
}

struct P {
    t: Vec<Tok>,
    i: usize,
}
impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn next(&mut self) -> Option<Tok> {
        self.i += 1;
        self.t.get(self.i - 1).cloned()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Punct(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!(
                "Syntax Error: expected `{c}`, found {:?}",
                self.peek()
            ))
        }
    }
    fn name(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Tok::Name(n)) => Ok(n),
            o => Err(format!("Syntax Error: expected a name, found {o:?}")),
        }
    }
    fn value(&mut self) -> Result<Arg, String> {
        match self.next() {
            Some(Tok::Var(v)) => Ok(Arg::Var(v)),
            Some(Tok::Int(n)) => Ok(Arg::Lit(json!(n))),
            Some(Tok::Str(s)) => Ok(Arg::Lit(json!(s))),
            Some(Tok::Name(n)) => Ok(Arg::Lit(match n.as_str() {
                "true" => json!(true),
                "false" => json!(false),
                "null" => Value::Null,
                o => json!(o),
            })),
            Some(Tok::Punct('[')) => {
                let mut v = vec![];
                while !self.eat(']') {
                    if let Arg::Lit(x) = self.value()? {
                        v.push(x)
                    } else {
                        return Err("variables inside lists are not supported".into());
                    }
                }
                Ok(Arg::Lit(Value::Array(v)))
            }
            o => Err(format!("Syntax Error: unexpected {o:?} in value")),
        }
    }
    fn selection(&mut self) -> Result<Vec<Field>, String> {
        self.expect('{')?;
        let mut fs = vec![];
        while !self.eat('}') {
            if self.peek().is_none() {
                return Err("Syntax Error: unexpected end of document, missing `}`".into());
            }
            let first = self.name()?;
            let (alias, name) = if self.eat(':') {
                (Some(first), self.name()?)
            } else {
                (None, first)
            };
            let mut args = vec![];
            if self.eat('(') {
                while !self.eat(')') {
                    let k = self.name()?;
                    self.expect(':')?;
                    args.push((k, self.value()?));
                }
            }
            let sel = if self.peek() == Some(&Tok::Punct('{')) {
                self.selection()?
            } else {
                vec![]
            };
            fs.push(Field {
                alias,
                name,
                args,
                sel,
            });
        }
        if fs.is_empty() {
            return Err("Syntax Error: empty selection set".into());
        }
        Ok(fs)
    }
    fn document(&mut self) -> Result<Doc, String> {
        let (mut name, mut defaults) = (None, HashMap::new());
        if matches!(self.peek(), Some(Tok::Name(n)) if n == "query") {
            self.i += 1;
            if let Some(Tok::Name(_)) = self.peek() {
                name = Some(self.name()?);
            }
            if self.eat('(') {
                while !self.eat(')') {
                    let Some(Tok::Var(v)) = self.next() else {
                        return Err("Syntax Error: expected $variable".into());
                    };
                    self.expect(':')?;
                    while !matches!(
                        self.peek(),
                        Some(Tok::Punct('=')) | Some(Tok::Var(_)) | Some(Tok::Punct(')'))
                    ) {
                        self.i += 1;
                    } // skip the type (Int, Int!, [Int!]!)
                    if self.eat('=')
                        && let Arg::Lit(d) = self.value()?
                    {
                        defaults.insert(v, d);
                    }
                }
            }
        }
        let sel = self.selection()?;
        if self.peek().is_some() {
            return Err("Syntax Error: unexpected tokens after the selection set".into());
        }
        Ok(Doc {
            name,
            defaults,
            sel,
        })
    }
}
pub(crate) fn parse(src: &str) -> Result<Doc, String> {
    P { t: lex(src)?, i: 0 }.document()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lexer_reads_each_kind_of_token() {
        let toks = lex("q($v: Int = -3) { s(x: \"a\\\"b\") }").unwrap();
        assert!(toks.contains(&Tok::Var("v".into())));
        assert!(toks.contains(&Tok::Int(-3)));
        assert!(toks.contains(&Tok::Str("a\"b".into())));
        assert!(lex("{ a(x: \"open) }").is_err());
        assert!(lex("{ a@b }").is_err());
    }

    #[test]
    fn a_document_is_one_selection_set_and_nothing_after_it() {
        assert!(parse("{ a }").is_ok());
        assert!(parse("{ }").is_err(), "empty selection");
        assert!(parse("{ a } { b }").is_err());
        let d = parse("query { a(list: [1, \"x\", true]) }").unwrap();
        assert_eq!(d.name, None);
        assert!(matches!(&d.sel[0].args[0].1, Arg::Lit(v) if *v == json!([1, "x", true])));
    }
}
