use dbperf_ingest::columns::*;
use dbperf_ingest::index;
use dbperf_ingest::json;
use dbperf_ingest::number::*;
use perf_measure::rng::Rng;

fn all_indexes(buf: &[u8]) -> Vec<(&'static str, Vec<u32>)> {
    let mut v = vec![("portable", index::portable(buf))];
    if let Some(x) = index::avx2(buf) {
        v.push(("avx2", x));
    }
    if let Some(x) = index::avx512(buf) {
        v.push(("avx512", x));
    }
    if let Some(x) = index::neon(buf) {
        v.push(("neon", x));
    }
    if let Some(x) = index::neon_fold(buf) {
        v.push(("neon fold", x));
    }
    v.push(("best", index::best(buf)));
    v
}

fn assert_all_equal(buf: &[u8], what: &str) {
    let want = index::scalar(buf);
    for (name, got) in all_indexes(buf) {
        assert_eq!(got, want, "{name}: {what}");
    }
}

#[test]
fn prefix_xor_is_the_running_parity() {
    let mut r = Rng(1);
    for _ in 0..2000 {
        let x = r.next_u64() & r.next_u64();
        let mut p = 0u64;
        let mut parity = 0;
        for i in 0..64 {
            parity ^= (x >> i) & 1;
            p |= parity << i;
        }
        assert_eq!(index::prefix_xor(x), p);
    }
}

#[test]
fn every_index_equals_the_scalar_state_machine_on_random_hostile_text() {
    // a tiny alphabet puts quotes, commas and newlines at every offset, including across 64-byte block edges
    let alphabet = [b'"', b'"', b',', b'\n', b'a', b'b', b'\r', b' '];
    for seed in 0..300u64 {
        let mut r = Rng(seed);
        let len = match seed % 6 {
            0 => r.below(8),
            1 => 63 + r.below(3),
            2 => 127 + r.below(3),
            _ => r.below(700),
        } as usize;
        let buf: Vec<u8> = (0..len).map(|_| alphabet[r.below(alphabet.len() as u64) as usize]).collect();
        assert_all_equal(&buf, &format!("seed {seed} len {len}"));
    }
}

#[test]
fn quotes_that_open_before_a_block_edge_and_close_after_it_hide_the_commas_between() {
    for lead in 55..70 {
        let mut s = vec![b'a'; lead];
        s.extend_from_slice(b"\"x,y\nz\",w\n");
        assert_all_equal(&s, &format!("lead {lead}"));
        let idx = index::scalar(&s);
        assert_eq!(idx.len(), 2, "only the comma and the newline after the closing quote count, lead {lead}");
    }
}

#[test]
fn doubled_quotes_inside_a_field_do_not_end_it() {
    let s = b"1,\"he said \"\"hi, there\"\"\",3\n4,5,6\n";
    assert_all_equal(s, "doubled quotes");
    let idx = index::best(s);
    let t = fields(s, &idx, 3).unwrap();
    assert_eq!(t.rows, 2);
    assert_eq!(unquote(t.field(s, 0, 1)).as_ref(), b"he said \"hi, there\"");
    assert_eq!(t.field(s, 1, 2), b"6");
}

#[test]
fn fields_handle_crlf_missing_final_newline_empty_fields_and_ragged_rows() {
    let s = b"a,,c\r\n,e,\r\nx,y,z";
    let t = fields(s, &index::best(s), 3).unwrap();
    assert_eq!(t.rows, 3);
    assert_eq!(t.field(s, 0, 1), b"");
    assert_eq!(t.field(s, 0, 2), b"c");
    assert_eq!(t.field(s, 1, 0), b"");
    assert_eq!(t.field(s, 1, 2), b"");
    assert_eq!(t.field(s, 2, 2), b"z");
    assert!(fields(b"a,b\nc\n", &index::best(b"a,b\nc\n"), 2).is_err());
    assert_eq!(fields(b"", &[], 3).unwrap().rows, 0);
}

#[test]
fn eight_digits_and_swar_integers_equal_std_parse() {
    assert_eq!(eight_digits(u64::from_le_bytes(*b"12345678")), Some(12345678));
    assert_eq!(eight_digits(u64::from_le_bytes(*b"1234567a")), None);
    assert_eq!(eight_digits(u64::from_le_bytes(*b"1234:678")), None);
    assert_eq!(eight_digits(u64::from_le_bytes(*b"/2345678")), None);
    let mut r = Rng(7);
    let mut cases: Vec<String> = ["0", "-0", "+5", "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809", "", "-", "+", "12a", " 1", "1 ", "00000000000000000001", "99999999999999999999"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for _ in 0..20_000 {
        let digits = 1 + r.below(20) as usize;
        let mut s: String = (0..digits).map(|_| (b'0' + r.below(10) as u8) as char).collect();
        match r.below(4) {
            0 => s.insert(0, '-'),
            1 => s.insert(0, '+'),
            _ => {}
        }
        cases.push(s);
    }
    for s in &cases {
        let want = s.parse::<i64>().ok();
        assert_eq!(swar_i64(s.as_bytes()), want, "swar {s:?}");
        assert_eq!(scalar_i64(s.as_bytes()), want, "scalar {s:?}");
    }
}

#[test]
fn a_whole_generated_file_parses_to_the_same_values_by_every_route() {
    let mut r = Rng(3);
    let mut text = Vec::new();
    let mut want: Vec<(i64, i64, String)> = vec![];
    for i in 0..3000i64 {
        let q = r.below(100000) as i64 - 50000;
        let name = match r.below(4) {
            0 => format!("plain{i}"),
            1 => format!("a,b{i}"),
            2 => format!("line\nbreak{i}"),
            _ => format!("say \"hi\" {i}"),
        };
        want.push((i, q, name.clone()));
        let quoted = format!("\"{}\"", name.replace('"', "\"\""));
        text.extend_from_slice(format!("{i},{q},{quoted}\n").as_bytes());
    }
    for (name, idx) in all_indexes(&text) {
        let t = fields(&text, &idx, 3).unwrap();
        assert_eq!(t.rows, 3000, "{name}");
        for (row, w) in want.iter().enumerate() {
            assert_eq!(swar_i64(t.field(&text, row, 0)), Some(w.0), "{name} id");
            assert_eq!(swar_i64(t.field(&text, row, 1)), Some(w.1), "{name} qty");
            assert_eq!(unquote(t.field(&text, row, 2)).as_ref(), w.2.as_bytes(), "{name} name");
        }
    }
}

fn assert_json_equal(buf: &[u8], what: &str) {
    let want = json::scalar(buf);
    assert_eq!(json::portable(buf), want, "portable: {what}");
    if let Some(got) = json::neon(buf) {
        assert_eq!(got, want, "neon: {what}");
    }
}

#[test]
fn every_json_index_equals_the_scalar_state_machine_on_random_hostile_text() {
    // Many backslashes and quotes, so runs of escapes cross 64-byte block edges.
    let alphabet = [b'"', b'"', b'\\', b'\\', b'\\', b'{', b'}', b'[', b']', b':', b',', b'\n', b'a', b' ', b';', b'z'];
    for seed in 0..600u64 {
        let mut r = Rng(seed);
        let len = match seed % 6 {
            0 => r.below(8),
            1 => 63 + r.below(3),
            2 => 127 + r.below(3),
            _ => r.below(700),
        };
        let buf: Vec<u8> = (0..len).map(|_| *r.pick(&alphabet)).collect();
        assert_json_equal(&buf, &format!("seed {seed} len {len}"));
    }
}

#[test]
fn an_escape_run_across_a_block_edge_keeps_its_parity() {
    // A string holding `n` backslashes then a quote, placed so the run straddles byte 64. An odd run escapes the quote.
    for start in 50..66usize {
        for n in 0..9usize {
            let mut buf = vec![b' '; start];
            buf.push(b'"');
            buf.extend(std::iter::repeat_n(b'\\', n));
            buf.extend_from_slice(b"\",:{}\n[1,2]\n");
            assert_json_equal(&buf, &format!("start {start} run {n}"));
        }
    }
}

#[test]
fn a_json_line_is_cut_at_its_structure_only() {
    let line = br#"{"a":"x,y:{}","b":[1,"q\"z"]}
"#;
    let found: Vec<u8> = json::scalar(line).iter().map(|&i| line[i as usize]).collect();
    assert_eq!(found, b"{:,:[,]}\n");
    assert_json_equal(line, "one line");
}
