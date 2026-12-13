//! The checks, in the order the demo runs them. First the parts on their own, with no network: the hash against known
//! answers and Python, the verifier against damaged headers, and the receiver's hand-off. Then one story over a real
//! loopback server, in eight sections that share one receiver, one clock and one sender ([`World`]). Each check
//! panics on its first failed assert. `cargo test` runs them (`tests/checks.rs`), and the binary runs them in order.

mod delivery; // 1 to 4: a signed delivery, duplicates, attacks, raw bytes
mod primitives; // the hash, the MAC and the verifier, without a network
mod receiver; // the hand-off and two copies at once, without a network
mod retries; // 5 and 6: backoff, lost acks, dead letters
mod rotation; // 7 and 8: two active secrets, a presigned request after the window
mod world; // the receiver, its worker, the server, the client and the main sender

pub use delivery::{attacks_are_rejected, duplicates, raw_bytes, signed_delivery};
pub use primitives::{check_against_python, check_known_answers, check_verifier};
pub use receiver::{check_hand_off_failure, check_two_copies_at_once};
pub use retries::{dead_letters, retries};
pub use rotation::{finish, presigned_after_the_window, secret_rotation};
pub use world::{World, check_backoff, redirects_are_not_followed};
