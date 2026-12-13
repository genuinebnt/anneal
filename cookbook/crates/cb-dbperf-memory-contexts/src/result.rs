//! Result rows leaving the engine. Wire format per row: `[u32 name length][u64 id][name bytes]`, little endian.

pub struct Source<'a> {
    pub ids: &'a [u64],
    pub names: &'a [&'a [u8]],
}

/// Clone every row into owned values first (what an API that returns `Vec<Row>` does), then serialize.
pub fn clone_then_serialize(src: &Source, out: &mut Vec<u8>) {
    let owned: Vec<(u64, Vec<u8>)> = src.ids.iter().zip(src.names).map(|(&i, n)| (i, n.to_vec())).collect();
    for (id, name) in &owned {
        put(out, *id, name);
    }
}

/// Serialize straight from the borrowed rows into a buffer the caller reuses.
pub fn borrowed(src: &Source, out: &mut Vec<u8>) {
    for (&id, name) in src.ids.iter().zip(src.names) {
        put(out, id, name);
    }
}

#[inline]
fn put(out: &mut Vec<u8>, id: u64, name: &[u8]) {
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(name);
}

/// Read a serialized buffer back (for the oracle).
pub fn parse(buf: &[u8]) -> Vec<(u64, Vec<u8>)> {
    let mut at = 0;
    let mut v = vec![];
    while at < buf.len() {
        let n = u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize;
        let id = u64::from_le_bytes(buf[at + 4..at + 12].try_into().unwrap());
        v.push((id, buf[at + 12..at + 12 + n].to_vec()));
        at += 12 + n;
    }
    v
}
