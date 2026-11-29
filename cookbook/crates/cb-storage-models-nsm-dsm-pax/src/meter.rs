//! The meter. Every read of table bytes goes through `Meter::rd`, which records the distinct pages touched (the IO
//! cost), the distinct 64-byte cache lines touched (the memory cost) and the bytes read.

use std::collections::HashSet;

use crate::LINE;

/// What a query touched: distinct (file, page) pairs, distinct (file, page, line) triples, and bytes.
#[derive(Default, Clone)]
pub struct Meter {
    pub(crate) pages: HashSet<(usize, usize)>,
    pub(crate) lines: HashSet<(usize, usize, usize)>,
    pub(crate) bytes: usize,
}

impl Meter {
    /// Distinct pages touched: the IO cost.
    pub fn pages(&self) -> usize {
        self.pages.len()
    }
    /// Distinct 64-byte cache lines touched: the memory cost.
    pub fn lines(&self) -> usize {
        self.lines.len()
    }
    /// Bytes read.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    /// Reads `len` bytes at `off` of page `page` of file `file` (DSM has one file per column), and records them.
    pub(crate) fn rd<'a>(
        &mut self,
        file: usize,
        page: usize,
        buf: &'a [u8],
        off: usize,
        len: usize,
    ) -> &'a [u8] {
        if len > 0 {
            self.pages.insert((file, page));
            for l in off / LINE..=(off + len - 1) / LINE {
                self.lines.insert((file, page, l));
            }
        }
        self.bytes += len;
        &buf[off..off + len]
    }
    pub(crate) fn u16(&mut self, file: usize, page: usize, buf: &[u8], off: usize) -> usize {
        let b = self.rd(file, page, buf, off, 2);
        u16::from_le_bytes([b[0], b[1]]) as usize
    }
}

/// The sum of many meters: what one kind of query cost on one layout.
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Cost {
    pub(crate) pages: usize,
    pub(crate) lines: usize,
    pub(crate) bytes: usize,
}

impl Cost {
    pub(crate) fn add(&mut self, m: &Meter) {
        self.pages += m.pages.len();
        self.lines += m.lines.len();
        self.bytes += m.bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_across_a_line_boundary_touches_two_lines() {
        let buf = vec![0u8; 256];
        let mut m = Meter::default();
        m.rd(0, 0, &buf, 60, 8); // bytes 60..68 straddle lines 0 and 1
        assert_eq!((m.pages(), m.lines(), m.bytes()), (1, 2, 8));
    }

    #[test]
    fn pages_and_lines_count_once_bytes_every_time() {
        let buf = vec![0u8; 256];
        let mut m = Meter::default();
        m.rd(0, 0, &buf, 0, 4);
        m.rd(0, 0, &buf, 0, 4);
        m.rd(1, 0, &buf, 0, 4); // the same offsets in another file are another page
        assert_eq!((m.pages(), m.lines(), m.bytes()), (2, 2, 12));
    }
}
