//! The simulated disk and the two logs on it. `Disk` is a struct of byte vectors, so a crash can be injected at an
//! exact point. The WAL is a list of `[len][crc32][payload]` records; the manifest is the atomic commit point that
//! names the live segments, their dead ids and where WAL replay starts.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::format::{FormatError, Rd, check_crc, crc32};
use crate::segment::Segment;

/// Everything that would be on disk: segment files by generation, the manifest and the WAL.
#[derive(Clone, Default)]
pub(crate) struct Disk {
    pub(crate) files: BTreeMap<u64, Vec<u8>>,
    pub(crate) manifest: Vec<u8>, // replaced atomically (rename)
    pub(crate) wal: Vec<u8>,
}
/// One WAL record: `[len][crc32][op, id, vector bits]`; op 1 is a put, op 2 a delete.
pub(crate) fn encode_wal(op: u8, id: u64, v: Option<&[f32]>) -> Vec<u8> {
    let mut payload = vec![op];
    payload.extend_from_slice(&id.to_le_bytes());
    if let Some(v) = v {
        for x in v {
            payload.extend_from_slice(&x.to_bits().to_le_bytes());
        }
    }
    let mut rec = (payload.len() as u32).to_le_bytes().to_vec();
    rec.extend_from_slice(&crc32(&payload).to_le_bytes());
    rec.extend(payload);
    rec
}
pub(crate) enum WalOp {
    Put(u64, Vec<f32>),
    Del(u64),
}

/// Reads records from `start`; returns the ops and the offset of the first byte that is NOT a complete valid record.
pub(crate) fn replay_wal(wal: &[u8], start: usize, dim: usize) -> (Vec<WalOp>, usize) {
    let (mut ops, mut p) = (vec![], start);
    loop {
        let mut r = Rd::new(wal, p);
        let (Ok(len), Ok(crc)) = (r.u32(), r.u32()) else {
            break;
        };
        let Ok(payload) = r.take(len as usize) else {
            break;
        };
        if crc32(payload) != crc || payload.len() < 9 {
            break;
        }
        let id = u64::from_le_bytes(payload[1..9].try_into().unwrap());
        match payload[0] {
            1 if payload.len() == 9 + dim * 4 => {
                let v = payload[9..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_bits(u32::from_le_bytes(*c)))
                    .collect();
                ops.push(WalOp::Put(id, v));
            }
            2 if payload.len() == 9 => ops.push(WalOp::Del(id)),
            _ => break,
        }
        p = r.pos();
    }
    (ops, p)
}
/// The manifest: `VMAN | version | wal_start | segments (gid, dead ids) | crc32`.
pub(crate) fn encode_manifest(wal_start: usize, segs: &[Arc<Segment>]) -> Vec<u8> {
    let mut b = b"VMAN".to_vec();
    b.extend_from_slice(&1u32.to_le_bytes());
    b.extend_from_slice(&(wal_start as u64).to_le_bytes());
    b.extend_from_slice(&(segs.len() as u32).to_le_bytes());
    for s in segs {
        b.extend_from_slice(&s.gid.to_le_bytes());
        let dead_ids: Vec<u64> = (0..s.graph.n() as u32)
            .filter(|&i| s.is_dead(i))
            .map(|i| s.graph.ids[i as usize])
            .collect();
        b.extend_from_slice(&(dead_ids.len() as u32).to_le_bytes());
        for id in dead_ids {
            b.extend_from_slice(&id.to_le_bytes());
        }
    }
    let c = crc32(&b);
    b.extend_from_slice(&c.to_le_bytes());
    b
}
/// The segments a manifest names: each generation with the ids that are dead in it.
pub(crate) type ManifestSegs = Vec<(u64, Vec<u64>)>;

pub(crate) fn decode_manifest(bytes: &[u8]) -> Result<(usize, ManifestSegs), FormatError> {
    if bytes.len() < 4 || &bytes[..4] != b"VMAN" {
        return Err(FormatError::BadMagic);
    }
    let body = check_crc(bytes)?;
    let mut r = Rd::new(body, 4);
    let v = r.u32()?;
    if v != 1 {
        return Err(FormatError::Version(v));
    }
    let wal_start = r.u64()? as usize;
    let n = r.u32()?;
    let mut segs = vec![];
    for _ in 0..n {
        let gid = r.u64()?;
        let nd = r.u32()?;
        segs.push((
            gid,
            (0..nd).map(|_| r.u64()).collect::<Result<Vec<_>, _>>()?,
        ));
    }
    Ok((wal_start, segs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_stops_at_a_torn_tail_and_reports_where_the_valid_prefix_ends() {
        let mut wal = encode_wal(1, 7, Some(&[1.0, 2.0]));
        wal.extend(encode_wal(2, 7, None));
        let valid = wal.len();
        let next = encode_wal(1, 8, Some(&[3.0, 4.0]));
        wal.extend_from_slice(&next[..next.len() - 1]); // the crash cut the last byte
        let (ops, end) = replay_wal(&wal, 0, 2);
        assert_eq!(end, valid);
        assert!(matches!(ops.as_slice(), [WalOp::Put(7, v), WalOp::Del(7)] if v == &[1.0, 2.0]));
    }

    #[test]
    fn replay_stops_at_a_record_of_the_wrong_dimension() {
        let wal = encode_wal(1, 1, Some(&[1.0, 2.0, 3.0]));
        let (ops, end) = replay_wal(&wal, 0, 2);
        assert!(ops.is_empty());
        assert_eq!(end, 0);
    }

    #[test]
    fn an_empty_manifest_round_trips() {
        let bytes = encode_manifest(123, &[]);
        assert_eq!(decode_manifest(&bytes), Ok((123, vec![])));
        assert_eq!(decode_manifest(b"VMAX"), Err(FormatError::BadMagic));
    }
}
