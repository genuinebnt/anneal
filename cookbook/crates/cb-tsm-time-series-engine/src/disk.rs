//! What survives a crash. The WAL is a list of checksummed, length-prefixed records (write or delete); `scan_wal`
//! stops at the first torn or corrupt one. A [`Disk`] is the WAL, the immutable blocks and the retention floor.
//! The failpoints, the engine's errors and its counters live here too.

use std::collections::BTreeMap;

use crate::codec::{Cur, crc32, decode_chunk, put_str, put_varint, zigzag};
use crate::matchers::Labels;

pub(crate) enum Record {
    Write {
        series: Vec<(u32, Labels)>,
        samples: Vec<(u32, i64, u64)>,
    },
    Delete {
        ids: Vec<u32>,
        mint: i64,
        maxt: i64,
    },
}
fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&crc32(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}
pub(crate) fn encode_record(r: &Record) -> Vec<u8> {
    let mut p = Vec::new();
    match r {
        Record::Write { series, samples } => {
            p.push(1);
            put_varint(&mut p, series.len() as u64);
            for (id, l) in series {
                put_varint(&mut p, *id as u64);
                put_varint(&mut p, l.len() as u64);
                for (k, v) in l {
                    put_str(&mut p, k);
                    put_str(&mut p, v);
                }
            }
            put_varint(&mut p, samples.len() as u64);
            for &(id, t, bits) in samples {
                put_varint(&mut p, id as u64);
                put_varint(&mut p, zigzag(t));
                p.extend_from_slice(&bits.to_le_bytes());
            }
        }
        Record::Delete { ids, mint, maxt } => {
            p.push(2);
            put_varint(&mut p, ids.len() as u64);
            ids.iter().for_each(|&i| put_varint(&mut p, i as u64));
            put_varint(&mut p, zigzag(*mint));
            put_varint(&mut p, zigzag(*maxt));
        }
    }
    frame(&p)
}
fn decode_record(p: &[u8]) -> Option<Record> {
    let mut c = Cur::new(p);
    match c.u8()? {
        1 => {
            let mut series = Vec::new();
            for _ in 0..c.varint()? {
                let id = c.varint()? as u32;
                let mut l = Vec::new();
                for _ in 0..c.varint()? {
                    l.push((c.string()?, c.string()?));
                }
                series.push((id, l));
            }
            let mut samples = Vec::new();
            for _ in 0..c.varint()? {
                samples.push((c.varint()? as u32, c.zz()?, c.u64le()?));
            }
            Some(Record::Write { series, samples })
        }
        2 => {
            let ids = (0..c.varint()?)
                .map(|_| c.varint().map(|v| v as u32))
                .collect::<Option<_>>()?;
            Some(Record::Delete {
                ids,
                mint: c.zz()?,
                maxt: c.zz()?,
            })
        }
        _ => None,
    }
}
/// Replays framed records; stops at the first short or corrupt one. Returns (records, length of the valid prefix).
pub(crate) fn scan_wal(wal: &[u8]) -> (Vec<Record>, usize) {
    let (mut recs, mut pos) = (Vec::new(), 0);
    while pos + 8 <= wal.len() {
        let len = u32::from_le_bytes(wal[pos..pos + 4].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(wal[pos + 4..pos + 8].try_into().unwrap());
        let Some(payload) = wal.get(pos + 8..pos + 8 + len) else {
            break;
        };
        if crc32(payload) != crc {
            break;
        }
        let Some(r) = decode_record(payload) else {
            break;
        };
        recs.push(r);
        pos += 8 + len;
    }
    (recs, pos)
}

// ---------------------------------------------------------------- disk model
#[derive(Clone)]
pub(crate) struct Block {
    pub(crate) id: u64,
    pub(crate) mint: i64,
    pub(crate) maxt: i64,
    pub(crate) parents: Vec<u64>,
    pub(crate) chunks: BTreeMap<u32, Vec<u8>>,
    pub(crate) tombstones: Vec<(u32, i64, i64)>,
}
impl Block {
    pub(crate) fn series_points(&self, sid: u32) -> Vec<(i64, u64)> {
        let Some(chunk) = self.chunks.get(&sid) else {
            return vec![];
        };
        let pts = decode_chunk(chunk).expect("block chunk is valid");
        pts.into_iter()
            .filter(|&(t, _)| {
                !self
                    .tombstones
                    .iter()
                    .any(|&(s, a, b)| s == sid && t >= a && t <= b)
            })
            .collect()
    }
}
#[derive(Clone)]
pub(crate) struct Disk {
    pub(crate) wal: Vec<u8>,
    pub(crate) blocks: Vec<Block>, // ascending id
    pub(crate) floor: i64,
    pub(crate) next_block: u64,
}
impl Disk {
    pub(crate) fn new() -> Self {
        Disk {
            wal: vec![],
            blocks: vec![],
            floor: i64::MIN,
            next_block: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Failpoint {
    TornWal(u64),
    AfterFlushBlock,
    AfterNewBlock,
}
#[derive(Debug, PartialEq)]
pub(crate) enum EngineError {
    TooOld { ts: i64, floor: i64 },
    SeriesLimit { limit: usize },
    Crashed,
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Stats {
    pub(crate) ooo_writes: u64,
    pub(crate) blocks_scanned: u64,
    pub(crate) blocks_total_seen: u64,
    pub(crate) flushes: u64,
    pub(crate) compactions: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(t: i64) -> Vec<u8> {
        encode_record(&Record::Write {
            series: vec![(0, vec![("__name__".into(), "m".into())])],
            samples: vec![(0, t, 1.0f64.to_bits())],
        })
    }

    #[test]
    fn replay_stops_at_a_torn_tail() {
        let mut wal = rec(1);
        let whole = wal.len();
        let second = rec(2);
        wal.extend_from_slice(&second[..second.len() - 1]);
        let (recs, valid) = scan_wal(&wal);
        assert_eq!((recs.len(), valid), (1, whole));
    }

    #[test]
    fn replay_stops_at_a_flipped_bit() {
        let mut wal = rec(1);
        wal.extend(rec(2));
        let last = wal.len() - 1;
        wal[last] ^= 1;
        assert_eq!(
            scan_wal(&wal).0.len(),
            1,
            "the checksum catches the corrupt record"
        );
    }
}
