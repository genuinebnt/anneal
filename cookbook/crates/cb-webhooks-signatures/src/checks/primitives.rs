//! The parts on their own: SHA-256 and HMAC against known answers and against Python's `hmac`, then the verifier
//! against edge cases and 4000 seeded damaged headers.

use crate::crypto::{ct_eq, hex, hmac_sha256, sha256};
use crate::signature::{MAX_HEADER, MAX_SIGNATURES, TOLERANCE, sign_header, verify};

use super::world::T0;

/// HMAC-SHA256 against RFC 4231 test case 2, and the compare on equal, different and shorter input.
pub fn check_known_answers() {
    // sanity: HMAC-SHA256 RFC 4231 test case 2
    assert_eq!(
        hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
}

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }
}

/// Compare with an independent implementation. The constants come from Python's `hmac` and `hashlib`:
///
/// ```text
/// import hashlib, hmac
/// x, M = 0x9E3779B97F4A7C15, (1 << 64) - 1
/// def rand(n):
///     global x
///     out = bytearray()
///     for _ in range(n):
///         x ^= (x << 13) & M; x ^= x >> 7; x ^= (x << 17) & M
///         out.append((x >> 24) & 255)
///     return bytes(out)
/// macs = bytearray()
/// for k in [0, 1, 31, 32, 55, 56, 63, 64, 65, 100, 127, 128, 129, 200]:
///     for m in range(301):
///         key = rand(k); msg = rand(m)
///         macs += hmac.new(key, msg, hashlib.sha256).digest()
/// print(hashlib.sha256(macs).hexdigest())
/// print(hmac.new(b"whsec_test", b'1700000000.{"id":"evt_1"}', hashlib.sha256).hexdigest())
/// ```
pub fn check_against_python() {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    let mut macs = Vec::new();
    for k in [0, 1, 31, 32, 55, 56, 63, 64, 65, 100, 127, 128, 129, 200] {
        for m in 0..=300 {
            let key = rng.bytes(k);
            let msg = rng.bytes(m);
            macs.extend_from_slice(&hmac_sha256(&key, &msg));
        }
    }
    assert_eq!(
        hex(&sha256(&macs)),
        "db448c612b22ea1d7d79ab5e98af4e736552bcb5112d87e443e30fd67ee0befb"
    );
    assert_eq!(
        sign_header(&["whsec_test"], T0, br#"{"id":"evt_1"}"#),
        "t=1700000000,v1=c89214b5b5da833daed6f0b8c5bb6bd58cea9022bd80ccc78230f3942d632925"
    );
}

pub fn check_verifier() {
    // a longer string that continues with 256 zero bytes is not equal
    let long = [&b"a"[..], &[0u8; 256]].concat();
    assert!(!ct_eq(b"a", &long) && !ct_eq(&long, b"a"));

    let secrets = vec!["whsec_test".to_string()];
    let body = br#"{"id":"evt_1"}"#;
    let good = sign_header(&["whsec_test"], T0, body);
    let mac = good.split_once("v1=").unwrap().1.to_string();
    let check = |h: &str, now: u64| verify(&secrets, Some(h), body, now);
    assert_eq!(check(&good, T0), Ok(()));
    // The window includes its edges and has two sides. So a request stamped ahead of this clock, by no more than
    // the tolerance, passes during twice the tolerance: here from T0 - 300 until T0 + 300.
    for now in [T0 - TOLERANCE, T0 + TOLERANCE] {
        assert_eq!(check(&good, now), Ok(()));
    }
    for now in [T0 - TOLERANCE - 1, T0 + TOLERANCE + 1, 0, u64::MAX] {
        assert_eq!(check(&good, now), Err("timestamp outside tolerance"));
    }
    // the same number written another way is not what was signed
    let plus = format!("t=+{T0},v1={mac}");
    assert_eq!(check(&plus, T0), Err("malformed signature header"));
    let zero = format!("t=0{T0},v1={mac}");
    assert_eq!(check(&zero, T0), Err("no matching signature"));
    let twice = format!("t=1,t={T0},v1={mac}");
    assert_eq!(check(&twice, T0), Err("malformed signature header"));
    // a second signature may be the one that matches
    let two = format!("t={T0},v1={},v1={mac}", "0".repeat(64));
    assert_eq!(check(&two, T0), Ok(()));
    let many = format!("t={T0}{}", format!(",v1={mac}").repeat(MAX_SIGNATURES + 1));
    assert_eq!(check(&many, T0), Err("malformed signature header"));
    let huge = format!("{good},x={}", "a".repeat(MAX_HEADER));
    assert_eq!(check(&huge, T0), Err("malformed signature header"));
    // no prefix of the MAC passes, not even the empty one
    for n in 0..mac.len() {
        let short = format!("t={T0},v1={}", &mac[..n]);
        assert_eq!(check(&short, T0), Err("no matching signature"));
    }
    // an empty secret never verifies anything
    let forged = sign_header(&[""], T0, body);
    let empty = vec![String::new()];
    assert!(verify(&empty, Some(&forged), body, T0).is_err());
    assert!(verify(&[], Some(&good), body, T0).is_err());

    // seeded damage: whatever passes must still hold the signed `t` and the true MAC
    let mut rng = XorShift(7);
    let alphabet = [
        't', 'v', '1', '=', ',', ' ', '+', '0', '7', 'a', 'F', '.', '\0', 'é', '€',
    ];
    let mut passed = 0;
    for _ in 0..4_000 {
        let mut chars: Vec<char> = good.chars().collect();
        for _ in 0..1 + rng.next() % 3 {
            let at = (rng.next() % chars.len() as u64) as usize;
            let c = alphabet[(rng.next() % alphabet.len() as u64) as usize];
            match rng.next() % 4 {
                0 => chars[at] = c,
                1 => chars.insert(at, c),
                2 => drop(chars.remove(at)),
                _ => chars.extend([',', c]),
            }
        }
        let h: String = chars.into_iter().collect();
        if check(&h, T0).is_ok() {
            passed += 1;
            let parts: Vec<&str> = h.split(',').map(str::trim).collect();
            assert!(parts.contains(&format!("t={T0}").as_str()), "{h:?}");
            assert!(parts.contains(&format!("v1={mac}").as_str()), "{h:?}");
        }
    }
    assert!(passed > 0, "some damage is harmless, such as an added pair");
}
