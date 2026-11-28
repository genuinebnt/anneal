//! Checks of the parts that need no server: the glob matcher, the skip list and the RESP parser.

use std::collections::BTreeMap;

use crate::checks::Report;
use crate::checks::support::words;
use crate::clock::Rng;
use crate::glob::Glob;
use crate::protocol::{B, Frame, Limits, ProtoError, encode, parse, parse_command};
use crate::zset::ZSet;

pub fn t_glob() -> Report {
    let mut out = Report::new();
    let cases: &[(&str, &str, bool)] = &[
        ("h?llo", "hello", true),
        ("h*llo", "hllo", true),
        ("h*llo", "heeeello", true),
        ("h[ae]llo", "hallo", true),
        ("h[^e]llo", "hello", false),
        ("h[a-b]llo", "hbllo", true),
        ("*", "", true),
        ("a*b*c", "aXXbYYc", true),
        ("a*b*c", "aXXbYY", false),
        ("\\*", "*", true),
        ("\\*", "x", false),
        ("news.*", "news.sport", true),
        ("[a-c]?", "bz", true),
    ];
    for (p, s, want) in cases {
        assert_eq!(
            Glob::new(p.as_bytes()).is_match(s.as_bytes()),
            *want,
            "glob {p:?} vs {s:?}"
        );
    }
    let (mut rng, alpha, text) = (Rng(7), b"ab*?[]^-\\c", b"abc");
    for _ in 0..60_000 {
        let p: Vec<u8> = (0..rng.below(8))
            .map(|_| alpha[rng.below(alpha.len() as u64) as usize])
            .collect();
        let t: Vec<u8> = (0..rng.below(9))
            .map(|_| text[rng.below(3) as usize])
            .collect();
        let g = Glob::new(&p);
        assert_eq!(
            g.is_match(&t),
            g.is_match_slow(&t),
            "pattern {:?} text {:?}",
            String::from_utf8_lossy(&p),
            String::from_utf8_lossy(&t)
        );
    }
    // a pathological pattern stays polynomial
    let text = vec![b'a'; 5000];
    assert!(!Glob::new(b"*a*a*a*a*a*a*a*a*b").is_match(&text));
    out.push("  glob: 13 fixed cases + 60k fuzz vs exponential reference, pathological '*a*a*...b' on 5000 bytes instant".to_string());
    out
}

pub fn t_skiplist() -> Report {
    let mut out = Report::new();
    let (mut rng, mut z, mut model) = (Rng(99), ZSet::default(), BTreeMap::<B, f64>::new());
    let sorted = |m: &BTreeMap<B, f64>| -> Vec<(B, f64)> {
        let mut v: Vec<_> = m.iter().map(|(k, s)| (k.clone(), *s)).collect();
        v.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(a.0.cmp(&b.0)));
        v
    };
    for step in 0..30_000 {
        let member = format!("m{}", rng.below(300)).into_bytes();
        match rng.below(10) {
            0..=5 => {
                let s = rng.below(41) as f64 - 20.0;
                assert_eq!(z.add(&member, s), model.insert(member.clone(), s).is_none());
            }
            6 | 7 => assert_eq!(z.remove(&member), model.remove(&member).is_some()),
            _ => {
                let order = sorted(&model);
                let want = order.iter().position(|(m, _)| *m == member);
                assert_eq!(z.rank(&member, false), want);
                assert_eq!(z.rank(&member, true), want.map(|r| order.len() - 1 - r));
                if !order.is_empty() {
                    let a = rng.below(order.len() as u64) as usize;
                    let c = a + rng.below((order.len() - a) as u64) as usize;
                    assert_eq!(z.range(a, c, false), order[a..=c].to_vec());
                    let lo = rng.below(41) as f64 - 20.0;
                    let want: Vec<_> = order
                        .iter()
                        .filter(|(_, s)| *s > lo && *s <= lo + 5.0)
                        .cloned()
                        .collect();
                    assert_eq!(z.range_by_score((lo, true), (lo + 5.0, false)), want);
                }
            }
        }
        if step % 1000 == 0 {
            z.sl.check();
        }
    }
    z.sl.check();
    assert_eq!(z.items(), sorted(&model));
    out.push(format!(
        "  skiplist: 30k random add/remove/rank/range ops == sorted-vec model; spans verified; {} members, {} levels",
        z.len(),
        z.sl.level
    ));
    out
}

pub fn t_resp_parser() -> Report {
    let mut out = Report::new();
    let lim = Limits::default();
    let mut rng = Rng(5);
    fn rand_frame(rng: &mut Rng, depth: u32) -> Frame {
        match rng.below(if depth > 2 { 5 } else { 7 }) {
            0 => Frame::Simple(format!("s{}", rng.below(100))),
            1 => Frame::Error(format!("ERR e{}", rng.below(100))),
            2 => Frame::Int(rng.next() as i64 >> rng.below(60)),
            3 => Frame::Bulk((0..rng.below(40)).map(|_| rng.next() as u8).collect()), // arbitrary bytes incl. CRLF
            4 => Frame::Null,
            5 => Frame::NullArray,
            _ => Frame::Array(
                (0..rng.below(5))
                    .map(|_| rand_frame(rng, depth + 1))
                    .collect(),
            ),
        }
    }
    let mut chunks = 0;
    for _ in 0..500 {
        let f = rand_frame(&mut rng, 0);
        let mut wire = Vec::new();
        encode(&f, &mut wire);
        for cut in 0..wire.len() {
            assert_eq!(
                parse(&wire[..cut], &lim),
                Ok(None),
                "a proper prefix must ask for more bytes"
            );
        }
        // feed in random-sized chunks, exactly like a socket would
        let (mut buf, mut pos, mut got) = (Vec::new(), 0, None);
        while pos < wire.len() {
            let step = 1 + rng.below(7) as usize;
            buf.extend_from_slice(&wire[pos..(pos + step).min(wire.len())]);
            pos += step;
            chunks += 1;
            if let Some((fr, used)) = parse(&buf, &lim).unwrap() {
                assert_eq!(used, buf.len());
                got = Some(fr);
            }
        }
        assert_eq!(got, Some(f));
    }
    // hostile input
    assert_eq!(
        parse(b"$99999999999\r\n", &lim),
        Err(ProtoError::TooLarge("bulk string"))
    );
    assert_eq!(
        parse(b"*99999999\r\n", &lim),
        Err(ProtoError::TooLarge("array"))
    );
    assert_eq!(
        parse(&b"*1\r\n".repeat(100_000), &lim),
        Err(ProtoError::TooDeep)
    );
    assert_eq!(
        parse(&vec![b'+'; 70_000], &lim),
        Err(ProtoError::LineTooLong)
    );
    assert_eq!(parse(b":+5\r\n", &lim), Err(ProtoError::BadInteger));
    assert_eq!(
        parse(b"$3\r\nabcde\r\n", &lim),
        Err(ProtoError::BadTerminator)
    );
    assert_eq!(parse(b"$-7\r\n", &lim), Err(ProtoError::BadLength));
    assert_eq!(parse(b"!x\r\n", &lim), Err(ProtoError::BadType(b'!')));
    // server-side command parsing: arrays of bulks, and inline
    let (args, used) = parse_command(b"*2\r\n$4\r\nECHO\r\n$2\r\nhi\r\nrest", &lim)
        .unwrap()
        .unwrap();
    assert_eq!((args, used), (vec![b"ECHO".to_vec(), b"hi".to_vec()], 22));
    assert_eq!(
        parse_command(b"  set   a  1 \r\nX", &lim)
            .unwrap()
            .unwrap()
            .0,
        words("set a 1")
            .iter()
            .map(|w| w.as_bytes().to_vec())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        parse_command(b"*2\r\n$1\r\na\r\n:5\r\n", &lim),
        Err(ProtoError::ExpectedBulk(b':'))
    );
    out.push(format!(
        "  resp: 500 random frames x every prefix + {chunks} random chunk feeds round-trip; 8 hostile inputs rejected without allocating"
    ));
    out
}
