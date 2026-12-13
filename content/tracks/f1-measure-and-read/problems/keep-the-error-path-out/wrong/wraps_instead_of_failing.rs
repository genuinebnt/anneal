#[cold]
#[inline(never)]
fn overflow_at(i: usize) -> String {
    format!("overflow at index {i}")
}

/// The sum of `xs`, or the index of the first element at which the running total no longer fits a `u32`, as text.
pub fn checked_total(xs: &[u32]) -> Result<u32, String> {
    let mut total = 0u32;
    for (i, &x) in xs.iter().enumerate() {
        total = match Some(total.wrapping_add(x)) {
            Some(t) => t,
            None => return Err(overflow_at(i)),
        };
    }
    Ok(total)
}
