//! The classic libpcap file: a 24-byte global header whose magic tells the byte order and microsecond vs nanosecond
//! timestamps, then a 16-byte header before every record. A writer, and a reader that is an iterator of records.

use crate::headers::{ParseError, R, need};

pub struct PcapWriter {
    pub(crate) buf: Vec<u8>,
    be: bool,
    #[expect(dead_code, reason = "the magic written in `new` already records it")]
    nanos: bool,
}
impl PcapWriter {
    pub fn new(be: bool, nanos: bool, snaplen: u32, linktype: u32) -> Self {
        let mut w = PcapWriter {
            buf: Vec::new(),
            be,
            nanos,
        };
        let magic = if nanos { 0xa1b2_3c4d } else { 0xa1b2_c3d4 };
        w.u32(magic);
        w.u16(2);
        w.u16(4);
        w.u32(0); // thiszone
        w.u32(0); // sigfigs
        w.u32(snaplen);
        w.u32(linktype);
        w
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend(if self.be {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        });
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend(if self.be {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        });
    }
    /// `frac` is microseconds, or nanoseconds for a nanosecond file.
    /// The file so far: the global header and every record written.
    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }
    pub fn packet(&mut self, sec: u32, frac: u32, data: &[u8], orig_len: u32) {
        self.u32(sec);
        self.u32(frac);
        self.u32(data.len() as u32);
        self.u32(orig_len);
        self.buf.extend(data);
    }
}

/// One captured packet, borrowed from the file's bytes.
pub struct PcapRecord<'a> {
    /// Seconds since the Unix epoch.
    pub sec: u32,
    /// Normalised to nanoseconds whatever the file used.
    pub nsec: u32,
    /// The packet's length on the wire (longer than `data` when the capture was cut at the snap length).
    pub orig_len: u32,
    /// The captured bytes.
    pub data: &'a [u8],
}
pub struct PcapReader<'a> {
    d: &'a [u8],
    pos: usize,
    pub(crate) be: bool,
    pub(crate) snaplen: u32,
    pub(crate) linktype: u32,
    pub(crate) nanos: bool,
    failed: bool,
}
impl<'a> PcapReader<'a> {
    pub fn open(d: &'a [u8]) -> R<PcapReader<'a>> {
        need(d, 24, "pcap global header")?;
        let (be, nanos) = match u32::from_le_bytes(d[0..4].try_into().unwrap()) {
            0xa1b2_c3d4 => (false, false),
            0xa1b2_3c4d => (false, true),
            0xd4c3_b2a1 => (true, false),
            0x4d3c_b2a1 => (true, true),
            _ => return Err(ParseError::Malformed("not a pcap file (bad magic)")),
        };
        let rd = |i: usize| {
            if be {
                u32::from_be_bytes(d[i..i + 4].try_into().unwrap())
            } else {
                u32::from_le_bytes(d[i..i + 4].try_into().unwrap())
            }
        };
        Ok(PcapReader {
            d,
            pos: 24,
            be,
            snaplen: rd(16),
            linktype: rd(20),
            nanos,
            failed: false,
        })
    }
}
impl<'a> Iterator for PcapReader<'a> {
    type Item = R<PcapRecord<'a>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.failed || self.pos == self.d.len() {
            return None;
        }
        let rd = |s: &[u8], i: usize| {
            if self.be {
                u32::from_be_bytes(s[i..i + 4].try_into().unwrap())
            } else {
                u32::from_le_bytes(s[i..i + 4].try_into().unwrap())
            }
        };
        let rest = &self.d[self.pos..];
        let res = (|| {
            need(rest, 16, "pcap record header")?;
            let (sec, frac, incl, orig) =
                (rd(rest, 0), rd(rest, 4), rd(rest, 8) as usize, rd(rest, 12));
            if incl > 262_144 || incl > orig as usize {
                return Err(ParseError::Malformed("implausible captured length"));
            }
            need(&rest[16..], incl, "pcap record body")?;
            let nsec = if self.nanos {
                frac
            } else {
                frac.checked_mul(1000)
                    .ok_or(ParseError::Malformed("bad usec"))?
            };
            if nsec >= 1_000_000_000 {
                return Err(ParseError::Malformed("fractional seconds out of range"));
            }
            Ok((
                PcapRecord {
                    sec,
                    nsec,
                    orig_len: orig,
                    data: &rest[16..16 + incl],
                },
                16 + incl,
            ))
        })();
        match res {
            Ok((r, used)) => {
                self.pos += used;
                Some(Ok(r))
            }
            Err(e) => {
                self.failed = true;
                Some(Err(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_endian_nanosecond_file_reads_back() {
        let mut w = PcapWriter::new(true, true, 64, 1);
        w.packet(5, 999_999_999, &[1, 2, 3], 60);
        let mut r = PcapReader::open(w.bytes()).unwrap();
        assert!(r.be && r.nanos);
        let rec = r.next().unwrap().unwrap();
        assert_eq!(
            (rec.sec, rec.nsec, rec.orig_len, rec.data),
            (5, 999_999_999, 60, &[1u8, 2, 3][..])
        );
        assert!(r.next().is_none());
    }

    #[test]
    fn microseconds_are_normalised_to_nanoseconds() {
        let mut w = PcapWriter::new(false, false, 64, 1);
        w.packet(1, 250, &[0], 1);
        let rec = PcapReader::open(w.bytes())
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(rec.nsec, 250_000);
    }
}
