//! Layer 1's check: 2000 random round trips of each hand-written type, the wire forms, and the error messages.

use crate::corpus::Rng;
use crate::impls::{Color, HumanDuration, Perms, parse_duration};

pub fn custom_impls_demo() {
    let mut rng = Rng(11);
    for _ in 0..2000 {
        let d = HumanDuration(rng.below(10_000_000));
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<HumanDuration>(&json).unwrap(), d);
        let c = Color(rng.next() as u8, rng.next() as u8, rng.next() as u8);
        assert_eq!(
            serde_json::from_str::<Color>(&serde_json::to_string(&c).unwrap()).unwrap(),
            c
        );
        let p = Perms(rng.below(8) as u8);
        assert_eq!(
            serde_json::from_str::<Perms>(&serde_json::to_string(&p).unwrap()).unwrap(),
            p
        );
    }
    assert_eq!(
        serde_json::to_string(&HumanDuration(5400)).unwrap(),
        "\"1h30m\""
    );
    assert_eq!(
        serde_json::from_str::<HumanDuration>("90").unwrap(),
        HumanDuration(90)
    );
    assert_eq!(
        serde_json::to_string(&Perms(0b101)).unwrap(),
        r#"["read","exec"]"#
    );
    for (input, c) in [
        (r##""#ff8000""##, Color(255, 128, 0)),
        ("[1,2,3]", Color(1, 2, 3)),
        (r#"{"b":3,"r":1,"g":2}"#, Color(1, 2, 3)),
    ] {
        assert_eq!(serde_json::from_str::<Color>(input).unwrap(), c);
    }
    // `expecting` shows up in messages; the Unexpected value says what was actually found
    let e = serde_json::from_str::<HumanDuration>("\"5x\"")
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("invalid value: string \"5x\", expected a duration like"),
        "{e}"
    );
    let e = serde_json::from_str::<Color>("true")
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("invalid type: boolean `true`, expected a colour as"),
        "{e}"
    );
    assert!(
        serde_json::from_str::<Color>("[1,2]")
            .unwrap_err()
            .to_string()
            .contains("invalid length 2, expected 3 components")
    );
    assert!(
        serde_json::from_str::<Color>(r#"{"r":1,"x":2}"#)
            .unwrap_err()
            .to_string()
            .contains("unknown field `x`, expected one of `r`, `g`, `b`")
    );
    assert!(
        serde_json::from_str::<Perms>(r#"["fly"]"#)
            .unwrap_err()
            .to_string()
            .contains("unknown variant `fly`")
    );
    for bad in ["", "h", "1", "1m1h", "1h1h", "99999999999999999999s", "1 h"] {
        assert_eq!(parse_duration(bad), None, "{bad:?}");
    }
    println!(
        "1. hand-written impls: 2000 random round trips; 5400s -> {}; error: {e}",
        serde_json::to_string(&HumanDuration(5400)).unwrap()
    );
}
