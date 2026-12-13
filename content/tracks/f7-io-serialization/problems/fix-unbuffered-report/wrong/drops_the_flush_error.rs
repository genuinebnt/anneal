use std::io::{self, BufWriter, Write};

/// One line of the report.
pub struct Row<'a> {
    pub id: u32,
    pub name: &'a str,
    pub score: f64,
}

/// Writes one line `id,name,score` per row, with the score to two decimals and no quoting or escaping.
pub fn write_report<W: Write>(mut out: W, rows: &[Row]) -> io::Result<()> {
    let mut out = BufWriter::new(out);
    for r in rows {
        write!(out, "{}", r.id)?;
        out.write_all(b",")?;
        out.write_all(r.name.as_bytes())?;
        out.write_all(b",")?;
        write!(out, "{:.2}", r.score)?;
        out.write_all(b"\n")?;
    }
    let _ = out.flush();
    Ok(())
}
