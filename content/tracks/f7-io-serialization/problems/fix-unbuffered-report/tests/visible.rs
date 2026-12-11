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
fn small_report_bytes() {
    let mut sink = Counting::default();
    write_report(
        &mut sink,
        &[
            Row {
                id: 1,
                name: "ada",
                score: 0.5,
            },
            Row {
                id: 2,
                name: "grace",
                score: 10.0,
            },
        ],
    )
    .unwrap();
    check!(
        r#"two rows"#,
        String::from_utf8(sink.bytes).unwrap(),
        "1,ada,0.50\n2,grace,10.00\n"
    );
}

#[test]
fn empty_report_writes_nothing() {
    let mut sink = Counting::default();
    write_report(&mut sink, &[]).unwrap();
    check!(r#"no rows"#, (sink.calls, sink.bytes.len()), (0, 0));
}

#[test]
fn a_small_report_is_one_write() {
    let mut sink = Counting::default();
    write_report(&mut sink, &rows(100)).unwrap();
    check!(r#"100 rows, about 2 KB"#, sink.calls, 1);
}

#[test]
fn a_big_report_is_few_writes() {
    let mut sink = Counting::default();
    write_report(&mut sink, &rows(10_000)).unwrap();
    check!(
        r#"10,000 rows: calls <= bytes / 4096 + 2"#,
        sink.calls <= sink.bytes.len() / 4096 + 2,
        true
    );
}

#[test]
fn the_bytes_are_the_same_when_big() {
    let r = rows(10_000);
    let mut sink = Counting::default();
    write_report(&mut sink, &r).unwrap();
    check!(
        r#"10,000 rows"#,
        String::from_utf8(sink.bytes).unwrap() == expected(&r),
        true
    );
}

#[test]
fn a_failing_writer_is_an_error() {
    let r = write_report(
        FailAfter {
            limit: 100,
            taken: 0,
        },
        &rows(1000),
    );
    check!(
        r#"a writer that fails after 100 bytes, 1,000 rows"#,
        r.is_err(),
        true
    );
}
