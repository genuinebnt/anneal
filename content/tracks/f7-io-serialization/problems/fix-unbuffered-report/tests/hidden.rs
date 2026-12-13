use solution::*;

use std::io::{self, Write};

/// Records how many times `write` was called and what was written: each call to the inner writer is a system call
/// when the writer is a file or a socket.
#[derive(Default)]
struct Counting {
    calls: usize,
    bytes: Vec<u8>,
}
impl Write for Counting {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A writer that fails once `limit` bytes have been accepted.
struct FailAfter {
    limit: usize,
    taken: usize,
}
impl Write for FailAfter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.taken + buf.len() > self.limit {
            return Err(io::Error::new(io::ErrorKind::Other, "disk full"));
        }
        self.taken += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.taken > self.limit {
            return Err(io::Error::new(io::ErrorKind::Other, "disk full"));
        }
        Ok(())
    }
}

#[allow(dead_code)]
fn expected(rows: &[Row]) -> String {
    rows.iter()
        .map(|r| {
            format!(
                "{},{},{:.2}
",
                r.id, r.name, r.score
            )
        })
        .collect()
}

#[allow(dead_code)]
fn rows(n: u32) -> Vec<Row<'static>> {
    (0..n)
        .map(|i| Row {
            id: i,
            name: ["ada", "grace", "edsger", "barbara"][i as usize % 4],
            score: i as f64 * 0.37,
        })
        .collect()
}

#[test]
fn an_error_that_only_shows_at_the_end_is_returned() {
    let r = write_report(
        FailAfter {
            limit: 10,
            taken: 0,
        },
        &rows(2),
    );
    check!(
        r#"a writer that fails after 10 bytes, 2 rows (24 bytes in all)"#,
        r.is_err(),
        true
    );
}

#[test]
fn a_writer_with_room_succeeds() {
    let r = write_report(
        FailAfter {
            limit: 1 << 20,
            taken: 0,
        },
        &rows(100),
    );
    check!(r#"a writer with room for everything"#, r.is_ok(), true);
}

#[test]
fn a_vec_works_as_the_writer() {
    let r = rows(50);
    let mut v = Vec::new();
    write_report(&mut v, &r).unwrap();
    check!(
        r#"&mut Vec<u8>"#,
        String::from_utf8(v).unwrap(),
        expected(&r)
    );
}

#[test]
fn a_huge_name_passes_through() {
    let long = "n".repeat(100_000);
    let mut sink = Counting::default();
    write_report(
        &mut sink,
        &[Row {
            id: 12345,
            name: &long,
            score: 1.5,
        }],
    )
    .unwrap();
    check!(
        r#"one name of 100,000 bytes"#,
        (sink.bytes.len(), sink.calls <= 100_000 / 4096 + 2),
        (100_000 + 12, true)
    );
}

#[test]
fn names_are_not_quoted() {
    let mut sink = Counting::default();
    write_report(
        &mut sink,
        &[Row {
            id: 7,
            name: "a,b\nc",
            score: 0.0,
        }],
    )
    .unwrap();
    check!(
        r#"a name with a comma and a newline"#,
        String::from_utf8(sink.bytes).unwrap(),
        "7,a,b\nc,0.00\n"
    );
}

#[test]
fn score_rounding_matches_format() {
    let r = [0.005, 1.005, -0.0, f64::NAN, f64::INFINITY].map(|score| Row {
        id: 1,
        name: "x",
        score,
    });
    let mut sink = Counting::default();
    write_report(&mut sink, &r).unwrap();
    check!(
        r#"0.005, 1.005, -0.0, NaN, infinity"#,
        String::from_utf8(sink.bytes).unwrap() == expected(&r),
        true
    );
}

#[test]
fn u32_max_id() {
    let mut sink = Counting::default();
    write_report(
        &mut sink,
        &[Row {
            id: u32::MAX,
            name: "m",
            score: 2.5,
        }],
    )
    .unwrap();
    check!(
        r#"id = u32::MAX"#,
        String::from_utf8(sink.bytes).unwrap(),
        "4294967295,m,2.50\n"
    );
}

#[test]
fn a_medium_report_is_a_handful_of_writes() {
    let mut sink = Counting::default();
    write_report(&mut sink, &rows(1000)).unwrap();
    check!(
        r#"1,000 rows (about 20 KB)"#,
        sink.calls <= sink.bytes.len() / 4096 + 2,
        true
    );
}

#[test]
fn random_reports_are_byte_identical() {
    let mut rng = anneal_prelude::Rng::new(7404);
    let names = ["", "a", "ada lovelace", "x,y", "Zoë", "名前"];
    for _ in 0..200 {
        let n = rng.int(0, 40) as usize;
        let data: Vec<(u32, &str, f64)> = (0..n)
            .map(|_| {
                (
                    rng.int(0, 1_000_000) as u32,
                    *rng.pick(&names),
                    rng.int(-5000, 5000) as f64 / 7.0,
                )
            })
            .collect();
        let rs: Vec<Row> = data
            .iter()
            .map(|&(id, name, score)| Row { id, name, score })
            .collect();
        let mut sink = Counting::default();
        write_report(&mut sink, &rs).unwrap();
        check!(
            format!("{n} random rows"),
            String::from_utf8(sink.bytes).unwrap(),
            expected(&rs)
        );
    }
}
