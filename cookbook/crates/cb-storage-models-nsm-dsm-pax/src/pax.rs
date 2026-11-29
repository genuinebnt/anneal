//! PAX: each page holds the rows NSM would put there, but inside the page every column has its own minipage. IO like
//! NSM, cache behaviour like DSM. With `dict`, the `cat` minipage is a per-page dictionary plus one-byte codes.

use crate::layout::{Layout, Pred, locate};
use crate::meter::Meter;
use crate::row::{Row, Val, decode_fixed, text};
use crate::{NCOLS, PAGE, WIDTH};

/// Header: [n u16][minipage start u16 * 5][dict_len u16] = 14 bytes.
const PAX_HDR: usize = 14;
struct PaxPage {
    buf: Vec<u8>,
}

/// PAX, plain or with a per-page dictionary for `cat`.
pub struct Pax {
    dict: bool,
    pages: Vec<PaxPage>,
    starts: Vec<usize>,
    open: Vec<Row>,
    sealed_rows: usize,
}
fn dict_of(rows: &[Row]) -> Vec<String> {
    let mut d: Vec<String> = Vec::new();
    for r in rows {
        if !d.contains(&r.cat) {
            d.push(r.cat.clone());
        }
    }
    d
}
fn dict_section(d: &[String]) -> Vec<u8> {
    let mut v = vec![d.len() as u8];
    for s in d {
        v.push(s.len() as u8);
        v.extend(s.as_bytes());
    }
    v
}
fn var_minipage(vals: &[&[u8]]) -> Vec<u8> {
    let mut v = Vec::new();
    let mut end = 0u16;
    v.extend(end.to_le_bytes());
    for s in vals {
        end += s.len() as u16;
        v.extend(end.to_le_bytes());
    }
    vals.iter().for_each(|s| v.extend(*s));
    v
}

impl Pax {
    pub fn new(dict: bool) -> Pax {
        Pax {
            dict,
            pages: Vec::new(),
            starts: Vec::new(),
            open: Vec::new(),
            sealed_rows: 0,
        }
    }
    fn minipages(&self, rows: &[Row]) -> (Vec<Vec<u8>>, usize) {
        let mut mp: Vec<Vec<u8>> = (0..3)
            .map(|c| rows.iter().flat_map(|r| r.fixed(c)).collect())
            .collect();
        let mut dict_len = 0;
        if self.dict {
            let d = dict_of(rows);
            let mut sec = dict_section(&d);
            dict_len = sec.len();
            sec.extend(
                rows.iter()
                    .map(|r| d.iter().position(|x| *x == r.cat).unwrap() as u8),
            );
            mp.push(sec);
        } else {
            mp.push(var_minipage(
                &rows.iter().map(|r| r.cat.as_bytes()).collect::<Vec<_>>(),
            ));
        }
        mp.push(var_minipage(
            &rows.iter().map(|r| r.name.as_bytes()).collect::<Vec<_>>(),
        ));
        (mp, dict_len)
    }
    fn size(&self, rows: &[Row]) -> usize {
        PAX_HDR + self.minipages(rows).0.iter().map(Vec::len).sum::<usize>()
    }
    fn seal(&mut self) {
        if self.open.is_empty() {
            return;
        }
        let (mp, dict_len) = self.minipages(&self.open);
        let mut buf = vec![0u8; PAGE];
        buf[0..2].copy_from_slice(&(self.open.len() as u16).to_le_bytes());
        let mut off = PAX_HDR;
        for (c, m) in mp.iter().enumerate() {
            buf[2 + 2 * c..4 + 2 * c].copy_from_slice(&(off as u16).to_le_bytes());
            buf[off..off + m.len()].copy_from_slice(m);
            off += m.len();
        }
        buf[12..14].copy_from_slice(&(dict_len as u16).to_le_bytes());
        self.starts.push(self.sealed_rows);
        self.sealed_rows += self.open.len();
        self.pages.push(PaxPage { buf });
        self.open.clear();
    }
    fn header(&self, m: &mut Meter, p: usize) -> (usize, [usize; NCOLS], usize) {
        let b = &self.pages[p].buf;
        let n = m.u16(0, p, b, 0);
        let mut st = [0; NCOLS];
        for (c, s) in st.iter_mut().enumerate() {
            *s = m.u16(0, p, b, 2 + 2 * c);
        }
        (n, st, m.u16(0, p, b, 12))
    }
    fn cell(
        &self,
        m: &mut Meter,
        p: usize,
        j: usize,
        c: usize,
        h: &(usize, [usize; NCOLS], usize),
    ) -> Val {
        let (n, st, dl) = h;
        let b = &self.pages[p].buf;
        match c {
            0..=2 => decode_fixed(c, m.rd(0, p, b, st[c] + j * WIDTH[c], WIDTH[c])),
            3 if self.dict => {
                let d = self.read_dict(m, p, st[3], *dl);
                let code = m.rd(0, p, b, st[3] + dl + j, 1)[0] as usize;
                Val::S(d[code].clone())
            }
            _ => {
                let o0 = m.u16(0, p, b, st[c] + 2 * j);
                let o1 = m.u16(0, p, b, st[c] + 2 * j + 2);
                text(m.rd(0, p, b, st[c] + 2 * (n + 1) + o0, o1 - o0))
            }
        }
    }
    fn read_dict(&self, m: &mut Meter, p: usize, start: usize, dl: usize) -> Vec<String> {
        let b = m.rd(0, p, &self.pages[p].buf, start, dl);
        let mut out = Vec::new();
        let mut o = 1;
        for _ in 0..b[0] {
            let l = b[o] as usize;
            out.push(String::from_utf8(b[o + 1..o + 1 + l].to_vec()).unwrap());
            o += 1 + l;
        }
        out
    }
}

impl Layout for Pax {
    fn name(&self) -> String {
        if self.dict {
            "PAX+dict".into()
        } else {
            "PAX".into()
        }
    }
    fn insert(&mut self, r: &Row) -> usize {
        self.open.push(r.clone());
        if self.size(&self.open) > PAGE {
            let last = self.open.pop().unwrap();
            self.seal();
            self.open.push(last);
        }
        1
    }
    fn finish(&mut self) {
        self.seal();
    }
    fn num_pages(&self) -> usize {
        self.pages.len()
    }
    fn project(&self, rows: &[usize], cols: &[usize], m: &mut Meter) -> Vec<Vec<Val>> {
        rows.iter()
            .map(|&r| {
                let (p, j) = locate(&self.starts, r);
                let h = self.header(m, p);
                cols.iter().map(|&c| self.cell(m, p, j, c, &h)).collect()
            })
            .collect()
    }
    fn select(&self, col: usize, pred: &Pred, m: &mut Meter) -> Vec<usize> {
        let mut out = Vec::new();
        for p in 0..self.pages.len() {
            let h = self.header(m, p);
            let (n, st, dl) = h;
            let b = &self.pages[p].buf;
            match (col, pred) {
                (0..=2, _) => {
                    let bytes = m.rd(0, p, b, st[col], n * WIDTH[col]);
                    for (j, ch) in bytes.chunks(WIDTH[col]).enumerate() {
                        if pred.test(&decode_fixed(col, ch)) {
                            out.push(self.starts[p] + j);
                        }
                    }
                }
                (3, Pred::EqStr(s)) if self.dict => {
                    let d = self.read_dict(m, p, st[3], dl);
                    let Some(code) = d.iter().position(|x| x == s) else {
                        continue;
                    }; // constant absent: skip the codes
                    let codes = m.rd(0, p, b, st[3] + dl, n);
                    out.extend(
                        codes
                            .iter()
                            .enumerate()
                            .filter(|&(_, &c)| c as usize == code)
                            .map(|(j, _)| self.starts[p] + j),
                    );
                }
                (_, Pred::EqStr(s)) => {
                    let last = m.u16(0, p, b, st[col] + 2 * n);
                    let mp = m.rd(0, p, b, st[col], 2 * (n + 1) + last);
                    let base = 2 * (n + 1);
                    for j in 0..n {
                        let o0 = u16::from_le_bytes([mp[2 * j], mp[2 * j + 1]]) as usize;
                        let o1 = u16::from_le_bytes([mp[2 * j + 2], mp[2 * j + 3]]) as usize;
                        if &mp[base + o0..base + o1] == s.as_bytes() {
                            out.push(self.starts[p] + j);
                        }
                    }
                }
                _ => panic!("unsupported predicate"),
            }
        }
        out
    }
    fn sum_col(&self, col: usize, m: &mut Meter) -> i64 {
        let mut sum = 0i64;
        for p in 0..self.pages.len() {
            let (n, st, _) = self.header(m, p);
            let bytes = m.rd(0, p, &self.pages[p].buf, st[col], n * WIDTH[col]);
            bytes
                .chunks(WIDTH[col])
                .for_each(|ch| sum = sum.wrapping_add(decode_fixed(col, ch).num()));
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::sample_rows;

    fn built(dict: bool, n: usize) -> Pax {
        let mut l = Pax::new(dict);
        sample_rows(n).iter().for_each(|r| _ = l.insert(r));
        l.finish();
        l
    }

    #[test]
    fn the_dictionary_packs_more_rows_per_page() {
        assert!(built(true, 3000).num_pages() < built(false, 3000).num_pages());
    }

    #[test]
    fn an_absent_constant_skips_the_codes_of_every_page() {
        let l = built(true, 3000);
        let mut m = Meter::default();
        assert!(
            l.select(3, &Pred::EqStr("absent".into()), &mut m)
                .is_empty()
        );
        let mut hit = Meter::default();
        l.select(3, &Pred::EqStr("books".into()), &mut hit);
        assert!(
            m.bytes() < hit.bytes(),
            "only headers and dictionaries were read"
        );
    }

    #[test]
    fn a_tuple_stays_inside_one_page() {
        let l = built(false, 3000);
        let mut m = Meter::default();
        l.project(&[2999], &[0, 1, 2, 3, 4], &mut m);
        assert_eq!(m.pages(), 1);
    }
}
