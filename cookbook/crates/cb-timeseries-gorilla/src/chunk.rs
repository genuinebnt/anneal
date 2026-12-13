//! The chunk: a 9-byte header ("GRL1", codec id, sample count) and one bit stream with the timestamp and the value of
//! each sample interleaved. Appends are checked for order; decoding checks the header and a lying count.

use crate::bits::{BitReader, BitWriter};
use crate::timestamps::TsState;
use crate::values::{Codec, ValueCodec};

// header: "GRL1" | codec u8 | count u32 LE   (9 bytes)   then one MSB-first bit stream: [ts, value] per sample.
pub(crate) const MAGIC: &[u8; 4] = b"GRL1";

#[derive(Debug, PartialEq)]
pub(crate) enum AppendError {
    OutOfOrder { last: i64, got: i64 },
}
#[derive(Debug, PartialEq)]
pub(crate) enum DecodeError {
    BadHeader,
    Truncated,
}

pub(crate) struct Chunk {
    codec: Codec,
    ts: TsState,
    val: Box<dyn ValueCodec>,
    w: BitWriter,
    pub(crate) count: u32,
}
impl Chunk {
    pub(crate) fn new(codec: Codec) -> Self {
        Chunk {
            codec,
            ts: TsState::default(),
            val: codec.make(),
            w: BitWriter::default(),
            count: 0,
        }
    }
    /// Policy: a chunk is append-only in time. Out-of-order samples are REJECTED here (a real engine buffers and sorts them
    /// in a head block first, see the tsm_time_series_engine recipe); equal timestamps are allowed.
    pub(crate) fn append(&mut self, t: i64, v: f64) -> Result<(), AppendError> {
        if self.count > 0 && t < self.ts.prev_ts {
            return Err(AppendError::OutOfOrder {
                last: self.ts.prev_ts,
                got: t,
            });
        }
        self.append_any(t, v);
        Ok(())
    }
    /// The codec itself is order-agnostic (wrapping arithmetic); only the policy above forbids disorder.
    fn append_any(&mut self, t: i64, v: f64) {
        self.ts.put(&mut self.w, t);
        self.val.put(&mut self.w, v);
        self.count += 1;
    }
    pub(crate) fn finish(self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.push(self.codec as u8);
        out.extend_from_slice(&self.count.to_le_bytes());
        out.extend_from_slice(&self.w.buf);
        out
    }
}
pub(crate) fn decode_chunk(bytes: &[u8]) -> Result<Vec<(i64, f64)>, DecodeError> {
    if bytes.len() < 9 || &bytes[..4] != MAGIC {
        return Err(DecodeError::BadHeader);
    }
    let codec = Codec::from_id(bytes[4]).ok_or(DecodeError::BadHeader)?;
    let count = u32::from_le_bytes(bytes[5..9].try_into().unwrap()) as usize;
    // Guard against a lying count: every sample needs at least 1 bit of timestamp, so count <= 8 * payload.
    if count > 8 * (bytes.len() - 9) + 1 {
        return Err(DecodeError::Truncated);
    }
    let (mut r, mut ts, mut val) = (
        BitReader::new(&bytes[9..]),
        TsState::default(),
        codec.make(),
    );
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let t = ts.get(&mut r).ok_or(DecodeError::Truncated)?;
        let v = val.get(&mut r).ok_or(DecodeError::Truncated)?;
        out.push((t, v));
    }
    Ok(out)
}
pub(crate) fn encode_chunk(codec: Codec, ts: &[i64], vals: &[f64]) -> Vec<u8> {
    let mut c = Chunk::new(codec);
    for (&t, &v) in ts.iter().zip(vals) {
        c.append_any(t, v);
    }
    c.finish()
}

// per-stream bit accounting for the table
pub(crate) fn ts_bits(ts: &[i64]) -> usize {
    let (mut w, mut s) = (BitWriter::default(), TsState::default());
    ts.iter().for_each(|&t| s.put(&mut w, t));
    w.nbits
}
pub(crate) fn val_bits(codec: Codec, vals: &[f64]) -> usize {
    let (mut w, mut c) = (BitWriter::default(), codec.make());
    vals.iter().for_each(|&v| c.put(&mut w, v));
    w.nbits
}
