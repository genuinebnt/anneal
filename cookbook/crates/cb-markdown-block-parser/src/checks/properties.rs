//! The spec examples, the round trip (parse, print, parse again; flat and back) and the fuzz run on random bytes.

use crate::checks::generator::{Rng, gen_doc};
use crate::corpus;
use crate::flat::{from_flat, to_flat};
use crate::html::to_html;
use crate::parse::parse;
use crate::printer::to_markdown;

fn render(md: &str) -> String {
    to_html(&parse(md).0)
}
/// Returns how many spec examples rendered exactly.
pub fn spec_examples() -> usize {
    let spec = corpus::spec();
    let failed: Vec<u16> = spec
        .iter()
        .filter(|(_, md, html)| render(md) != *html)
        .map(|e| e.0)
        .collect();
    assert!(
        failed.is_empty(),
        "spec examples now failing: {failed:?}; first: {:?}",
        spec.iter()
            .find(|e| e.0 == failed[0])
            .map(|e| (e.1, e.2, render(e.1)))
    );
    assert!(spec.len() >= 120);
    spec.len()
}

/// parse(print(parse(x))) == parse(x), the flat form is lossless, and printing is a fixed point.
pub fn round_trip(src: &str) -> Result<(), String> {
    let doc = parse(src).0;
    let printed = to_markdown(&doc);
    let again = parse(&printed).0;
    if again != doc {
        return Err(format!(
            "source  {src:?}\nprinted {printed:?}\nfirst  {:?}\nsecond {:?}",
            to_html(&doc),
            to_html(&again)
        ));
    }
    if to_markdown(&again) != printed {
        return Err(format!("printer is not a fixed point for {src:?}"));
    }
    if from_flat(&to_flat(&doc)) != doc {
        return Err(format!("flat block form lost information for {src:?}"));
    }
    Ok(())
}
/// Returns the number of top-level blocks and of flat rows over the 2000 documents.
pub fn round_trip_property() -> (usize, usize) {
    let (mut blocks, mut rows, mut bad) = (0, 0, vec![]);
    for seed in 0..2000u64 {
        let src = gen_doc(&mut Rng::new(seed + 1), 0);
        let doc = parse(&src).0;
        blocks += doc.len();
        rows += to_flat(&doc).len();
        if let Err(e) = round_trip(&src) {
            bad.push((src.len(), seed, e));
        }
    }
    bad.sort();
    assert!(
        bad.is_empty(),
        "{} of 2000 documents failed; smallest (seed {}):\n{}",
        bad.len(),
        bad[0].1,
        bad[0].2
    );
    (blocks, rows)
}
/// Returns the number of bytes parsed.
pub fn fuzz_never_panics() -> usize {
    let alphabet: &[u8] = b"  \t\n\r*_`[]()<>!#-+=~\\&;:\"'./|0123456789abxX\0\xc3\xa9\xff";
    let mut r = Rng::new(0xF00D);
    let mut bytes_total = 0;
    for case in 0..20_000 {
        let len = r.below(160);
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                if case % 4 == 0 {
                    r.below(256) as u8
                } else {
                    alphabet[r.below(alphabet.len())]
                }
            })
            .collect();
        let src = String::from_utf8_lossy(&bytes);
        bytes_total += bytes.len();
        let (doc, _) = parse(&src);
        let _ = (to_html(&doc), to_markdown(&doc));
        assert_eq!(
            from_flat(&to_flat(&doc)),
            doc,
            "flat form, fuzz case {case}: {src:?}"
        );
        assert!(
            doc.iter()
                .all(|b| b.span.start <= b.span.end && b.span.end <= src.len()),
            "bad span, fuzz case {case}: {src:?}"
        );
    }
    bytes_total
}
