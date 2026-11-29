//! The synthetic hybrid corpus: each document has common words, topic words and an entity word, and a vector near its
//! topic and entity.

use crate::Rng;
use crate::collection::DIM;

pub(crate) struct Corpus {
    pub(crate) docs: Vec<Vec<u32>>,
    pub(crate) vecs: Vec<Vec<f32>>,
    pub(crate) entity_of: Vec<usize>,
}
pub(crate) const TOPICS: usize = 20;
pub(crate) const ENTITIES: usize = 200;
pub(crate) const ENT_BASE: u32 = 10_000;
pub(crate) fn zipf(rng: &mut Rng, n: usize) -> usize {
    ((n as f64 + 1.0).powf(rng.unit()) - 1.0) as usize % n
}
pub(crate) fn topic_word(t: usize, w: usize) -> u32 {
    100 + (t * 30 + w) as u32
}
pub(crate) fn make_corpus(n: usize, rng: &mut Rng) -> (Corpus, Vec<f32>, Vec<f32>) {
    let topic_c: Vec<f32> = (0..TOPICS * DIM).map(|_| rng.gauss() * 2.0).collect();
    let ent_off: Vec<f32> = (0..ENTITIES * DIM).map(|_| rng.gauss() * 0.6).collect();
    let (mut docs, mut vecs, mut entity_of) = (vec![], vec![], vec![]);
    for _ in 0..n {
        let e = rng.below(ENTITIES);
        let t = e % TOPICS;
        let mut toks: Vec<u32> = (0..20).map(|_| zipf(rng, 100) as u32).collect(); // common words
        toks.extend((0..14).map(|_| topic_word(t, zipf(rng, 30))));
        toks.extend([ENT_BASE + e as u32, ENT_BASE + e as u32]);
        docs.push(toks);
        vecs.push(
            (0..DIM)
                .map(|d| topic_c[t * DIM + d] + ent_off[e * DIM + d] + rng.gauss() * 0.3)
                .collect(),
        );
        entity_of.push(e);
    }
    (
        Corpus {
            docs,
            vecs,
            entity_of,
        },
        topic_c,
        ent_off,
    )
}
