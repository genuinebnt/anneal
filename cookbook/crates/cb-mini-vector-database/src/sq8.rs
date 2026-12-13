//! SQ8 codes: one byte per dimension, fitted per segment. Graph search scores these; the best candidates are then
//! rescored with the full vectors.

use crate::schema::Metric;

// ============================================================ SQ8 codes ============================================================
/// One byte per dimension with a per-dimension [min, min + 255*step] range fitted on the segment.
#[derive(PartialEq)]
pub(crate) struct Sq8 {
    mins: Vec<f32>,
    steps: Vec<f32>,
    codes: Vec<u8>,
}
impl Sq8 {
    pub(crate) fn build(vectors: &[f32], dim: usize) -> Sq8 {
        let (mut mins, mut maxs) = (vec![f32::INFINITY; dim], vec![f32::NEG_INFINITY; dim]);
        for row in vectors.chunks_exact(dim) {
            for d in 0..dim {
                mins[d] = mins[d].min(row[d]);
                maxs[d] = maxs[d].max(row[d]);
            }
        }
        let steps: Vec<f32> = (0..dim)
            .map(|d| ((maxs[d] - mins[d]) / 255.0).max(1e-9))
            .collect();
        let codes = vectors
            .chunks_exact(dim)
            .flat_map(|row| {
                (0..dim)
                    .map(|d| ((row[d] - mins[d]) / steps[d]).round().clamp(0.0, 255.0) as u8)
                    .collect::<Vec<_>>()
            })
            .collect();
        Sq8 { mins, steps, codes }
    }
    fn decode(&self, row: usize) -> impl Iterator<Item = f32> + '_ {
        let dim = self.mins.len();
        self.codes[row * dim..(row + 1) * dim]
            .iter()
            .enumerate()
            .map(|(d, &c)| self.mins[d] + c as f32 * self.steps[d])
    }
    /// ASYMMETRIC distance: float query against decoded codes, without materialising the decoded vector.
    pub(crate) fn distance(&self, metric: Metric, q: &[f32], row: usize) -> f32 {
        let pairs = q.iter().zip(self.decode(row));
        match metric {
            Metric::L2 => pairs.map(|(x, y)| (x - y) * (x - y)).sum(),
            Metric::Cosine => 1.0 - pairs.map(|(x, y)| x * y).sum::<f32>(),
            Metric::Dot => -pairs.map(|(x, y)| x * y).sum::<f32>(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_one_byte_per_dimension_and_close_to_the_vectors() {
        let vectors = [0.0, 10.0, 1.0, -10.0, 0.5, 0.0];
        let sq = Sq8::build(&vectors, 2);
        assert_eq!(sq.codes.len(), 6);
        for row in 0..3 {
            let q = &vectors[row * 2..row * 2 + 2];
            assert!(
                sq.distance(Metric::L2, q, row) < 0.01,
                "row {row} decodes near itself"
            );
        }
    }

    #[test]
    fn a_constant_dimension_does_not_divide_by_zero() {
        let sq = Sq8::build(&[5.0, 5.0, 5.0], 1);
        assert!(sq.distance(Metric::L2, &[5.0], 2).is_finite());
    }
}
