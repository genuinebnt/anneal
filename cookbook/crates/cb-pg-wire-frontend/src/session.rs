//! One connection: the startup handshake, then the message loop with the simple and extended query protocols.

use crate::engine::*;
use crate::msg::*;
use std::collections::HashMap;
use std::io::{self, Read, Write};

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Require this password (sent in the clear, which is why real servers use SCRAM over TLS). `None` trusts everyone.
    pub password: Option<String>,
}

struct Prepared {
    sql: String,
    oids: Vec<u32>,
}

struct Portal {
    sql: String,
    /// The result, if Describe already ran the statement; Execute then sends it instead of running it twice.
    cached: Option<Reply>,
}

pub struct Session<'a, S: Read + Write, E: Engine> {
    io: &'a mut S,
    engine: &'a mut E,
    opts: Options,
    out: Vec<u8>,
    stmts: HashMap<String, Prepared>,
    portals: HashMap<String, Portal>,
    /// 'I' idle, 'T' in a transaction, 'E' in a failed transaction.
    status: u8,
    /// After an error in the extended protocol the server discards messages until Sync.
    skipping: bool,
    pub user: String,
}

impl<'a, S: Read + Write, E: Engine> Session<'a, S, E> {
    pub fn new(io: &'a mut S, engine: &'a mut E, opts: Options) -> Self {
        Session { io, engine, opts, out: Vec::new(), stmts: HashMap::new(), portals: HashMap::new(), status: b'I', skipping: false, user: String::new() }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.io.write_all(&self.out)?;
        self.out.clear();
        self.io.flush()
    }
    fn send(&mut self, m: Vec<u8>) {
        self.out.extend(m);
    }
    fn fatal(&mut self, code: &str, text: &str) -> io::Result<()> {
        self.send(error_response("FATAL", code, text));
        self.flush()
    }

    /// Run a whole connection. Returns when the client terminates, disconnects, or fails to start.
    pub fn run(&mut self) -> io::Result<()> {
        if !self.startup()? {
            return Ok(());
        }
        loop {
            let m = match read_message(self.io) {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()), // the client just closed the socket
                Err(e) => {
                    self.fatal("08P01", &format!("protocol violation: {e}"))?;
                    return Err(e);
                }
            };
            match m {
                Frontend::Terminate => return Ok(()),
                Frontend::Sync => {
                    self.skipping = false;
                    self.send(ready_for_query(self.status));
                    self.flush()?;
                }
                Frontend::Flush => self.flush()?,
                _ if self.skipping => {} // an earlier extended-protocol message failed: ignore everything up to Sync
                Frontend::Query(sql) => {
                    self.simple_query(&sql);
                    self.send(ready_for_query(self.status));
                    self.flush()?;
                }
                other => {
                    if let Err(e) = self.extended(other) {
                        self.fail(&e);
                        self.skipping = true;
                    }
                }
            }
        }
    }

    // ---- startup -------------------------------------------------------------------------------------------------

    fn startup(&mut self) -> io::Result<bool> {
        loop {
            match read_startup(self.io)? {
                // We do not speak TLS or GSS: 'N' tells the client to carry on in the clear (psql does, unless it requires TLS).
                Frontend::SslRequest | Frontend::GssRequest => {
                    self.io.write_all(b"N")?;
                    self.io.flush()?;
                }
                Frontend::Cancel { .. } => return Ok(false), // a cancel arrives on its own connection and is answered by closing it
                Frontend::Startup { params } => {
                    let Some((_, user)) = params.iter().find(|(k, _)| k == "user") else {
                        self.fatal("28000", "no PostgreSQL user name specified in startup packet")?;
                        return Ok(false);
                    };
                    self.user = user.clone();
                    if let Some(pw) = self.opts.password.clone() {
                        self.send(auth_cleartext());
                        self.flush()?;
                        match read_message(self.io)? {
                            Frontend::Password(p) if p == pw => {}
                            _ => {
                                self.fatal("28P01", &format!("password authentication failed for user \"{}\"", self.user))?;
                                return Ok(false);
                            }
                        }
                    }
                    self.send(auth_ok());
                    for (k, v) in [
                        ("server_version", "16.0 (anneal)"),
                        ("server_encoding", "UTF8"),
                        ("client_encoding", "UTF8"),
                        ("DateStyle", "ISO, MDY"),
                        ("integer_datetimes", "on"),
                        ("standard_conforming_strings", "on"),
                        ("TimeZone", "UTC"),
                    ] {
                        self.send(parameter_status(k, v));
                    }
                    self.send(backend_key(std::process::id() as i32, 0x5eed));
                    self.send(ready_for_query(b'I'));
                    self.flush()?;
                    return Ok(true);
                }
                _ => {
                    self.fatal("08P01", "expected a startup message")?;
                    return Ok(false);
                }
            }
        }
    }

    // ---- simple query --------------------------------------------------------------------------------------------

    fn simple_query(&mut self, sql: &str) {
        let stmts = split_statements(sql);
        if stmts.is_empty() {
            self.send(empty_query());
            return;
        }
        // One Query message may hold several statements. They run in order and the first error stops the rest.
        for s in stmts {
            if let Err(e) = self.run_statement(&s) {
                self.fail(&e);
                return;
            }
        }
    }

    fn fail(&mut self, e: &DbError) {
        self.send(error_response("ERROR", e.code, &e.message));
        if self.status == b'T' {
            self.status = b'E';
        }
    }

    /// Run one statement and queue its response.
    fn run_statement(&mut self, sql: &str) -> Result<(), DbError> {
        let reply = self.execute(sql)?;
        self.emit(&reply, true);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> Result<Reply, DbError> {
        let word = sql.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        let control = |tag: &str| Reply { tag: tag.into(), cols: None, rows: vec![] };
        // Transaction control is handled here: the engine has no transactions, so these change only the status byte the client sees.
        match word.as_str() {
            "BEGIN" | "START" => {
                if self.status == b'I' {
                    self.status = b'T';
                }
                return Ok(control("BEGIN"));
            }
            "COMMIT" | "END" => {
                let tag = if self.status == b'E' { "ROLLBACK" } else { "COMMIT" };
                self.status = b'I';
                return Ok(control(tag));
            }
            "ROLLBACK" | "ABORT" => {
                self.status = b'I';
                return Ok(control("ROLLBACK"));
            }
            _ => {}
        }
        if self.status == b'E' {
            return Err(DbError { code: "25P02", message: "current transaction is aborted, commands ignored until end of transaction block".into() });
        }
        self.engine.run(sql)
    }

    fn emit(&mut self, r: &Reply, with_description: bool) {
        if let (Some(cols), true) = (&r.cols, with_description) {
            self.send(row_description(cols));
        }
        for row in &r.rows {
            self.send(data_row(row));
        }
        self.send(command_complete(&r.tag));
    }

    // ---- extended query ------------------------------------------------------------------------------------------

    fn extended(&mut self, m: Frontend) -> Result<(), DbError> {
        match m {
            Frontend::Parse { name, sql, oids } => {
                self.stmts.insert(name, Prepared { sql, oids });
                self.send(parse_complete());
            }
            Frontend::Bind { portal, stmt, param_formats, params, result_formats } => {
                let p = self.stmts.get(&stmt).ok_or_else(|| DbError { code: "26000", message: format!("prepared statement \"{stmt}\" does not exist") })?;
                let unsupported = |f: &[i16]| f.iter().any(|x| *x != 0);
                if unsupported(&param_formats) || unsupported(&result_formats) {
                    return Err(DbError { code: "0A000", message: "binary format is not supported; use text".into() });
                }
                let wanted = placeholder_count(&p.sql);
                if params.len() != wanted {
                    return Err(DbError { code: "08P01", message: format!("bind message supplies {} parameters, but prepared statement \"{stmt}\" requires {wanted}", params.len()) });
                }
                let sql = substitute(&p.sql, &params, &p.oids)?;
                self.portals.insert(portal, Portal { sql, cached: None });
                self.send(bind_complete());
            }
            Frontend::Describe { kind: b'S', name } => {
                let p = self.stmts.get(&name).ok_or_else(|| DbError { code: "26000", message: format!("prepared statement \"{name}\" does not exist") })?;
                let n = placeholder_count(&p.sql);
                let oids: Vec<u32> = (0..n).map(|i| p.oids.get(i).copied().filter(|o| *o != 0).unwrap_or(OID_TEXT)).collect();
                let sql = p.sql.clone();
                self.send(parameter_description(&oids));
                // The result shape is found by running a SELECT with NULLs for the parameters. Anything else could change data, so it gets NoData.
                match self.trial_columns(&sql, n) {
                    Some(cols) => self.send(row_description(&cols)),
                    None => self.send(no_data()),
                }
            }
            Frontend::Describe { kind: b'P', name } => {
                let sql = self.portals.get(&name).ok_or_else(|| DbError { code: "34000", message: format!("portal \"{name}\" does not exist") })?.sql.clone();
                if sql.trim_start().get(..6).is_some_and(|w| w.eq_ignore_ascii_case("select")) {
                    let reply = self.execute(&sql)?;
                    match &reply.cols {
                        Some(c) => self.send(row_description(c)),
                        None => self.send(no_data()),
                    }
                    self.portals.get_mut(&name).unwrap().cached = Some(reply);
                } else {
                    self.send(no_data());
                }
            }
            Frontend::Describe { .. } => return Err(DbError { code: "08P01", message: "invalid Describe target".into() }),
            Frontend::Execute { portal, .. } => {
                let p = self.portals.get_mut(&portal).ok_or_else(|| DbError { code: "34000", message: format!("portal \"{portal}\" does not exist") })?;
                let (sql, cached) = (p.sql.clone(), p.cached.take());
                let reply = match cached {
                    Some(r) => r,
                    None => {
                        if split_statements(&sql).is_empty() {
                            self.send(empty_query());
                            return Ok(());
                        }
                        self.execute(&sql)?
                    }
                };
                // The row description was sent by Describe, if the client asked; Execute sends only rows and the tag.
                self.emit(&reply, false);
            }
            Frontend::Close { kind, name } => {
                if kind == b'S' {
                    self.stmts.remove(&name);
                } else {
                    self.portals.remove(&name);
                }
                self.send(close_complete());
            }
            _ => return Err(DbError { code: "08P01", message: "unexpected message".into() }),
        }
        Ok(())
    }

    fn trial_columns(&mut self, sql: &str, n: usize) -> Option<Vec<(String, u32)>> {
        if !sql.trim_start().get(..6).is_some_and(|w| w.eq_ignore_ascii_case("select")) {
            return None;
        }
        let nulls: Vec<Option<Vec<u8>>> = vec![None; n];
        let s = substitute(sql, &nulls, &[]).ok()?;
        self.engine.run(&s).ok()?.cols
    }
}

// ---- SQL text helpers -------------------------------------------------------------------------------------------

/// Split on semicolons that are not inside a single-quoted string. Empty pieces are dropped.
pub fn split_statements(sql: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for c in sql.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                cur.push(c);
            }
            ';' if !quoted => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Visit each `$n` outside a string literal: (byte range, n).
fn placeholders(sql: &str) -> Vec<(std::ops::Range<usize>, usize)> {
    let (b, mut i, mut quoted, mut out) = (sql.as_bytes(), 0, false, Vec::new());
    while i < b.len() {
        match b[i] {
            b'\'' => quoted = !quoted,
            b'$' if !quoted => {
                let mut j = i + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j > i + 1 {
                    out.push((i..j, sql[i + 1..j].parse().unwrap_or(0)));
                    i = j;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

pub fn placeholder_count(sql: &str) -> usize {
    placeholders(sql).iter().map(|p| p.1).max().unwrap_or(0)
}

/// Replace each `$n` with a literal built from the parameter. A value is never pasted in raw: integers are validated, text is
/// quoted with its quotes doubled, so a parameter can never change the shape of the statement.
pub fn substitute(sql: &str, params: &[Option<Vec<u8>>], oids: &[u32]) -> Result<String, DbError> {
    let mut out = String::new();
    let mut last = 0;
    for (range, n) in placeholders(sql) {
        out.push_str(&sql[last..range.start]);
        last = range.end;
        let bad = |m: String| DbError { code: "22P02", message: m };
        let literal = match params.get(n.wrapping_sub(1)) {
            None => return Err(DbError { code: "42P02", message: format!("there is no parameter ${n}") }),
            Some(None) => "NULL".to_string(),
            Some(Some(bytes)) => {
                let s = std::str::from_utf8(bytes).map_err(|_| bad("parameter is not valid UTF-8".into()))?;
                if s.contains('\0') {
                    return Err(bad("parameter contains a zero byte".into()));
                }
                match oids.get(n - 1).copied().unwrap_or(0) {
                    20 | 21 | 23 => s.trim().parse::<i64>().map_err(|_| bad(format!("invalid input syntax for type integer: \"{s}\"")))?.to_string(),
                    // An unspecified type: a clean integer is an integer, anything else is text.
                    0 => s.trim().parse::<i64>().map(|i| i.to_string()).unwrap_or_else(|_| quote(s)),
                    _ => quote(s),
                }
            }
        };
        out.push_str(&literal);
    }
    out.push_str(&sql[last..]);
    Ok(out)
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
