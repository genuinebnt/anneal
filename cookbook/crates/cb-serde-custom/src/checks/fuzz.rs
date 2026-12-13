//! Layer 5b: malformed input of every kind is an error with a position, never a panic, an endless loop or a huge
//! allocation.

use std::collections::BTreeMap;

use crate::corpus::{Item, Rng, Shape, rand_item};
use crate::format::{
    Error, Result, T_ENUM, T_NONE, T_SEQ, T_SOME, T_STR, T_UINT, T_UNIT, from_bytes, to_bytes,
};

pub fn fuzz_demo() {
    let mut rng = Rng(0xbad_f00d);
    let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut classify = |r: Result<Item>| match r {
        Ok(_) => *kinds.entry("ok").or_default() += 1,
        Err(e) => {
            let _ = e.to_string(); // formatting must not panic either
            *kinds
                .entry(match e {
                    Error::Message(_) => "message",
                    Error::At { .. } => "at",
                    Error::Eof { .. } => "eof",
                    Error::BadTag { .. } => "bad-tag",
                    Error::Utf8 { .. } => "utf8",
                    Error::VarintOverflow { .. } => "varint",
                    Error::LengthTooLarge { .. } => "length",
                    Error::TooDeep { .. } => "deep",
                    Error::Trailing { .. } => "trailing",
                    Error::UnreadItems { .. } => "unread",
                    Error::Unsupported(_) => "unsupported",
                })
                .or_default() += 1;
        }
    };
    let mut cases = 0usize;
    for _ in 0..150 {
        let good = to_bytes(&rand_item(&mut rng, 2)).unwrap();
        // 1. every truncation must be an Eof-style error (never Ok: the value is incomplete) and never panic
        for cut in (0..good.len()).step_by(3) {
            let r = from_bytes::<Item>(&good[..cut]);
            assert!(
                r.is_err(),
                "truncated input at {cut}/{} decoded successfully",
                good.len()
            );
            if let Err(Error::Eof { pos }) = r {
                assert!(pos <= cut, "error position {pos} beyond input end {cut}");
            }
            classify(r);
            cases += 1;
        }
        // 2. random byte flips and 3. extra trailing garbage
        for _ in 0..40 {
            let mut bad = good.clone();
            for _ in 0..1 + rng.below(3) {
                let i = rng.below(bad.len() as u64) as usize;
                bad[i] = rng.next() as u8;
            }
            classify(from_bytes::<Item>(&bad));
            cases += 1;
        }
        let mut extra = good.clone();
        extra.push(0);
        assert!(matches!(
            from_bytes::<Item>(&extra),
            Err(Error::Trailing { n: 1, .. })
        ));
    }
    // 4. pure noise, with a bias to small tag bytes so the decoder gets past the first byte
    for _ in 0..3000 {
        let noise: Vec<u8> = (0..rng.below(64))
            .map(|_| {
                if rng.below(2) == 0 {
                    rng.below(14) as u8
                } else {
                    rng.next() as u8
                }
            })
            .collect();
        classify(from_bytes::<Item>(&noise));
        cases += 1;
    }
    // 5. targeted attacks
    let huge_len = [&[T_SEQ][..], &[0xff; 9], &[0x01]].concat();
    assert!(
        matches!(
            from_bytes::<Vec<u8>>(&huge_len),
            Err(Error::LengthTooLarge { pos: 1, .. })
        ),
        "{:?}",
        from_bytes::<Vec<u8>>(&huge_len)
    );
    let long_varint = [&[T_UINT][..], &[0x80; 12]].concat();
    assert!(matches!(
        from_bytes::<u64>(&long_varint),
        Err(Error::VarintOverflow { .. })
    ));
    let overflow = [&[T_UINT][..], &[0xff; 9], &[0x02]].concat(); // 10th byte carries >1 bit
    assert!(matches!(
        from_bytes::<u64>(&overflow),
        Err(Error::VarintOverflow { .. })
    ));
    let deep = vec![T_SOME; 100_000];
    assert!(from_bytes::<Option<Option<u8>>>(&deep).is_err());
    let mut nest = vec![T_SOME; 100_000];
    nest.push(T_NONE);
    assert!(from_bytes::<Box<Item>>(&nest).is_err()); // wrong type, but must fail cleanly rather than overflow
    let bad_utf8 = [T_STR, 2, 0xff, 0xfe];
    assert_eq!(from_bytes::<String>(&bad_utf8), Err(Error::Utf8 { pos: 2 }));
    let bad_variant = [T_ENUM, 99, T_UNIT];
    let e = from_bytes::<Shape>(&bad_variant).unwrap_err().to_string();
    assert!(e.contains("at byte") && e.contains("`99`"), "{e}");
    let e = from_bytes::<u8>(&[T_UINT, 0x80, 0x02])
        .unwrap_err()
        .to_string(); // 256 does not fit u8
    assert!(
        e.starts_with("at byte 3: invalid value: integer `256`"),
        "{e}"
    );
    assert!(
        from_bytes::<u8>(&[])
            .unwrap_err()
            .to_string()
            .contains("unexpected end of input")
    );
    println!("5b. fuzz: {cases} malformed inputs, no panics; outcomes {kinds:?}");
}
