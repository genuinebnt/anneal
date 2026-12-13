/// The sum of `xs`, or the index of the first element at which the running total no longer fits a `u32`, as text.
pub fn checked_total(xs: &[u32]) -> Result<u32, String> {
    let mut total = 0u32;
    for (i, &x) in xs.iter().enumerate() {
        total = match total.checked_add(x) {
            Some(t) => t,
            None => return Err(format!("overflow at index {i}")),
        };
    }
    Ok(total)
}
