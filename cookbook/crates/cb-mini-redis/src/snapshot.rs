//! Stage 10, snapshots. A [`Snapshot`] is a copy of the data. It can be written as an RDB-style binary file with
//! a CRC32, or as a list of commands that rebuild it (the start of a rewritten log). Files are put in place by
//! writing a temporary file, syncing it, renaming it, and syncing the directory.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::config::{IoHook, IoOp};
use crate::engine::{Engine, Value};
use crate::protocol::{B, crc32, encode_cmd};
use crate::zset::{ZSet, fmt_score};

pub(crate) struct Snapshot {
    pub(crate) map: BTreeMap<B, Value>,
    pub(crate) exp: HashMap<B, u64>,
}

/// Clone the live (non-expired) keyspace. Real Redis `fork()`s and lets the kernel copy-on-write the pages; a Rust
/// process without fork pays an O(n) clone on the executor thread, then serializes on a background thread.
pub(crate) fn snapshot_of(e: &Engine) -> Snapshot {
    let live = |k: &B| !e.expires.get(k).is_some_and(|t| t <= e.now);
    Snapshot {
        map: e
            .map
            .iter()
            .filter(|(k, _)| live(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        exp: e
            .expires
            .items
            .iter()
            .filter(|(k, _)| live(k))
            .cloned()
            .collect(),
    }
}

/// The smallest command stream that rebuilds the snapshot: this is what AOF REWRITE writes.
pub(crate) fn snapshot_to_aof(s: &Snapshot) -> Vec<u8> {
    let mut o = Vec::new();
    let mut put = |name: &str, key: &B, rest: Vec<B>| {
        let mut args = vec![name.as_bytes().to_vec(), key.clone()];
        args.extend(rest);
        o.extend(encode_cmd(&args));
    };
    for (k, v) in &s.map {
        match v {
            Value::Str(x) => put("SET", k, vec![x.clone()]),
            Value::List(l) => l
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .chunks(64)
                .for_each(|c| put("RPUSH", k, c.to_vec())),
            Value::Hash(h) => h.iter().collect::<Vec<_>>().chunks(32).for_each(|c| {
                put(
                    "HSET",
                    k,
                    c.iter()
                        .flat_map(|(f, x)| [(*f).clone(), (*x).clone()])
                        .collect(),
                )
            }),
            Value::Set(m) => m
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .chunks(64)
                .for_each(|c| put("SADD", k, c.to_vec())),
            Value::ZSet(z) => z.items().chunks(32).for_each(|c| {
                put(
                    "ZADD",
                    k,
                    c.iter()
                        .flat_map(|(m, sc)| [fmt_score(*sc).into_bytes(), m.clone()])
                        .collect(),
                )
            }),
        }
        if let Some(t) = s.exp.get(k) {
            put("PEXPIREAT", k, vec![t.to_string().into_bytes()]);
        }
    }
    o
}

pub(crate) const RDB_MAGIC: &[u8] = b"MRDB\x00\x01";

/// Binary dump: magic+version, entries `[type][has_ttl][ttl u64]?[key][value]`, 0xFF, then CRC32 of everything before it.
pub(crate) fn rdb_encode(s: &Snapshot) -> Vec<u8> {
    fn blob(o: &mut Vec<u8>, b: &[u8]) {
        o.extend((b.len() as u32).to_le_bytes());
        o.extend_from_slice(b);
    }
    let mut o = RDB_MAGIC.to_vec();
    for (k, v) in &s.map {
        let ty = match v {
            Value::Str(_) => 0,
            Value::List(_) => 1,
            Value::Hash(_) => 2,
            Value::Set(_) => 3,
            Value::ZSet(_) => 4,
        };
        o.push(ty);
        match s.exp.get(k) {
            Some(t) => {
                o.push(1);
                o.extend(t.to_le_bytes());
            }
            None => o.push(0),
        }
        blob(&mut o, k);
        match v {
            Value::Str(x) => blob(&mut o, x),
            Value::List(l) => {
                o.extend((l.len() as u32).to_le_bytes());
                l.iter().for_each(|x| blob(&mut o, x));
            }
            Value::Hash(h) => {
                o.extend((h.len() as u32).to_le_bytes());
                h.iter().for_each(|(f, x)| {
                    blob(&mut o, f);
                    blob(&mut o, x)
                });
            }
            Value::Set(m) => {
                o.extend((m.len() as u32).to_le_bytes());
                m.iter().for_each(|x| blob(&mut o, x));
            }
            Value::ZSet(z) => {
                o.extend((z.len() as u32).to_le_bytes());
                z.items().iter().for_each(|(m, sc)| {
                    o.extend(sc.to_bits().to_le_bytes());
                    blob(&mut o, m)
                });
            }
        }
    }
    o.push(0xFF);
    o.extend(crc32(&o).to_le_bytes());
    o
}

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .p
            .checked_add(n)
            .filter(|e| *e <= self.b.len())
            .ok_or("truncated snapshot")?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// the size of a collection; the server never stores an empty one
    fn count(&mut self) -> Result<u32, String> {
        match self.u32()? {
            0 => Err("empty collection".into()),
            n => Ok(n),
        }
    }
    fn blob(&mut self) -> Result<B, String> {
        let n = self.u32()? as usize; // a lying length fails in `take` before anything is allocated
        Ok(self.take(n)?.to_vec())
    }
}

pub(crate) fn rdb_decode(data: &[u8]) -> Result<Snapshot, String> {
    if data.len() < RDB_MAGIC.len() + 5 || &data[..RDB_MAGIC.len()] != RDB_MAGIC {
        return Err("bad magic".into());
    }
    let (body, tail) = data.split_at(data.len() - 4);
    if crc32(body).to_le_bytes() != tail {
        return Err("checksum mismatch".into());
    }
    let mut r = Rd {
        b: body,
        p: RDB_MAGIC.len(),
    };
    let mut s = Snapshot {
        map: BTreeMap::new(),
        exp: HashMap::new(),
    };
    loop {
        let ty = r.take(1)?[0];
        if ty == 0xFF {
            break;
        }
        let ttl = match r.take(1)?[0] {
            0 => None,
            1 => Some(r.u64()?),
            f => return Err(format!("unknown TTL flag {f}")),
        };
        let key = r.blob()?;
        let v = match ty {
            0 => Value::Str(r.blob()?),
            1 => Value::List(
                (0..r.count()?)
                    .map(|_| r.blob())
                    .collect::<Result<_, _>>()?,
            ),
            2 => {
                let mut h = BTreeMap::new();
                for _ in 0..r.count()? {
                    let field = r.blob()?;
                    if h.insert(field, r.blob()?).is_some() {
                        return Err("field twice".into());
                    }
                }
                Value::Hash(h)
            }
            3 => {
                let mut set = BTreeSet::new();
                for _ in 0..r.count()? {
                    if !set.insert(r.blob()?) {
                        return Err("member twice".into());
                    }
                }
                Value::Set(set)
            }
            4 => {
                let mut z = ZSet::default();
                for _ in 0..r.count()? {
                    let sc = f64::from_bits(r.u64()?);
                    if sc.is_nan() || !z.add(&r.blob()?, sc) {
                        return Err("NaN score or member twice".into());
                    }
                }
                Value::ZSet(z)
            }
            t => return Err(format!("unknown type {t}")),
        };
        if let Some(t) = ttl {
            s.exp.insert(key.clone(), t);
        }
        if s.map.insert(key, v).is_some() {
            return Err("key twice".into());
        }
    }
    if r.p != body.len() {
        return Err("bytes after the end marker".into());
    }
    Ok(s)
}

/// A rename survives a power cut only once the directory that holds the name is synced.
pub(crate) fn sync_dir(path: &Path, io: &IoHook) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    io.sync_all(IoOp::DirSync, &File::open(dir.unwrap_or(Path::new(".")))?)
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], io: &IoHook) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    io.sync_all(IoOp::FileSync, &f)?;
    fs::rename(&tmp, path)?; // readers see the old file or the complete new one, never a torn mix
    sync_dir(path, io)
}

#[cfg(test)]
mod hostile_tests {
    use super::*;
    use std::collections::VecDeque;
    use std::panic::catch_unwind;

    fn sample() -> Vec<u8> {
        let mut map = BTreeMap::new();
        map.insert(b"s".to_vec(), Value::Str(b"hello".to_vec()));
        map.insert(b"l".to_vec(), Value::List(VecDeque::from([b"a".to_vec(), b"b".to_vec()])));
        map.insert(b"h".to_vec(), Value::Hash(BTreeMap::from([(b"f".to_vec(), b"v".to_vec())])));
        map.insert(b"t".to_vec(), Value::Set(BTreeSet::from([b"m".to_vec(), b"n".to_vec()])));
        let mut z = ZSet::default();
        z.add(&b"x".to_vec(), 1.5);
        z.add(&b"y".to_vec(), -2.0);
        map.insert(b"z".to_vec(), Value::ZSet(z));
        let exp = HashMap::from([(b"s".to_vec(), 12345u64)]);
        rdb_encode(&Snapshot { map, exp })
    }

    /// The checksum stops accidents. A hostile or buggy writer can produce a file that passes it, so the decoder must also
    /// survive bytes that change structure (counts, lengths, types) with a CORRECT checksum: error or a snapshot, never a panic.
    #[test]
    fn bytes_that_pass_the_checksum_never_panic_the_decoder() {
        let good = sample();
        assert!(rdb_decode(&good).is_ok());
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let (mut ok, mut err) = (0, 0);
        for _ in 0..30_000 {
            let mut b = good.clone();
            let body = b.len() - 4;
            for _ in 0..1 + next() % 3 {
                let at = (next() as usize) % body;
                b[at] = next() as u8;
            }
            let cut = if next() % 4 == 0 { body - (next() as usize) % body.min(40) } else { body };
            b.truncate(cut);
            let crc = crc32(&b).to_le_bytes();
            b.extend(crc);
            match catch_unwind(|| rdb_decode(&b).is_ok()) {
                Ok(true) => ok += 1,
                Ok(false) => err += 1,
                Err(_) => panic!("decoder panicked on {b:?}"),
            }
        }
        assert!(err > 1000, "ok {ok}, err {err}");
    }
}
