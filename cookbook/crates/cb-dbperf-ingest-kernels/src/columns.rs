//! From a structural index to columns: fields are `[prev + 1, pos)` between structural positions; a row ends at a newline.

pub struct Table {
    pub rows: usize,
    pub ncols: usize,
    /// (start, end) of every field, row by row.
    pub fields: Vec<(u32, u32)>,
}

/// Cut fields out of the buffer using a structural index. A final field with no trailing newline is included.
pub fn fields(buf: &[u8], index: &[u32], ncols: usize) -> Result<Table, String> {
    let mut f = Vec::with_capacity(index.len() + 1);
    let mut start = 0u32;
    let mut in_row = 0usize;
    let mut rows = 0usize;
    // positions of structural bytes, then one more virtual newline at the end if the last row has no newline
    let mut ends: Vec<(u32, bool)> = index.iter().map(|&p| (p, buf[p as usize] == b'\n')).collect();
    let last_cut = index.last().map_or(0, |&p| p + 1);
    if (last_cut as usize) < buf.len() {
        ends.push((buf.len() as u32, true));
    }
    for (end, is_nl) in ends {
        let mut e = end;
        if is_nl && e > start && buf[e as usize - 1] == b'\r' {
            e -= 1;
        }
        f.push((start, e));
        in_row += 1;
        if is_nl {
            if in_row != ncols {
                return Err(format!("row {rows} has {in_row} fields, expected {ncols}"));
            }
            in_row = 0;
            rows += 1;
        }
        start = end + 1;
    }
    Ok(Table { rows, ncols, fields: f })
}

impl Table {
    pub fn field<'a>(&self, buf: &'a [u8], row: usize, col: usize) -> &'a [u8] {
        let (s, e) = self.fields[row * self.ncols + col];
        &buf[s as usize..e as usize]
    }
}

/// Remove the quotes around a field and turn `""` into `"`. Borrows when nothing needs to change.
pub fn unquote(f: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if f.len() >= 2 && f[0] == b'"' && f[f.len() - 1] == b'"' {
        let inner = &f[1..f.len() - 1];
        if !inner.contains(&b'"') {
            return std::borrow::Cow::Borrowed(inner);
        }
        let mut out = Vec::with_capacity(inner.len());
        let mut i = 0;
        while i < inner.len() {
            out.push(inner[i]);
            i += if inner[i] == b'"' && inner.get(i + 1) == Some(&b'"') { 2 } else { 1 };
        }
        std::borrow::Cow::Owned(out)
    } else {
        std::borrow::Cow::Borrowed(f)
    }
}
