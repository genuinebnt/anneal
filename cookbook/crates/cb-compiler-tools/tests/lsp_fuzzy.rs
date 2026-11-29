//! Fuzzy matching for workspace symbols, against oracles: a match is sound, complete and in
//! the right tier, and the ranking (exact, prefix, word hump, subsequence) is a total order.

mod common;
use common::*;
use pebble_tools::lsp::fuzzy::{self, Score};

fn is_subsequence_ci(q: &str, n: &str) -> bool {
    let mut it = n.chars().flat_map(|c| c.to_lowercase());
    q.chars()
        .flat_map(|c| c.to_lowercase())
        .all(|qc| it.any(|nc| nc == qc))
}

/// Brute-force oracle for the hump rule, independent of the implementation (tries every
/// assignment of query chars to name positions).
fn hump_oracle(q: &[char], n: &[char]) -> bool {
    fn word_start(n: &[char], i: usize) -> bool {
        if i == 0 {
            return true;
        }
        let (p, c) = (n[i - 1], n[i]);
        (p == '_' && c != '_')
            || (!p.is_alphanumeric() && c.is_alphanumeric())
            || (c.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit()))
            || (c.is_ascii_digit() && !p.is_ascii_digit())
    }
    fn go(q: &[char], n: &[char], qi: usize, from: usize, prev: Option<usize>) -> bool {
        if qi == q.len() {
            return true;
        }
        (from..n.len()).any(|i| {
            n[i].to_lowercase().eq(q[qi].to_lowercase())
                && (word_start(n, i) || prev == Some(i.wrapping_sub(1)) && i > 0)
                && go(q, n, qi + 1, i + 1, Some(i))
        })
    }
    go(q, n, 0, 0, None)
}

fn random_name(rng: &mut Rng) -> String {
    let parts = [
        "get", "Http", "parse", "item", "x", "Z", "len", "_", "value", "Count", "9", "é",
    ];
    let mut s = String::new();
    for _ in 0..1 + rng.below(4) {
        s.push_str(rng.pick(&parts));
        if rng.chance(30) {
            s.push('_');
        }
    }
    s
}

fn random_query(rng: &mut Rng, name: &str) -> String {
    let cs: Vec<char> = name.chars().collect();
    match rng.below(4) {
        0 => cs.iter().filter(|_| rng.chance(40)).collect(), // a random subsequence of the name
        1 => cs[..rng.below(cs.len() + 1)].iter().collect(),
        2 => name.to_uppercase(),
        _ => random_name(rng),
    }
}

#[test]
fn fuzzy_match_is_sound_complete_and_correctly_tiered() {
    let mut rng = Rng::new(7);
    let (mut matched, mut unmatched) = (0, 0);
    for _ in 0..4000 {
        let name = random_name(&mut rng);
        let q = random_query(&mut rng, &name);
        let sc = fuzzy::score(&q, &name);
        let sub = is_subsequence_ci(&q, &name);
        // soundness and completeness: it matches exactly when the query is a subsequence
        assert_eq!(sc.is_some(), sub, "query {q:?} vs {name:?}");
        let Some(sc) = sc else {
            unmatched += 1;
            continue;
        };
        matched += 1;
        let (qc, nc): (Vec<char>, Vec<char>) = (q.chars().collect(), name.chars().collect());
        let lower = |s: &str| s.to_lowercase();
        let expected = if q.is_empty() {
            0
        } else if q == name {
            6
        } else if qc.len() == nc.len() && lower(&q) == lower(&name) {
            5
        } else if name.starts_with(&q) {
            4
        } else if lower(&name).starts_with(&lower(&q)) {
            3
        } else if hump_oracle(&qc, &nc) {
            2
        } else {
            1
        };
        // The oracle uses to_lowercase of whole strings; skip the exotic length-changing cases.
        if lower(&q).chars().count() == qc.len() && lower(&name).chars().count() == nc.len() {
            assert_eq!(sc.tier, expected, "tier of {q:?} vs {name:?}");
        }
    }
    assert!(
        matched > 500 && unmatched > 500,
        "weak generator: {matched}/{unmatched}"
    );
}

#[test]
fn fuzzy_ranking_orders_exact_prefix_hump_then_subsequence() {
    let names = [
        "parse_item",
        "ParseItem",
        "parse",
        "xparse",
        "pa_rse_item_x",
        "PARSE",
        "p",
        "append_rest",
        "rparsex",
        "parser",
    ];
    let mut ranked: Vec<(Score, String)> = names
        .iter()
        .filter_map(|n| fuzzy::score("parse", n).map(|s| (s, n.to_string())))
        .collect();
    fuzzy::rank(&mut ranked);
    let order: Vec<&str> = ranked.iter().map(|r| r.1.as_str()).collect();
    assert_eq!(order[0], "parse", "exact match first: {order:?}");
    assert_eq!(order[1], "PARSE", "then equal ignoring case: {order:?}");
    // case-sensitive prefixes (shorter first), then case-insensitive prefixes
    assert_eq!(&order[2..4], ["parser", "parse_item"], "{order:?}");
    assert_eq!(order[4], "ParseItem");
    assert!(
        order.contains(&"xparse") && !order.contains(&"p"),
        "{order:?}"
    );
    // tiers never increase down the list; ranking is deterministic
    for w in ranked.windows(2) {
        assert!(w[0].0 >= w[1].0);
    }
    let mut again = ranked.clone();
    again.reverse();
    fuzzy::rank(&mut again);
    assert_eq!(ranked, again);
    // camelCase / underscore initials
    assert_eq!(fuzzy::score("gH", "getHttpResponse").unwrap().tier, 2);
    assert_eq!(fuzzy::score("ghr", "get_http_response").unwrap().tier, 2);
    assert!(fuzzy::score("xyz", "getHttpResponse").is_none());
}

#[test]
fn fuzzy_ranking_is_total_and_transitive_on_random_inputs() {
    let mut rng = Rng::new(99);
    let names: Vec<String> = (0..60).map(|_| random_name(&mut rng)).collect();
    for _ in 0..200 {
        let pick = rng.below(names.len());
        let q = random_query(&mut rng, &names[pick]);
        let mut v: Vec<(Score, String)> = names
            .iter()
            .filter_map(|n| fuzzy::score(&q, n).map(|s| (s, n.clone())))
            .collect();
        fuzzy::rank(&mut v);
        for w in v.windows(2) {
            assert!(
                w[0].0 > w[1].0 || (w[0].0 == w[1].0 && w[0].1 <= w[1].1),
                "{q:?}: {:?} before {:?}",
                w[0],
                w[1]
            );
        }
    }
}
