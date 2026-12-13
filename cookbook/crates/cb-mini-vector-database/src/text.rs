//! Text fields: the tokenizer and the two halves of BM25.

use crate::schema::{FieldType, Meta, Schema, Value};

// ============================================================ text ============================================================
pub(crate) fn tokenize(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}
/// All tokens of the schema's text fields, in field-name order.
pub(crate) fn doc_tokens(schema: &Schema, meta: &Meta) -> Vec<String> {
    meta.iter()
        .filter(|(k, _)| schema.fields.get(*k) == Some(&FieldType::Text))
        .flat_map(|(_, v)| {
            if let Value::Str(s) = v {
                tokenize(s)
            } else {
                vec![]
            }
        })
        .collect()
}
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;
pub(crate) fn bm25_term(tf: f64, len: f64, avg_len: f64, idf: f64) -> f64 {
    idf * tf * (BM25_K1 + 1.0) / (tf + BM25_K1 * (1.0 - BM25_B + BM25_B * len / avg_len))
}
pub(crate) fn bm25_idf(n_docs: usize, df: usize) -> f64 {
    (1.0 + (n_docs as f64 - df as f64 + 0.5) / (df as f64 + 0.5)).ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_lowercase_words() {
        assert_eq!(tokenize("Blue-River, BLUE!"), ["blue", "river", "blue"]);
    }

    #[test]
    fn rare_terms_and_short_documents_score_higher() {
        assert!(bm25_idf(100, 1) > bm25_idf(100, 50));
        assert!(bm25_term(1.0, 3.0, 10.0, 1.0) > bm25_term(1.0, 30.0, 10.0, 1.0));
        assert!(bm25_term(3.0, 10.0, 10.0, 1.0) > bm25_term(1.0, 10.0, 10.0, 1.0));
    }
}
