//! Layer 5, the snapshot format: every segment byte for byte (graphs included), the memtable and the last LSN,
//! with a magic number, a version and a checksum. Decoding refuses anything it cannot trust.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::bitmap::Bitmap;
use crate::codec::{Reader, Writer};
use crate::collection::{Collection, Loc, SegHandle};
use crate::error::{DbError, Result};
use crate::graph::Graph;
use crate::schema::Record;
use crate::segment::Segment;
use crate::util::crc32;

// ============================================================ snapshot format ============================================================
const SNAPSHOT_MAGIC: &[u8; 4] = b"MVDB";
const SNAPSHOT_VERSION: u32 = 1;
pub(crate) fn encode_snapshot(
    last_lsn: u64,
    collections: &BTreeMap<String, Collection>,
) -> Vec<u8> {
    let mut w = Writer::default();
    w.0.extend_from_slice(SNAPSHOT_MAGIC);
    w.u32(SNAPSHOT_VERSION);
    w.u64(last_lsn);
    w.u32(collections.len() as u32);
    for (name, c) in collections {
        w.str(name);
        w.schema(&c.schema);
        w.u64(c.next_sid);
        w.u32(c.mem.len() as u32);
        for (id, r) in &c.mem {
            w.u64(*id);
            w.record(r);
        }
        w.u32(c.segments.len() as u32);
        for h in &c.segments {
            w.u64(h.seg.sid);
            w.u32(h.seg.len() as u32);
            for row in 0..h.seg.len() {
                w.u64(h.seg.ids[row]);
                w.record(&h.seg.record(row));
                w.u8(h.dead.get(row) as u8);
            }
            w.u8(h.seg.graph.is_some() as u8);
            if let Some(g) = &h.seg.graph {
                w.u32(g.entry);
                for layers in &g.links {
                    w.u32(layers.len() as u32);
                    for l in layers {
                        w.u32(l.len() as u32);
                        l.iter().for_each(|&x| w.u32(x));
                    }
                }
            }
        }
    }
    let crc = crc32(&w.0);
    w.u32(crc);
    w.0
}
fn decode_graph(r: &mut Reader, n: usize) -> Result<Graph> {
    let entry = r.u32()?;
    let mut links = Vec::with_capacity(n);
    for _ in 0..n {
        let layers = r.count(4)?;
        let mut node = Vec::with_capacity(layers);
        for _ in 0..layers {
            let deg = r.count(4)?;
            node.push((0..deg).map(|_| r.u32()).collect::<Result<Vec<u32>>>()?);
        }
        links.push(node);
    }
    // structural validation: a search must never index out of bounds, whatever the bytes said
    let g = Graph { links, entry };
    let top = g
        .links
        .get(entry as usize)
        .map(Vec::len)
        .ok_or(DbError::Corrupt("graph entry out of range"))?;
    for node in &g.links {
        if node.is_empty() || node.len() > top {
            return Err(DbError::Corrupt("bad node level"));
        }
        for (layer, l) in node.iter().enumerate() {
            if l.iter()
                .any(|&x| g.links.get(x as usize).is_none_or(|t| t.len() <= layer))
            {
                return Err(DbError::Corrupt("edge to a node that is not on this layer"));
            }
        }
    }
    Ok(g)
}
pub(crate) fn decode_snapshot(bytes: &[u8]) -> Result<(u64, BTreeMap<String, Collection>)> {
    if bytes.len() < 12 || &bytes[..4] != SNAPSHOT_MAGIC {
        return Err(DbError::Corrupt("not a snapshot"));
    }
    let (body, tail) = bytes.split_at(bytes.len() - 4);
    if crc32(body) != u32::from_le_bytes(tail.try_into().unwrap()) {
        return Err(DbError::Corrupt("snapshot checksum mismatch"));
    }
    let mut r = Reader { b: body, p: 4 };
    let version = r.u32()?;
    if version != SNAPSHOT_VERSION {
        return Err(DbError::Version(version));
    }
    let last_lsn = r.u64()?;
    let mut collections = BTreeMap::new();
    for _ in 0..r.count(4)? {
        let name = r.str()?;
        let schema = r.schema()?;
        let mut c = Collection::new(schema.clone());
        c.next_sid = r.u64()?;
        // every row must match the schema and every id may be live only once
        let admit = |c: &mut Collection, id: u64, rec: &Record, loc: Option<Loc>| -> Result<()> {
            c.schema
                .check_meta(&rec.meta)
                .map_err(|_| DbError::Corrupt("row violates the schema"))?;
            match loc {
                Some(l) if c.loc.insert(id, l).is_some() => {
                    Err(DbError::Corrupt("id is live twice"))
                }
                _ => Ok(()),
            }
        };
        for _ in 0..r.count(8 + schema.dim * 4)? {
            let id = r.u64()?;
            let rec = r.record(schema.dim)?;
            admit(&mut c, id, &rec, Some(Loc::Mem))?;
            c.mem.insert(id, rec);
        }
        for _ in 0..r.count(13)? {
            let sid = r.u64()?;
            let n = r.count(9 + schema.dim * 4)?;
            if n == 0 || sid >= c.next_sid || c.handle(sid).is_some() {
                return Err(DbError::Corrupt("bad segment header"));
            }
            let (mut rows, mut dead) = (Vec::with_capacity(n), Bitmap::empty(n));
            for row in 0..n {
                let id = r.u64()?;
                let rec = r.record(schema.dim)?;
                let is_dead = r.u8()? != 0;
                admit(
                    &mut c,
                    id,
                    &rec,
                    (!is_dead).then_some(Loc::Seg(sid, row as u32)),
                )?;
                if is_dead {
                    dead.set(row);
                }
                rows.push((id, rec));
            }
            let graph = match r.u8()? {
                0 => None,
                _ => Some(decode_graph(&mut r, n)?),
            };
            c.segments.push(SegHandle {
                seg: Arc::new(Segment::assemble(sid, &schema, rows, graph)),
                dead,
            });
        }
        collections.insert(name, c);
    }
    if r.p != body.len() {
        return Err(DbError::Corrupt("trailing bytes in snapshot"));
    }
    Ok((last_lsn, collections))
}
