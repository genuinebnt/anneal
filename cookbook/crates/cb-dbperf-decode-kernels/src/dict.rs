//! A dictionary-encoded string column and an equality scan on it.

use crate::{horizontal, width_for};

pub struct DictColumn {
    pub dict: Vec<Vec<u8>>, // distinct strings, sorted
    pub w: u32,
    pub codes: Vec<u32>, // horizontal packed
    pub n: usize,
}

impl DictColumn {
    pub fn build(values: &[Vec<u8>]) -> DictColumn {
        let mut dict: Vec<Vec<u8>> = values.to_vec();
        dict.sort();
        dict.dedup();
        let w = width_for(dict.len().saturating_sub(1) as u32);
        let codes: Vec<u32> = values.iter().map(|v| dict.binary_search(v).unwrap() as u32).collect();
        DictColumn { codes: horizontal::pack(&codes, w), dict, w, n: values.len() }
    }

    /// Decode every value to its string and compare: what an engine without compressed execution does.
    pub fn count_eq_decoding(&self, target: &[u8]) -> usize {
        let mut codes = Vec::new();
        horizontal::unpack_unrolled(&self.codes, self.n, self.w, &mut codes);
        codes.iter().filter(|&&c| self.dict[c as usize].as_slice() == target).count()
    }

    /// Look the target up once, then compare integer codes. A string not in the dictionary matches nothing, with no scan.
    pub fn count_eq_codes(&self, target: &[u8]) -> usize {
        let Ok(code) = self.dict.binary_search_by(|d| d.as_slice().cmp(target)) else { return 0 };
        let mut codes = Vec::new();
        horizontal::unpack_unrolled(&self.codes, self.n, self.w, &mut codes);
        codes.iter().filter(|&&c| c == code as u32).count()
    }

    /// Plain oracle over the raw values.
    pub fn count_eq_oracle(values: &[Vec<u8>], target: &[u8]) -> usize {
        values.iter().filter(|v| v.as_slice() == target).count()
    }
}
