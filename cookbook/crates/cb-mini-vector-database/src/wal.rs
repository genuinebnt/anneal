//! Layer 2, the write-ahead log: `[len][crc32][lsn, op]` frames. Reading stops at a torn tail; a complete frame
//! with a bad checksum and more data after it is corruption and is reported.

use crate::codec::{Reader, Writer};
use crate::error::{DbError, Result};
use crate::schema::{Record, Schema};
use crate::util::crc32;

// ============================================================ write-ahead log ============================================================
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum WalOp {
    Create(String, Schema),
    Put(String, u64, Record),
    Delete(String, u64),
}
pub(crate) fn encode_frame(lsn: u64, op: &WalOp) -> Vec<u8> {
    let mut p = Writer::default();
    p.u64(lsn);
    match op {
        WalOp::Create(name, schema) => {
            p.u8(1);
            p.str(name);
            p.schema(schema);
        }
        WalOp::Put(name, id, rec) => {
            p.u8(2);
            p.str(name);
            p.u64(*id);
            p.u32(rec.vector.len() as u32);
            p.record(rec);
        }
        WalOp::Delete(name, id) => {
            p.u8(3);
            p.str(name);
            p.u64(*id);
        }
    }
    let mut frame = Writer::default();
    frame.u32(p.0.len() as u32);
    frame.u32(crc32(&p.0));
    frame.0.extend(p.0);
    frame.0
}
fn decode_payload(payload: &[u8]) -> Result<(u64, WalOp)> {
    let mut r = Reader { b: payload, p: 0 };
    let lsn = r.u64()?;
    let op = match r.u8()? {
        1 => WalOp::Create(r.str()?, r.schema()?),
        2 => {
            let (name, id) = (r.str()?, r.u64()?);
            let dim = r.count(4)?;
            WalOp::Put(name, id, r.record(dim)?)
        }
        3 => WalOp::Delete(r.str()?, r.u64()?),
        _ => return Err(DbError::Corrupt("unknown wal op")),
    };
    if r.p != payload.len() {
        return Err(DbError::Corrupt("trailing bytes in wal frame"));
    }
    Ok((lsn, op))
}
/// Returns the decoded operations and the length of the valid prefix. An incomplete or bad FINAL frame is a torn write; a bad frame with
/// data after it is corruption.
pub(crate) fn read_wal(wal: &[u8]) -> Result<(Vec<(u64, WalOp)>, usize)> {
    let (mut ops, mut p) = (vec![], 0);
    while wal.len() - p >= 8 {
        let len = u32::from_le_bytes(wal[p..p + 4].try_into().unwrap()) as usize;
        let crc = u32::from_le_bytes(wal[p + 4..p + 8].try_into().unwrap());
        let Some(end) = (p + 8).checked_add(len).filter(|&e| e <= wal.len()) else {
            break;
        };
        if crc32(&wal[p + 8..end]) != crc {
            if end < wal.len() {
                return Err(DbError::Corrupt(
                    "checksum mismatch in the middle of the wal",
                ));
            }
            break;
        }
        ops.push(decode_payload(&wal[p + 8..end])?);
        p = end;
    }
    Ok((ops, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Metric, Schema};

    fn log() -> Vec<u8> {
        let mut wal = encode_frame(
            1,
            &WalOp::Create("c".into(), Schema::new(2, Metric::L2, &[])),
        );
        wal.extend(encode_frame(2, &WalOp::Delete("c".into(), 7)));
        wal
    }

    #[test]
    fn frames_round_trip_with_their_lsns() {
        let (ops, used) = read_wal(&log()).unwrap();
        assert_eq!(used, log().len());
        assert_eq!(ops.iter().map(|(lsn, _)| *lsn).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(ops[1].1, WalOp::Delete("c".into(), 7));
    }

    #[test]
    fn a_torn_tail_is_cut_off_but_damage_in_the_middle_is_reported() {
        let wal = log();
        let (ops, used) = read_wal(&wal[..wal.len() - 3]).unwrap();
        assert_eq!(ops.len(), 1);
        assert!(used < wal.len() - 3);
        let mut bad = wal.clone();
        bad[10] ^= 1; // inside the first frame's payload
        assert!(matches!(read_wal(&bad), Err(DbError::Corrupt(_))));
    }
}
