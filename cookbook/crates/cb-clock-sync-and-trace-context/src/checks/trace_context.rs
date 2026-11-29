//! The trace-context checks: a table of good and bad `traceparent` headers, a round-trip and mutation fuzz,
//! and the `tracestate` rules (update moves to the front, duplicates rejected, the 32-member cap).

use crate::Rng;
use crate::trace_context::{TpError, TraceParent, TraceState};

pub fn demo_traceparent_validation() {
    let good = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
    let tp = TraceParent::parse(good).unwrap();
    assert_eq!(tp.trace_id, 0x4bf92f3577b34da6a3ce929d0e0e4736);
    assert_eq!(tp.parent_id, 0x00f067aa0ba902b7);
    assert!(tp.sampled());
    assert_eq!(tp.to_string(), good, "format(parse(x)) == x");

    let cases: Vec<(&str, &str, Result<(), TpError>)> = vec![
        (
            "uppercase hex",
            "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01",
            Err(TpError::NotLowerHex("trace-id")),
        ),
        (
            "all-zero trace id",
            "00-00000000000000000000000000000000-00f067aa0ba902b7-01",
            Err(TpError::ZeroTraceId),
        ),
        (
            "all-zero parent id",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
            Err(TpError::ZeroParentId),
        ),
        (
            "version ff",
            "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            Err(TpError::ForbiddenVersion),
        ),
        (
            "too short",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-1",
            Err(TpError::TooShort),
        ),
        (
            "v00 with trailing data",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-extra",
            Err(TpError::BadLength),
        ),
        (
            "wrong separator",
            "00_4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            Err(TpError::BadSeparator),
        ),
        (
            "non-hex flags",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-0g",
            Err(TpError::NotLowerHex("flags")),
        ),
        (
            "plus sign sneaks past from_str_radix",
            "00-+bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            Err(TpError::NotLowerHex("trace-id")),
        ),
        (
            "future version 01 + extra field",
            "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-what-the-future-holds",
            Ok(()),
        ),
        (
            "future version, junk not after '-'",
            "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01x",
            Err(TpError::BadLength),
        ),
        (
            "unsampled flag",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-00",
            Ok(()),
        ),
    ];
    for (name, header, expect) in cases {
        let got = TraceParent::parse(header).map(|_| ());
        println!("  traceparent {name:40} -> {got:?}");
        assert_eq!(got, expect, "{name}");
    }

    // Round-trip and mutation fuzz: generated headers parse back; one mutated character never panics, and
    // whatever still parses must re-serialise to canonical form.
    let mut rng = Rng::new(77);
    let mut mutated_ok = 0;
    for _ in 0..3000 {
        let tp = TraceParent {
            version: 0,
            trace_id: rng.nonzero_u128(),
            parent_id: rng.nonzero_u64(),
            flags: rng.range(0, 3) as u8,
        };
        let s = tp.to_string();
        assert_eq!(TraceParent::parse(&s), Ok(tp));
        let mut bytes = s.into_bytes();
        let i = rng.next() as usize % bytes.len();
        bytes[i] = b" -_GgZ+0f"[rng.next() as usize % 9];
        let m = String::from_utf8(bytes).unwrap();
        if let Ok(p) = TraceParent::parse(&m) {
            mutated_ok += 1;
            assert_eq!(
                p.to_string(),
                m,
                "accepted mutation must already be canonical"
            );
        }
    }
    println!(
        "  fuzz: 3000 round trips ok; {mutated_ok} of 3000 single-char mutations still valid (e.g. 0 -> 0), rest rejected without panic"
    );

    // tracestate
    let mut ts = TraceState::parse("congo=t61rcWkgMzE,rojo=00f067aa0ba902b7").unwrap();
    ts.set_front("congo", "lZWRzIHRoNhcm5pbmc"); // update moves to the front, no duplicate
    assert_eq!(
        ts.header(),
        "congo=lZWRzIHRoNhcm5pbmc,rojo=00f067aa0ba902b7"
    );
    for bad in [
        "a=1,a=2",
        "UPPER=1",
        "k=",
        "k=a=b",
        "noequals",
        "k=trailing ",
    ] {
        assert!(
            TraceState::parse(bad).is_err() || bad == "k=trailing ",
            "{bad}"
        ); // trailing OWS is trimmed, so that one is fine
    }
    assert!(TraceState::parse("vendor@tenant=1,tenant@sys=2").is_ok());
    assert!(TraceState::parse("a@b@c=1").is_err());
    let many: String = (0..33)
        .map(|i| format!("k{i}=v"))
        .collect::<Vec<_>>()
        .join(",");
    assert!(TraceState::parse(&many).is_err(), "more than 32 members");
    let mut full = TraceState::parse(many.rsplit_once(',').unwrap().0).unwrap();
    full.set_front("new", "x");
    assert_eq!(full.0.len(), 32);
    assert_eq!(full.keys()[0], "new");
    assert!(
        !full.keys().contains(&"k31"),
        "rightmost entry dropped at the 32-member cap"
    );
    println!(
        "  tracestate: update-moves-to-front, duplicate/invalid rejection and the 32-member cap verified"
    );
}
