//! The scalar reference: the obviously-correct version of every kernel. Every other variant is tested against it.
pub fn sum_u8(a: &[u8]) -> u64 {
    a.iter().map(|&b| b as u64).sum()
}
pub fn sum_u32(a: &[u32]) -> u64 {
    a.iter().map(|&b| b as u64).sum()
}
pub fn sum_f32(a: &[f32]) -> f32 {
    a.iter().fold(0.0, |s, &x| s + x)
}
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |s, (&x, &y)| s + x * y)
}
pub fn max_u8(a: &[u8]) -> u8 {
    a.iter().copied().max().unwrap_or(0)
}
pub fn find_byte(h: &[u8], n: u8) -> Option<usize> {
    h.iter().position(|&b| b == n)
}
pub fn count_byte(h: &[u8], n: u8) -> usize {
    h.iter().filter(|&&b| b == n).count()
}
pub fn ascii_prefix(a: &[u8]) -> usize {
    a.iter().position(|&b| b >= 0x80).unwrap_or(a.len())
}
pub fn popcount(a: &[u8]) -> u64 {
    a.iter().map(|b| b.count_ones() as u64).sum()
}
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) {
    assert!(a.len() == b.len() && a.len() == out.len());
    for i in 0..a.len() {
        out[i] = a[i].saturating_add(b[i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sat_add_clamps_at_255_instead_of_wrapping() {
        let mut out = [0u8; 3];
        sat_add(&[250, 10, 128], &[10, 10, 128], &mut out);
        assert_eq!(out, [255, 20, 255]);
    }

    #[test]
    fn empty_inputs_have_neutral_results() {
        assert_eq!(sum_u8(&[]), 0);
        assert_eq!(max_u8(&[]), 0);
        assert_eq!(find_byte(&[], 1), None);
        assert_eq!(ascii_prefix(&[]), 0);
    }
}
