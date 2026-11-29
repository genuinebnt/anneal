//! `multipart/form-data` (RFC 7578, RFC 2046). The boundary comes from the Content-Type, quoted or not, at most 70
//! characters. The parser is a STREAMING state machine (preamble, then part headers, data and delimiter, until the
//! closing `--`). Feed it any chunking of the body. It holds back only what could be the start of a delimiter, so its
//! buffer stays about one chunk plus the delimiter, even when a delimiter is split across chunks.

// ---- parameters, headers, boundary
/// Parse `token; k=v; k2="quoted \" value"`. Returns (first token, params with lowercase keys).
fn parse_params(s: &str) -> (String, Vec<(String, String)>) {
    let (mut parts, mut cur, mut inq, mut esc) = (vec![], String::new(), false, false);
    for ch in s.chars() {
        if esc {
            cur.push(ch);
            esc = false;
        } else if inq && ch == '\\' {
            esc = true;
        } else if ch == '"' {
            inq = !inq;
        } else if ch == ';' && !inq {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    parts.push(cur);
    let first = parts.remove(0).trim().to_string();
    (
        first,
        parts
            .iter()
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect(),
    )
}
pub(crate) fn boundary_of(content_type: &str) -> Result<String, String> {
    let (mt, ps) = parse_params(content_type);
    if !mt.eq_ignore_ascii_case("multipart/form-data") {
        return Err("expected multipart/form-data".into());
    }
    let b = ps
        .into_iter()
        .find(|(k, _)| k == "boundary")
        .map(|(_, v)| v)
        .ok_or("missing boundary parameter")?;
    if b.is_empty() || b.len() > 70 {
        return Err("boundary must be 1..=70 characters".into());
    }
    Ok(b)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PartInfo {
    pub(crate) name: String,
    pub(crate) filename: Option<String>,
    pub(crate) ctype: Option<String>,
    pub(crate) extra: Vec<(String, String)>,
}
#[derive(Debug, PartialEq)]
pub(crate) enum Ev {
    Start(PartInfo),
    Data(Vec<u8>),
    End,
}
#[derive(PartialEq, Clone, Copy, Debug)]
enum St {
    Preamble,
    AfterDelim,
    Headers,
    Data,
    Done,
}

/// Incremental parser: `feed` any chunking of the body, get events. Buffer stays ~ one chunk + delimiter.
pub(crate) struct Mp {
    first: Vec<u8>,
    delim: Vec<u8>,
    buf: Vec<u8>,
    st: St,
    pub(crate) max_buf: usize,
}
const MAX_HEADERS: usize = 8 * 1024;
fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

impl Mp {
    pub(crate) fn new(boundary: &str) -> Mp {
        Mp {
            first: format!("--{boundary}").into_bytes(),
            delim: format!("\r\n--{boundary}").into_bytes(),
            buf: vec![],
            st: St::Preamble,
            max_buf: 0,
        }
    }
    pub(crate) fn feed(&mut self, chunk: &[u8]) -> Result<Vec<Ev>, String> {
        self.buf.extend_from_slice(chunk);
        self.max_buf = self.max_buf.max(self.buf.len());
        let mut ev = vec![];
        loop {
            match self.st {
                St::Preamble => match find(&self.buf, &self.first) {
                    Some(p) => {
                        self.buf.drain(..p + self.first.len());
                        self.st = St::AfterDelim;
                    }
                    None => {
                        let keep = self.first.len() - 1;
                        if self.buf.len() > keep {
                            let n = self.buf.len() - keep;
                            self.buf.drain(..n);
                        } // ignore the preamble
                        return Ok(ev);
                    }
                },
                St::AfterDelim => {
                    if self.buf.len() < 2 {
                        return Ok(ev);
                    }
                    if self.buf.starts_with(b"--") {
                        self.st = St::Done;
                    } else if self.buf.starts_with(b"\r\n") {
                        self.buf.drain(..2);
                        self.st = St::Headers;
                    } else {
                        return Err("garbage after boundary".into());
                    }
                }
                St::Headers => match find(&self.buf, b"\r\n\r\n") {
                    Some(p) => {
                        let head = String::from_utf8(self.buf[..p].to_vec())
                            .map_err(|_| "part headers are not UTF-8")?;
                        self.buf.drain(..p + 4);
                        ev.push(Ev::Start(parse_part_headers(&head)?));
                        self.st = St::Data;
                    }
                    None => {
                        if self.buf.len() > MAX_HEADERS {
                            return Err("part headers too large".into());
                        }
                        return Ok(ev);
                    }
                },
                St::Data => match find(&self.buf, &self.delim) {
                    Some(p) => {
                        if p > 0 {
                            ev.push(Ev::Data(self.buf[..p].to_vec()));
                        }
                        self.buf.drain(..p + self.delim.len());
                        ev.push(Ev::End);
                        self.st = St::AfterDelim;
                    }
                    None => {
                        let keep = self.delim.len() - 1; // a delimiter may be split across chunks: hold back its possible prefix
                        if self.buf.len() > keep {
                            let n = self.buf.len() - keep;
                            ev.push(Ev::Data(self.buf[..n].to_vec()));
                            self.buf.drain(..n);
                        }
                        return Ok(ev);
                    }
                },
                St::Done => {
                    self.buf.clear();
                    return Ok(ev);
                }
            }
        }
    }
    pub(crate) fn finish(&self) -> Result<(), String> {
        if self.st == St::Done {
            Ok(())
        } else {
            Err(format!(
                "body ended inside the multipart structure (state {:?})",
                self.st
            ))
        }
    }
}
pub(crate) fn parse_part_headers(head: &str) -> Result<PartInfo, String> {
    let (mut name, mut filename, mut ctype, mut extra) = (None, None, None, vec![]);
    for line in head.split("\r\n") {
        let (k, v) = line.split_once(':').ok_or("malformed part header line")?;
        match k.trim().to_ascii_lowercase().as_str() {
            "content-disposition" => {
                let (disp, ps) = parse_params(v);
                if !disp.eq_ignore_ascii_case("form-data") {
                    return Err("Content-Disposition must be form-data".into());
                }
                for (pk, pv) in ps {
                    match pk.as_str() {
                        "name" => name = Some(pv),
                        "filename" => filename = Some(pv),
                        _ => {}
                    }
                }
            }
            "content-type" => ctype = Some(v.trim().to_ascii_lowercase()),
            other => extra.push((other.to_string(), v.trim().to_string())),
        }
    }
    Ok(PartInfo {
        name: name.ok_or("part without a name")?,
        filename,
        ctype,
        extra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_part_gives_start_data_end() {
        let mut mp = Mp::new("b");
        let body = b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nhi\r\n--b--\r\n";
        let ev = mp.feed(body).unwrap();
        assert_eq!(ev.len(), 3);
        assert!(matches!(&ev[0], Ev::Start(p) if p.name == "x" && p.filename.is_none()));
        assert_eq!(ev[1], Ev::Data(b"hi".to_vec()));
        assert_eq!(ev[2], Ev::End);
        assert!(mp.finish().is_ok());
    }

    #[test]
    fn a_body_that_stops_early_is_an_error() {
        let mut mp = Mp::new("b");
        mp.feed(b"--b\r\nContent-Disposition: form-data; name=\"x\"\r\n\r\nhal")
            .unwrap();
        assert!(mp.finish().is_err());
    }

    #[test]
    fn a_part_needs_a_name_and_form_data() {
        assert!(parse_part_headers("Content-Disposition: form-data").is_err());
        assert!(parse_part_headers("Content-Disposition: attachment; name=\"x\"").is_err());
        assert!(parse_part_headers("no colon here").is_err());
    }
}
