//! Check: known DER encodings, non-DER inputs rejected, and random structures that round-trip byte for byte.

use crate::Rng;
use crate::corpus::gen_der;
use crate::der::{Der, DerError, decode, encode, tlv};

pub fn der_round_trips() -> String {
    assert_eq!(
        encode(&Der::Oid(vec![1, 2, 840, 113549, 1, 1, 11])),
        [
            0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b
        ]
    );
    assert_eq!(encode(&Der::uint(0)), [2, 1, 0]);
    assert_eq!(encode(&Der::uint(127)), [2, 1, 127]);
    assert_eq!(
        encode(&Der::uint(128)),
        [2, 2, 0, 128],
        "positive numbers with the top bit set need a leading 00"
    );
    assert_eq!(encode(&Der::uint(65537)), [2, 3, 1, 0, 1]);
    assert_eq!(encode(&Der::Int(vec![0xff])), [2, 1, 0xff], "-1");
    assert_eq!(
        encode(&Der::Octets(vec![7; 200]))[..3],
        [4, 0x81, 200],
        "long-form length"
    );
    assert_eq!(encode(&Der::Octets(vec![7; 300]))[..4], [4, 0x82, 1, 44]);
    assert_eq!(
        decode(&[0x30, 0x06, 0x02, 0x01, 0x05, 0x01, 0x01, 0xff]).unwrap(),
        Der::Seq(vec![Der::Int(vec![5]), Der::Bool(true)])
    );
    let bad: [(&[u8], &str); 12] = [
        (
            &[0x04, 0x81, 0x01, 0x41],
            "long-form length for a short value",
        ),
        (&[0x04, 0x82, 0x00, 0x90], "leading zero in length"),
        (&[0x30, 0x80, 0x00, 0x00], "indefinite length"),
        (&[0x02, 0x02, 0x00, 0x01], "padded integer"),
        (&[0x02, 0x02, 0xff, 0x80], "padded negative integer"),
        (&[0x02, 0x00], "empty integer"),
        (&[0x01, 0x01, 0x01], "BOOLEAN true must be FF"),
        (
            &[0x03, 0x02, 0x03, 0xff],
            "BIT STRING padding bits not zero",
        ),
        (
            &[0x06, 0x03, 0x2a, 0x80, 0x01],
            "OID subidentifier with leading 0x80",
        ),
        (&[0x04, 0x05, 0x41], "length past end of input"),
        (&[0x05, 0x00, 0x00], "trailing byte"),
        (
            &[0x24, 0x03, 0x04, 0x01, 0x41],
            "constructed OCTET STRING (BER only)",
        ),
    ];
    for (b, why) in bad {
        assert!(decode(b).is_err(), "must reject: {why}");
    }
    let deep = (0..40).fold(vec![0x05, 0x00], |acc, _| tlv(0x30, &acc));
    assert_eq!(decode(&deep), Err(DerError::TooDeep));
    let mut rng = Rng(0xDE12_0001);
    for _ in 0..2000 {
        let d = gen_der(&mut rng, 0);
        let bytes = encode(&d);
        let back = decode(&bytes).unwrap_or_else(|e| panic!("decode failed {e:?} for {d:?}"));
        assert_eq!(back, d);
        assert_eq!(
            encode(&back),
            bytes,
            "DER is canonical: re-encoding is byte-identical"
        );
    }

    "-- DER: known encodings OK, 12 non-DER inputs rejected, 2000 random structures round-trip byte-exactly".to_string()
}
