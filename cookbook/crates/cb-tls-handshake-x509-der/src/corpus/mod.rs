//! What the checks start from: a hand-built PKI and a generator of random DER structures.

mod pki; // root -> intermediate -> leaf, built with the encoder
mod random_der; // seeded random DER values

pub(crate) use pki::{Pki, build_pki, key};
pub(crate) use random_der::gen_der;
