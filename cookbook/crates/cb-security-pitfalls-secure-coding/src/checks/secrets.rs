//! The attacks on [`crate::secrets`]: recover a secret one byte at a time from the work a comparison does, and predict
//! the next user's token from your own.

use std::collections::BTreeSet;

use crate::rng::Rng;
use crate::secrets::*;
/// Recover a secret one byte at a time using only the "time" leaked by the comparison.
fn timing_attack(secret: &[u8], compare: fn(&[u8], &[u8]) -> (bool, usize)) -> (Vec<u8>, u64) {
    let mut guess = vec![0u8; secret.len()];
    let mut queries = 0;
    for i in 0..secret.len() {
        let mut best = (0usize, 0u8);
        for candidate in 0..=255u8 {
            guess[i] = candidate;
            queries += 1;
            let (equal, time) = compare(secret, &guess);
            let score = if equal { usize::MAX } else { time };
            if score > best.0 {
                best = (score, candidate);
            }
        }
        guess[i] = best.1;
    }
    (guess, queries)
}
pub fn timing() {
    let secret = b"k9-Qz!7mVx2#pL0s";
    let (recovered, queries) = timing_attack(secret, vuln_eq);
    assert_eq!(
        recovered, secret,
        "attack: at most 256 x length guesses instead of 256^length"
    );
    assert!(queries <= 256 * 16);
    assert_ne!(timing_attack(secret, fixed_eq).0, secret);
    let mut r = Rng::new(12);
    for _ in 0..5000 {
        let n = r.below(6) as usize;
        let (a, b): (Vec<u8>, Vec<u8>) = (
            (0..n).map(|_| r.below(2) as u8).collect(),
            (0..n).map(|_| r.below(2) as u8).collect(),
        );
        assert_eq!(fixed_eq(&a, &b).0, a == b);
        assert_eq!(fixed_eq(&a, &b).1, n, "work does not depend on content");
    }
}

pub fn predictable_tokens() {
    let server_started = 1_790_000_123_456u64;
    let mut server = vuln_tokens(server_started);
    let (mine, victims) = (server(), server());
    // the attacker got one token for their own account and knows the start time to within a minute
    let seed = (server_started - 30_000..server_started + 30_000)
        .find(|&s| vuln_tokens(s)() == mine)
        .expect("attack: brute force 60000 seeds");
    let mut clone = vuln_tokens(seed);
    clone();
    assert_eq!(clone(), victims, "attack: the NEXT user's token, predicted");
    let tokens: Vec<[u8; 32]> = (0..1000).map(|_| os_token().unwrap()).collect();
    assert_eq!(tokens.iter().collect::<BTreeSet<_>>().len(), 1000);
    assert!(
        !(server_started - 30_000..server_started + 30_000)
            .any(|s| tokens[0][..8] == vuln_tokens(s)().to_le_bytes())
    );
}
