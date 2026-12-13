//! The `.proto` parser for a proto3 subset: a tokenizer, then recursive descent over messages, enums, oneofs, nested
//! types and `reserved`. It rejects what protoc rejects in that subset (duplicate numbers, reused reserved numbers,
//! numbers out of range), with a message that says why.

use std::collections::{HashSet, VecDeque};

use crate::schema::{Field, Kind, Label, MessageDesc, Schema};
use crate::wire::MAX_FIELD;

fn tokenize(src: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
        } else if c == '/' && chars.peek() == Some(&'/') {
            chars.by_ref().find(|&c| c == '\n');
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = ' ';
            if !chars
                .by_ref()
                .any(|c| std::mem::replace(&mut previous, c) == '*' && c == '/')
            {
                return Err("unterminated comment".into());
            }
        } else if c == '"' {
            let mut s = String::from("\"");
            loop {
                let c = chars.next().ok_or("unterminated string")?;
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            out.push(s);
        } else if c.is_alphanumeric() || c == '_' {
            let mut s = c.to_string();
            while let Some(&n) = chars
                .peek()
                .filter(|n| n.is_alphanumeric() || **n == '_' || **n == '.')
            {
                s.push(n);
                chars.next();
            }
            out.push(s);
        } else if "{}=;<>,".contains(c) {
            out.push(c.to_string());
        } else {
            return Err(format!("unexpected character {c:?}"));
        }
    }
    Ok(out)
}
struct Parser {
    tokens: VecDeque<String>,
    schema: Schema,
}
impl Parser {
    fn next(&mut self) -> Result<String, String> {
        self.tokens
            .pop_front()
            .ok_or_else(|| "unexpected end of file".to_string())
    }
    fn expect(&mut self, want: &str) -> Result<(), String> {
        let got = self.next()?;
        if got == want {
            Ok(())
        } else {
            Err(format!("expected {want:?}, found {got:?}"))
        }
    }
    fn number(&mut self) -> Result<u32, String> {
        let t = self.next()?;
        t.parse()
            .map_err(|_| format!("expected a number, found {t:?}"))
    }
    fn message(&mut self) -> Result<(), String> {
        let name = self.next()?;
        self.expect("{")?;
        let mut desc = MessageDesc::default();
        let mut oneof: Option<String> = None;
        loop {
            let t = self.next()?;
            match t.as_str() {
                "}" if oneof.is_some() => oneof = None,
                "}" => break,
                "message" => self.message()?,
                "enum" => self.enumeration()?,
                "oneof" => {
                    oneof = Some(self.next()?);
                    self.expect("{")?;
                }
                "reserved" => loop {
                    let item = self.next()?;
                    if let Some(n) = item.strip_prefix('"') {
                        desc.reserved_names.insert(n.to_string());
                    } else {
                        let from: u32 =
                            item.parse().map_err(|_| format!("bad reserved {item:?}"))?;
                        let mut to = from;
                        if self.tokens.front().is_some_and(|t| t == "to") {
                            self.next()?;
                            to = self.number()?;
                        }
                        if to < from || to - from > 10_000 {
                            return Err("unsupported reserved range".into());
                        }
                        desc.reserved_numbers.extend(from..=to);
                    }
                    match self.next()?.as_str() {
                        "," => {}
                        ";" => break,
                        other => return Err(format!("expected , or ; found {other:?}")),
                    }
                },
                _ => self.field(t, &oneof, &mut desc)?,
            }
        }
        for (n, f) in &desc.fields {
            if desc.reserved_numbers.contains(n) || desc.reserved_names.contains(&f.name) {
                return Err(format!(
                    "field {} = {n} uses a reserved number or name",
                    f.name
                ));
            }
        }
        if self.schema.messages.insert(name.clone(), desc).is_some() {
            return Err(format!("duplicate message {name}"));
        }
        Ok(())
    }
    fn field(
        &mut self,
        first: String,
        oneof: &Option<String>,
        desc: &mut MessageDesc,
    ) -> Result<(), String> {
        let mut ty = first;
        let mut label = if oneof.is_some() {
            Label::Explicit
        } else {
            Label::Implicit
        };
        if ty == "optional" || ty == "repeated" {
            if oneof.is_some() {
                return Err("no labels inside oneof".into());
            }
            label = if ty == "optional" {
                Label::Explicit
            } else {
                Label::Repeated
            };
            ty = self.next()?;
        }
        // message type names are resolved after parsing, so forward references work
        let kind_of = |s: &str| Kind::parse(s).unwrap_or_else(|| Kind::Message(s.to_string()));
        let kind = if ty == "map" {
            if label != Label::Implicit || oneof.is_some() {
                return Err("map cannot be repeated, optional or in a oneof".into());
            }
            self.expect("<")?;
            let key = kind_of(&self.next()?);
            self.expect(",")?;
            let value = kind_of(&self.next()?);
            self.expect(">")?;
            if matches!(
                key,
                Kind::Float | Kind::Double | Kind::Bytes | Kind::Message(_)
            ) {
                return Err(format!("illegal map key type {key:?}"));
            }
            label = Label::Map { key, value };
            Kind::Bytes // placeholder: each wire record is a LEN entry
        } else {
            kind_of(&ty)
        };
        let name = self.next()?;
        self.expect("=")?;
        let number = self.number()?;
        self.expect(";")?;
        if number == 0 || u64::from(number) > MAX_FIELD || (19_000..=19_999).contains(&number) {
            return Err(format!("illegal field number {number}"));
        }
        if desc.fields.values().any(|f| f.name == name) {
            return Err(format!("duplicate field name {name}"));
        }
        if desc
            .fields
            .insert(
                number,
                Field {
                    name,
                    kind,
                    label,
                    oneof: oneof.clone(),
                },
            )
            .is_some()
        {
            return Err(format!("duplicate field number {number}"));
        }
        Ok(())
    }
    fn enumeration(&mut self) -> Result<(), String> {
        let name = self.next()?;
        self.expect("{")?;
        let mut first = true;
        loop {
            if self.next()? == "}" {
                break;
            }
            self.expect("=")?;
            let v = self.number()?;
            if first && v != 0 {
                return Err("the first proto3 enum value must be 0".into());
            }
            first = false;
            self.expect(";")?;
        }
        self.schema.enums.insert(name);
        Ok(())
    }
}
pub fn parse_proto(src: &str) -> Result<Schema, String> {
    let mut p = Parser {
        tokens: tokenize(src)?.into(),
        schema: Schema::default(),
    };
    while let Some(t) = p.tokens.pop_front() {
        match t.as_str() {
            "syntax" => {
                p.expect("=")?;
                p.expect("\"proto3")?;
                p.expect(";")?;
            }
            "message" => p.message()?,
            "enum" => p.enumeration()?,
            other => return Err(format!("unsupported top-level item {other:?}")),
        }
    }
    // resolve named types: enum or message
    let Schema {
        mut messages,
        enums,
    } = p.schema;
    let known: HashSet<String> = messages.keys().cloned().collect();
    let resolve = |k: &mut Kind| match k {
        Kind::Message(n) if enums.contains(n) => {
            *k = Kind::Enum;
            Ok(())
        }
        Kind::Message(n) if !known.contains(n) => Err(format!("unknown type {n}")),
        _ => Ok(()),
    };
    for f in messages.values_mut().flat_map(|m| m.fields.values_mut()) {
        resolve(&mut f.kind)?;
        if let Label::Map { value, .. } = &mut f.label {
            resolve(value)?;
        }
    }
    Ok(Schema { messages, enums })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_used_twice_is_refused() {
        let err = parse_proto("message M { int32 a = 1; int32 b = 1; }").unwrap_err();
        assert!(err.contains("duplicate field number 1"), "{err}");
    }

    #[test]
    fn a_reserved_number_cannot_be_reused() {
        assert!(parse_proto("message M { reserved 2; int32 a = 2; }").is_err());
        assert!(parse_proto("message M { reserved 2; int32 a = 3; }").is_ok());
    }

    #[test]
    fn comments_are_skipped_and_an_unknown_type_is_named() {
        let err = parse_proto("// a comment\nmessage M { /* x */ Missing m = 1; }").unwrap_err();
        assert!(err.contains("unknown type Missing"), "{err}");
    }
}
