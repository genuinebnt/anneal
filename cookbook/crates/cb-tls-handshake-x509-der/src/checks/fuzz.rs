//! Check: 30,000 random, SEQUENCE-shaped, valid and mutated-certificate inputs. The DER decoder and the certificate
//! parser end every one in a value or an error, never a panic.

use crate::Rng;
use crate::corpus::{Pki, build_pki, gen_der};
use crate::der::{decode, encode};
use crate::x509::parse_cert;

pub fn fuzz() -> String {
    let Pki {
        root_der,
        inter_der,
        leaf_der,
        ..
    } = build_pki();
    let mut rng = Rng(0xF022_5EED);
    let (mut ok, mut err) = (0u32, 0u32);
    for i in 0..30_000 {
        let input: Vec<u8> = match i % 4 {
            0 => {
                let n = rng.below(60);
                rng.bytes(n)
            }
            1 => {
                // plausible header: SEQUENCE with a (possibly wrong) length, then random content
                let n = rng.below(40);
                let mut v = vec![0x30, rng.below(60) as u8];
                v.extend(rng.bytes(n));
                v
            }
            2 => encode(&gen_der(&mut rng, 0)),
            _ => {
                let mut d =
                    [leaf_der.clone(), inter_der.clone(), root_der.clone()][rng.below(3)].clone();
                for _ in 0..1 + rng.below(4) {
                    let j = rng.below(d.len());
                    d[j] = rng.next() as u8;
                }
                if rng.below(4) == 0 {
                    let cut = rng.below(d.len());
                    d.truncate(cut);
                }
                let _ = parse_cert(&d); // the whole X.509 layer must not panic either
                d
            }
        };
        match decode(&input) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    let line = format!(
        "-- fuzz: 30000 inputs (random, SEQUENCE-shaped, valid, mutated certificates) -> {ok} decoded, {err} rejected, 0 panics"
    );
    assert_eq!(ok + err, 30_000);
    assert!(ok > 5000 && err > 5000);
    line
}
