use std::collections::BTreeSet;
use timeseries_tag_index::Rng;
use timeseries_tag_index::db::{Db, Segment};
use timeseries_tag_index::index::{Index, scan};
use timeseries_tag_index::labels::Labels;
use timeseries_tag_index::matcher::{Matcher, Op, Regex};
use timeseries_tag_index::postings::{BLOCK, Compressed, difference, gallop, intersect, intersect_compressed, intersect_many, union};

fn sorted_random(r: &mut Rng, n: usize, universe: u32) -> Vec<u32> {
    let mut s = BTreeSet::new();
    while s.len() < n.min(universe as usize) {
        s.insert((r.next_u64() % universe as u64) as u32);
    }
    s.into_iter().collect()
}

// ---- postings -----------------------------------------------------------------------------------------------------------------------

#[test]
fn set_operations_match_btreeset() {
    let mut r = Rng(1);
    for _ in 0..300 {
        let (na, nb) = (r.below(200), r.below(2000));
        let a = sorted_random(&mut r, na, 3000);
        let b = sorted_random(&mut r, nb, 3000);
        let (sa, sb): (BTreeSet<u32>, BTreeSet<u32>) = (a.iter().copied().collect(), b.iter().copied().collect());
        assert_eq!(intersect(&a, &b), sa.intersection(&sb).copied().collect::<Vec<_>>());
        assert_eq!(intersect(&b, &a), sa.intersection(&sb).copied().collect::<Vec<_>>());
        assert_eq!(union(&a, &b), sa.union(&sb).copied().collect::<Vec<_>>());
        assert_eq!(difference(&a, &b), sa.difference(&sb).copied().collect::<Vec<_>>());
        assert_eq!(difference(&b, &a), sb.difference(&sa).copied().collect::<Vec<_>>());
    }
}

#[test]
fn skewed_intersections_use_galloping_and_stay_correct() {
    let big: Vec<u32> = (0..100_000).collect();
    let small = vec![0, 5, 99_999, 100_000, 100_001];
    assert_eq!(intersect(&small, &big), vec![0, 5, 99_999]);
    assert_eq!(intersect(&[], &big), Vec::<u32>::new());
    assert_eq!(intersect(&[7], &[]), Vec::<u32>::new());
}

#[test]
fn gallop_finds_the_first_element_not_below_the_target() {
    let l: Vec<u32> = (0..1000).map(|x| x * 3).collect();
    for from in [0, 1, 17, 500] {
        for x in [0u32, 1, 3, 4, 1500, 2996, 2997, 2998, 5000] {
            let want = from + l[from..].partition_point(|&v| v < x);
            assert_eq!(gallop(&l, from, x), want, "from {from}, x {x}");
        }
    }
}

#[test]
fn intersect_many_handles_empty_and_single() {
    assert_eq!(intersect_many(vec![]), Vec::<u32>::new());
    assert_eq!(intersect_many(vec![vec![1, 2, 3]]), vec![1, 2, 3]);
    assert_eq!(intersect_many(vec![vec![1, 2, 3], vec![], vec![2]]), Vec::<u32>::new());
    assert_eq!(intersect_many(vec![vec![1, 2, 3, 4], vec![2, 4, 6], vec![4, 5]]), vec![4]);
}

#[test]
fn compressed_roundtrip_across_block_boundaries() {
    let mut r = Rng(2);
    for n in [0, 1, 2, BLOCK - 1, BLOCK, BLOCK + 1, 2 * BLOCK, 5 * BLOCK + 3, 3000] {
        let ids = sorted_random(&mut r, n, 1 << 28);
        let c = Compressed::encode(&ids);
        assert_eq!(c.decode(), ids, "n = {n}");
        assert_eq!(c.len(), n);
    }
}

#[test]
fn large_gaps_and_ids_near_the_top_roundtrip() {
    let ids = vec![0, 127, 128, 16_383, 16_384, 2_097_151, 2_097_152, u32::MAX - 1, u32::MAX];
    assert_eq!(Compressed::encode(&ids).decode(), ids);
}

#[test]
fn dense_postings_take_about_one_byte_per_id() {
    let ids: Vec<u32> = (0..100_000).collect();
    let c = Compressed::encode(&ids);
    assert!(c.encoded_bytes() < 120_000, "{}", c.encoded_bytes());
    assert!(c.encoded_bytes() * 3 < ids.len() * 4);
}

#[test]
fn seek_matches_a_linear_scan() {
    let mut r = Rng(3);
    let ids = sorted_random(&mut r, 2000, 100_000);
    let c = Compressed::encode(&ids);
    for _ in 0..200 {
        // seek a few increasing targets with one cursor
        let mut cur = c.cursor();
        let mut t = 0u32;
        for _ in 0..6 {
            t += (r.next_u64() % 30_000) as u32;
            let want = ids.iter().copied().find(|&x| x >= t);
            let got = cur.seek(t);
            assert_eq!(got, want, "target {t}");
            if want.is_none() {
                break;
            }
        }
    }
}

#[test]
fn seek_to_the_current_value_does_not_move() {
    let c = Compressed::encode(&[5, 9, 20]);
    let mut cur = c.cursor();
    assert_eq!(cur.seek(5), Some(5));
    assert_eq!(cur.seek(5), Some(5));
    assert_eq!(cur.seek(6), Some(9));
    assert_eq!(cur.seek(9), Some(9));
    assert_eq!(cur.next(), Some(20));
    assert_eq!(cur.next(), None);
}

#[test]
fn compressed_intersection_matches_the_plain_one() {
    let mut r = Rng(4);
    for _ in 0..100 {
        let n = r.below(4000);
        let k = 1 + r.below(4);
        let lists: Vec<Vec<u32>> = (0..k)
            .map(|_| {
                let m = n / (1 + r.below(8));
                sorted_random(&mut r, m, 6000)
            })
            .collect();
        let comp: Vec<Compressed> = lists.iter().map(|l| Compressed::encode(l)).collect();
        let refs: Vec<&Compressed> = comp.iter().collect();
        assert_eq!(intersect_compressed(&refs), intersect_many(lists));
    }
}

// ---- matchers -----------------------------------------------------------------------------------------------------------------------

#[test]
fn regex_is_anchored_and_supports_the_basics() {
    let t = |p: &str, s: &str| Regex::new(p).unwrap().is_match(s);
    assert!(t("api", "api"));
    assert!(!t("api", "api2"), "anchored at the end");
    assert!(!t("api", "xapi"), "anchored at the start");
    assert!(t("api.*", "api-server"));
    assert!(t("a|b|cd", "cd"));
    assert!(!t("a|b|cd", "c"));
    assert!(t("5..", "503"));
    assert!(t("ab?c", "ac") && t("ab?c", "abc") && !t("ab?c", "abbc"));
    assert!(t("ab+c", "abbbc") && !t("ab+c", "ac"));
    assert!(t("a*", "") && t(".*", "anything"));
    assert!(t("a\\.b", "a.b") && !t("a\\.b", "axb"));
    assert!(t("", "") && !t("", "x"));
    assert!(Regex::new("(a)").is_err() && Regex::new("*a").is_err());
}

#[test]
fn a_missing_label_reads_as_empty() {
    let l = Labels::new(&[("job", "api")]);
    assert!(Matcher::ne("status", "500").matches(l.get("status")));
    assert!(Matcher::eq("status", "").matches(l.get("status")));
    assert!(!Matcher::ne("status", "").matches(l.get("status")));
    assert!(Matcher::nre("status", "5.*").matches(l.get("status")));
    assert!(Matcher::re("status", ".*").matches(l.get("status")), ".* accepts the empty string");
}

#[test]
fn labels_identity_ignores_order_and_empty_values() {
    let a = Labels::new(&[("b", "2"), ("a", "1")]);
    let b = Labels::new(&[("a", "1"), ("b", "2"), ("c", "")]);
    assert_eq!(a, b);
    assert_eq!(a.key(), "{a=\"1\",b=\"2\"}");
    assert_eq!(Labels::new(&[("a", "1"), ("a", "2")]).get("a"), "2", "a repeated name keeps the last value");
}

// ---- the index ----------------------------------------------------------------------------------------------------------------------

fn world(r: &mut Rng, n: usize) -> Vec<Labels> {
    let jobs = ["api", "db", "cache", "queue", "web"];
    let envs = ["prod", "stage", "dev"];
    let codes = ["200", "404", "500", "503"];
    let mut out = Vec::new();
    for i in 0..n {
        let mut p = vec![("__name__".to_string(), format!("m{}", r.below(4))), ("instance".to_string(), format!("host-{i}"))];
        if r.below(10) < 9 {
            p.push(("job".into(), jobs[r.below(jobs.len())].into()));
        }
        if r.below(10) < 6 {
            p.push(("env".into(), envs[r.below(envs.len())].into()));
        }
        if r.below(10) < 4 {
            p.push(("status".into(), codes[r.below(codes.len())].into()));
        }
        out.push(Labels::new(&p));
    }
    out
}

fn random_matcher(r: &mut Rng) -> Matcher {
    let names = ["job", "env", "status", "__name__", "nope"];
    let vals = ["api", "db", "prod", "dev", "200", "500", "m1", "m2", "", "zzz"];
    let pats = ["api|db", "p.*", ".*", "5..", "m.", "", ".+", "stage|dev|prod", "x*"];
    let n = names[r.below(names.len())];
    match r.below(4) {
        0 => Matcher::eq(n, vals[r.below(vals.len())]),
        1 => Matcher::ne(n, vals[r.below(vals.len())]),
        2 => Matcher::re(n, pats[r.below(pats.len())]),
        _ => Matcher::nre(n, pats[r.below(pats.len())]),
    }
}

#[test]
fn select_equals_a_scan_for_random_matchers() {
    let mut r = Rng(5);
    let series = world(&mut r, 600);
    let mut ix = Index::new();
    for s in &series {
        ix.add(s, 0);
    }
    assert_eq!(ix.series, series);
    for _ in 0..3000 {
        let ms: Vec<Matcher> = (0..r.below(4)).map(|_| random_matcher(&mut r)).collect();
        assert_eq!(ix.select(&ms), scan(&series, &ms), "{ms:?}");
    }
}

#[test]
fn frozen_segments_answer_the_same_as_the_head() {
    let mut r = Rng(6);
    let series = world(&mut r, 500);
    let mut ix = Index::new();
    for s in &series {
        ix.add(s, 0);
    }
    let mut ix2 = Index::new();
    for s in &series {
        ix2.add(s, 0);
    }
    let seg = Segment::freeze(ix2);
    for _ in 0..2000 {
        let ms: Vec<Matcher> = (0..r.below(4)).map(|_| random_matcher(&mut r)).collect();
        assert_eq!(seg.select(&ms), ix.select(&ms), "{ms:?}");
    }
    // the all-equals path (compressed intersection)
    for _ in 0..300 {
        let ms = vec![Matcher::eq("job", ["api", "db", "none"][r.below(3)]), Matcher::eq("env", ["prod", "dev"][r.below(2)])];
        assert_eq!(seg.select(&ms), ix.select(&ms));
    }
}

#[test]
fn the_same_labels_in_any_order_are_one_series() {
    let mut ix = Index::new();
    let (a, new_a) = ix.add(&Labels::new(&[("a", "1"), ("b", "2")]), 10);
    let (b, new_b) = ix.add(&Labels::new(&[("b", "2"), ("a", "1")]), 20);
    assert_eq!((a, new_a, b, new_b), (0, true, 0, false));
    assert_eq!(ix.bounds[0], (10, 20));
    assert_eq!(ix.stats().series, 1);
}

#[test]
fn negative_matchers_alone_start_from_every_series() {
    let mut ix = Index::new();
    ix.add(&Labels::new(&[("job", "api")]), 0);
    ix.add(&Labels::new(&[("job", "db")]), 0);
    ix.add(&Labels::new(&[("env", "prod")]), 0);
    assert_eq!(ix.select(&[Matcher::ne("job", "api")]), vec![1, 2], "series without the label are included");
    assert_eq!(ix.select(&[Matcher::ne("job", "")]), vec![0, 1], "!= \"\" means: has the label");
    assert_eq!(ix.select(&[Matcher::eq("job", "")]), vec![2], "= \"\" means: lacks the label");
    assert_eq!(ix.select(&[Matcher::nre("job", "a.*|d.*")]), vec![2]);
    assert_eq!(ix.select(&[]), vec![0, 1, 2]);
}

#[test]
fn label_names_and_values_are_listed() {
    let mut r = Rng(7);
    let mut ix = Index::new();
    for s in world(&mut r, 100) {
        ix.add(&s, 0);
    }
    assert!(ix.label_names().contains(&"job"));
    assert!(ix.label_values("env").iter().all(|v| ["prod", "stage", "dev"].contains(v)));
    assert!(ix.label_values("missing").is_empty());
}

#[test]
fn compression_shrinks_a_realistic_index() {
    let mut r = Rng(8);
    let mut ix = Index::new();
    for s in world(&mut r, 20_000) {
        ix.add(&s, 0);
    }
    let seg = Segment::freeze(ix);
    assert!(seg.encoded_bytes() * 2 < seg.raw_bytes(), "{} vs {}", seg.encoded_bytes(), seg.raw_bytes());
}

// ---- head, segments and time ---------------------------------------------------------------------------------------------------------

#[test]
fn queries_span_head_and_segments_and_deduplicate() {
    let mut db = Db::new();
    let a = Labels::new(&[("job", "api"), ("pod", "a")]);
    let b = Labels::new(&[("job", "api"), ("pod", "b")]);
    db.write(&a, 10);
    db.write(&b, 11);
    db.cut();
    db.write(&a, 110); // the same series again in the next segment, under a new id
    db.cut();
    db.write(&a, 210);
    let got = db.select(&[Matcher::eq("job", "api")], 0, 1000);
    assert_eq!(got, [a.clone(), b.clone()].into_iter().collect());
    assert_eq!(db.series_entries(), 4, "a is held in three places, b in one");
    assert_eq!(db.segments.len(), 2);
}

#[test]
fn time_range_prunes_segments_and_series() {
    let mut db = Db::new();
    let a = Labels::new(&[("job", "api"), ("pod", "a")]);
    let b = Labels::new(&[("job", "api"), ("pod", "b")]);
    db.write(&a, 10);
    db.write(&a, 50);
    db.write(&b, 90);
    db.cut();
    let m = [Matcher::eq("job", "api")];
    assert_eq!(db.select(&m, 0, 20).len(), 1);
    assert_eq!(db.select(&m, 60, 80).len(), 0, "inside the segment's span, but no series has a sample there");
    assert_eq!(db.select(&m, 80, 100).len(), 1);
    assert_eq!(db.select(&m, 200, 300).len(), 0, "outside the segment");
    assert_eq!(db.select(&m, 0, 100).len(), 2);
}

#[test]
fn retention_drops_whole_segments() {
    let mut db = Db::new();
    for t in 0..5i64 {
        db.write(&Labels::new(&[("job", "x"), ("t", &t.to_string())]), t * 100);
        db.cut();
    }
    assert_eq!(db.drop_before(250), 3);
    assert_eq!(db.segments.len(), 2);
    assert_eq!(db.select(&[Matcher::eq("job", "x")], 0, 10_000).len(), 2);
}

#[test]
fn label_values_cover_head_and_segments() {
    let mut db = Db::new();
    db.write(&Labels::new(&[("env", "prod")]), 1);
    db.cut();
    db.write(&Labels::new(&[("env", "dev")]), 2);
    assert_eq!(db.label_values("env"), ["dev", "prod"].iter().map(|s| s.to_string()).collect());
}

#[test]
fn matcher_constructor_rejects_bad_regex() {
    assert!(Matcher::new("a", Op::Re, "(x)").is_err());
    assert!(Matcher::new("a", Op::Eq, "(x)").is_ok());
}

#[test]
fn seek_decodes_about_one_block_not_the_whole_prefix() {
    let ids: Vec<u32> = (0..100_000).map(|i| i * 2).collect();
    let c = Compressed::encode(&ids);
    // a target far ahead: jump by skip, then at most one block of decoding
    let mut cur = c.cursor();
    assert_eq!(cur.seek(150_000), Some(150_000));
    assert!(cur.steps() <= BLOCK + 1, "decoded {} ids to reach the middle of the list", cur.steps());
    // a target that is exactly the first id of a block must land after decoding a single id
    let first_of_block_9 = ids[9 * BLOCK];
    let mut cur = c.cursor();
    assert_eq!(cur.seek(first_of_block_9), Some(first_of_block_9));
    assert!(cur.steps() <= 2, "decoded {}", cur.steps());
}

#[test]
fn compressed_intersection_is_driven_by_the_shortest_list() {
    let long = Compressed::encode(&(0..200_000).collect::<Vec<u32>>());
    let short = Compressed::encode(&[5, 100_000, 199_999]);
    // measure through cursors the way the intersection runs: the short list drives, the long one only seeks
    let mut d = short.cursor();
    let mut s = long.cursor();
    while let Some(x) = d.next() {
        assert_eq!(s.seek(x), Some(x));
    }
    assert!(s.steps() < 5 * BLOCK, "the long list decoded {} ids", s.steps());
    assert_eq!(intersect_compressed(&[&long, &short]), vec![5, 100_000, 199_999]);
}

#[test]
fn head_queries_respect_series_time_bounds() {
    let mut db = Db::new();
    db.write(&Labels::new(&[("job", "a")]), 10);
    db.write(&Labels::new(&[("job", "a"), ("x", "1")]), 500);
    assert_eq!(db.select(&[Matcher::eq("job", "a")], 0, 100).len(), 1);
    assert_eq!(db.select(&[Matcher::eq("job", "a")], 400, 600).len(), 1);
    assert_eq!(db.select(&[Matcher::eq("job", "a")], 100, 400).len(), 0);
}

#[test]
fn segments_outside_the_range_are_never_opened() {
    let mut db = Db::new();
    for t in 0..10i64 {
        db.write(&Labels::new(&[("job", "x"), ("t", &t.to_string())]), t * 100);
        db.cut();
    }
    let _ = db.select(&[Matcher::eq("job", "x")], 250, 450);
    assert_eq!(db.opened.get(), 2, "only the segments at 300 and 400");
    let _ = db.select(&[Matcher::eq("job", "x")], 5000, 6000);
    assert_eq!(db.opened.get(), 2);
}
