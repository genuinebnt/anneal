//! The demo: run every check in the order of the old single file, then print the posting sizes, the trigram
//! filter's precision and four sample queries. A failed check panics, so the binary exits with an error.

use search_engine::checks::{self, Rng, SEED};
use search_engine::{Bm25, Index};

fn main() {
    let mut rng = Rng::new(SEED);
    let docs = checks::gen_docs(&mut rng, 300);
    let mut single = Index::new(Bm25::new(1.2, 0.75));
    single.add_segment(&docs);

    checks::check_codec(&mut rng);
    checks::check_hostile_input();
    checks::hand_built_bm25();
    let q_hits = checks::check_queries(&single, &docs, &mut rng);
    let p_hits = checks::check_phrases(&single, &docs, &mut rng);
    let precision = checks::check_substrings(&single, &docs, &mut rng);
    checks::check_segments(&docs, &single, &mut rng);
    assert!(
        q_hits > 100 && p_hits > 100,
        "test corpus must exercise real matches"
    );

    let (packed, plain) = single.posting_sizes();
    assert!(
        packed * 2 < plain,
        "delta+varint should at least halve the size"
    );
    println!(
        "postings: {packed} bytes compressed vs {plain} bytes as Vec<u32> ({:.2}x smaller)",
        plain as f64 / packed as f64
    );
    println!(
        "trigram filter precision before verify: {:.1}%",
        precision * 100.0
    );
    for line in checks::demo(&single, &docs) {
        println!("{line}");
    }
    checks::check_final(&single);
    println!("all search-engine checks passed");
}
