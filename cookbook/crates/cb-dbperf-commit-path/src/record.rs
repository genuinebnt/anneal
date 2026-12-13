//! Record: `[len u32][crc u32][lsn u64][payload]`, little endian. The CRC covers len, lsn and payload.
//! A zero-filled region (a preallocated log) never parses: the CRC of an empty record is not zero.

use crate::crc;

pub const HEADER: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checksum {
    None,
    Bytewise,
    Slice8,
}

fn sum(cs: Checksum, len: u32, lsn: u64, payload: &[u8]) -> u32 {
    let f = match cs {
        Checksum::None => return 0,
        Checksum::Bytewise => crc::bytewise,
        Checksum::Slice8 => crc::slice8,
    };
    let c = f(0, &len.to_le_bytes());
    let c = f(c, &lsn.to_le_bytes());
    f(c, payload)
}

pub fn encode(out: &mut Vec<u8>, lsn: u64, payload: &[u8], cs: Checksum) {
    let len = payload.len() as u32;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&sum(cs, len, lsn, payload).to_le_bytes());
    out.extend_from_slice(&lsn.to_le_bytes());
    out.extend_from_slice(payload);
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rec {
    pub lsn: u64,
    pub start: usize,
    pub end: usize,
}

impl Rec {
    pub fn payload<'a>(&self, buf: &'a [u8]) -> &'a [u8] {
        &buf[self.start + HEADER..self.end]
    }
}

/// Read records from the front until the first one that is torn, corrupt or missing. Returns them and the valid prefix length.
pub fn scan(buf: &[u8]) -> (Vec<Rec>, usize) {
    let mut recs = Vec::new();
    let mut at = 0;
    while at + HEADER <= buf.len() {
        let len = u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
        let crc = u32::from_le_bytes(buf[at + 4..at + 8].try_into().unwrap());
        let lsn = u64::from_le_bytes(buf[at + 8..at + 16].try_into().unwrap());
        let end = match at.checked_add(HEADER).and_then(|x| x.checked_add(len as usize)) {
            Some(e) if e <= buf.len() => e,
            _ => break,
        };
        if sum(Checksum::Slice8, len, lsn, &buf[at + HEADER..end]) != crc {
            break;
        }
        recs.push(Rec { lsn, start: at, end });
        at = end;
    }
    (recs, at)
}
