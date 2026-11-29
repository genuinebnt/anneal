//! Layer 5a: exact bytes pin the wire format, then 2000 random nested items round-trip through "tiny" and JSON.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::corpus::{Item, Rng, Shape, rand_item};
use crate::format::{T_ENUM, T_SINT, T_SOME, T_STR, T_TRUE, T_UINT, from_bytes, to_bytes};

pub fn format_demo() {
    // exact bytes for tiny cases pin the wire format down
    assert_eq!(to_bytes(&300u32).unwrap(), [T_UINT, 0xac, 0x02]);
    assert_eq!(to_bytes(&-1i32).unwrap(), [T_SINT, 1]); // zigzag(-1) = 1
    assert_eq!(to_bytes("hi").unwrap(), [T_STR, 2, b'h', b'i']);
    assert_eq!(to_bytes(&Some(true)).unwrap(), [T_SOME, T_TRUE]);
    assert_eq!(to_bytes(&Shape::Circle(0.0)).unwrap()[..2], [T_ENUM, 1]);
    for v in [0u64, 1, 127, 128, 16_383, 16_384, u64::MAX] {
        assert_eq!(from_bytes::<u64>(&to_bytes(&v).unwrap()).unwrap(), v);
    }
    for v in [0i64, -1, 1, i64::MIN, i64::MAX] {
        assert_eq!(from_bytes::<i64>(&to_bytes(&v).unwrap()).unwrap(), v);
    }

    let mut rng = Rng(0xfeed_beef);
    let (mut bin_total, mut json_total, mut nested) = (0usize, 0usize, 0usize);
    for _ in 0..2000 {
        let item = rand_item(&mut rng, 3);
        nested += item.child.is_some() as usize;
        let bin = to_bytes(&item).unwrap();
        assert_eq!(from_bytes::<Item>(&bin).unwrap(), item, "binary round trip");
        let json = serde_json::to_vec(&item).unwrap();
        assert_eq!(
            serde_json::from_slice::<Item>(&json).unwrap(),
            item,
            "json round trip of the same hand-written types"
        );
        bin_total += bin.len();
        json_total += json.len();
    }
    assert!(
        bin_total * 2 < json_total,
        "positional + varint should be well under half of JSON"
    );
    println!(
        "5a. format: 2000 random nested Items ({nested} with children): tiny {bin_total} B vs JSON {json_total} B ({:.0}%)",
        100.0 * bin_total as f64 / json_total as f64
    );

    // the other containers and the Option/unit edge cases through the same derive-driven path
    let mut m: BTreeMap<String, Vec<Option<(u8, bool)>>> = BTreeMap::new();
    m.insert("k".into(), vec![None, Some((1, true))]);
    assert_eq!(
        from_bytes::<BTreeMap<String, Vec<Option<(u8, bool)>>>>(&to_bytes(&m).unwrap()).unwrap(),
        m
    );
    assert_eq!(
        from_bytes::<Option<Option<()>>>(&to_bytes(&Some(None::<()>)).unwrap()).unwrap(),
        Some(None)
    );
    assert_eq!(
        from_bytes::<[u8; 3]>(&to_bytes(&[1u8, 2, 3]).unwrap()).unwrap(),
        [1, 2, 3]
    );
    // type mismatch is an error with a position, not garbage
    let e = from_bytes::<String>(&to_bytes(&5u8).unwrap())
        .unwrap_err()
        .to_string();
    assert!(
        e.starts_with("at byte 2: invalid type: integer `5`, expected a string"),
        "{e}"
    );
    // zero-copy from the binary buffer too
    #[derive(Deserialize)]
    struct Borrowing<'a> {
        name: &'a str,
        #[serde(borrow)]
        tags: Vec<&'a str>,
    }
    let buf = to_bytes(&("alice", vec!["x", "yy"])).unwrap();
    let b: Borrowing = from_bytes(&buf).unwrap();
    let range = buf.as_ptr() as usize..buf.as_ptr() as usize + buf.len();
    assert!(
        range.contains(&(b.name.as_ptr() as usize))
            && b.tags
                .iter()
                .all(|t| range.contains(&(t.as_ptr() as usize)))
    );
}
