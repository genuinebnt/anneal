//! Bytes: the key and value types, a CRC32, bounds-checked reads of untrusted bytes, and the one record layout
//! that the log and the tables share: `[tag][klen][key][vlen][value]`.

use crate::error::{KvError, Result};

pub(crate) type Key = Vec<u8>;
pub(crate) type Val = Option<Vec<u8>>; // None = tombstone
pub(crate) type Entry = (Key, Val);

pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

// ---------- bounds-checked decoding: every read of untrusted bytes goes through `take` ----------
pub(crate) fn take<'a>(buf: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8]> {
    let end = pos
        .checked_add(n)
        .ok_or(KvError::Corrupt("length overflow"))?;
    let s = buf.get(*pos..end).ok_or(KvError::Corrupt("short buffer"))?;
    *pos = end;
    Ok(s)
}
pub(crate) fn take_u32(buf: &[u8], pos: &mut usize) -> Result<u32> {
    let b = take(buf, pos, 4)?
        .try_into()
        .map_err(|_| KvError::Corrupt("u32"))?;
    Ok(u32::from_le_bytes(b))
}
pub(crate) fn take_u64(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let b = take(buf, pos, 8)?
        .try_into()
        .map_err(|_| KvError::Corrupt("u64"))?;
    Ok(u64::from_le_bytes(b))
}

/// One record layout shared by the WAL payload and the SSTable data block: [tag][klen][key][vlen][value]
pub(crate) fn encode_entry(key: &[u8], val: Option<&[u8]>, out: &mut Vec<u8>) {
    out.push(val.is_some() as u8);
    out.extend((key.len() as u32).to_le_bytes());
    out.extend_from_slice(key);
    let v = val.unwrap_or(&[]);
    out.extend((v.len() as u32).to_le_bytes());
    out.extend_from_slice(v);
}
pub(crate) fn decode_entry(buf: &[u8], pos: &mut usize) -> Result<Entry> {
    let tag = take(buf, pos, 1)?[0];
    let klen = take_u32(buf, pos)? as usize;
    let key = take(buf, pos, klen)?.to_vec();
    let vlen = take_u32(buf, pos)? as usize;
    let val = take(buf, pos, vlen)?.to_vec();
    match tag {
        1 => Ok((key, Some(val))),
        0 => Ok((key, None)),
        _ => Err(KvError::Corrupt("bad record tag")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b""),
            0,
            "which is why an empty frame must end the log"
        );
    }

    #[test]
    fn a_record_and_a_tombstone_round_trip() {
        let mut buf = Vec::new();
        encode_entry(b"key", Some(b"value"), &mut buf);
        encode_entry(b"gone", None, &mut buf);
        let mut pos = 0;
        assert_eq!(
            decode_entry(&buf, &mut pos).unwrap(),
            (b"key".to_vec(), Some(b"value".to_vec()))
        );
        assert_eq!(
            decode_entry(&buf, &mut pos).unwrap(),
            (b"gone".to_vec(), None)
        );
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn decoding_never_reads_past_the_buffer() {
        let mut buf = Vec::new();
        encode_entry(b"key", Some(b"value"), &mut buf);
        for cut in 0..buf.len() {
            assert!(
                matches!(decode_entry(&buf[..cut], &mut 0), Err(KvError::Corrupt(_))),
                "cut at {cut}"
            );
        }
        buf[0] = 7;
        assert!(matches!(
            decode_entry(&buf, &mut 0),
            Err(KvError::Corrupt("bad record tag"))
        ));
        assert!(matches!(
            take(&[1, 2], &mut 1, usize::MAX),
            Err(KvError::Corrupt("length overflow"))
        ));
    }
}
