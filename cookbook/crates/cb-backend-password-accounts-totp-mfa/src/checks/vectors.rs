//! The primitives against the published RFC values (SHA-1 and SHA-256, HMAC, PBKDF2, HOTP, TOTP, base32), and the
//! production tips: the ones that can be asserted are, the rest are notes.

use crate::crypto::{
    b32_decode, b32_encode, ct_eq, hex, hmac, hotp, pbkdf2_sha256, sha1, sha256, totp,
};
use crate::service::{AuthError, Svc};

pub fn vectors() {
    println!("== Test vectors (published RFC values)");
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(hex(&sha256(&[b'a'; 1000])).len(), 64); // multi-block path runs
    assert_eq!(
        hex(&hmac(sha256, b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert_eq!(
        hex(&hmac(sha1, b"Jefe", b"what do ya want for nothing?")),
        "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"
    );
    assert_eq!(
        hex(&pbkdf2_sha256(b"password", b"salt", 1, 32)),
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
    );
    assert_eq!(
        hex(&pbkdf2_sha256(b"password", b"salt", 4096, 32)),
        "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
    );
    let key = b"12345678901234567890";
    let want = [
        755224, 287082, 359152, 969429, 338314, 254676, 287922, 162583, 399871, 520489,
    ];
    for (c, w) in want.iter().enumerate() {
        assert_eq!(hotp(key, c as u64, 6), *w);
    }
    for (t, w) in [
        (59u64, 94287082u32),
        (1111111109, 7081804),
        (1111111111, 14050471),
        (1234567890, 89005924),
        (2000000000, 69279037),
        (20000000000, 65353130),
    ] {
        assert_eq!(totp(key, t, 8), w, "RFC 6238 T={t}");
    }
    assert_eq!(b32_encode(b"foobar"), "MZXW6YTBOI");
    assert_eq!(b32_decode("MZXW6YTBOI======").unwrap(), b"foobar");
    assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
    println!(
        "   SHA-1/256, HMAC, PBKDF2 (1 and 4096 iters), HOTP x10, TOTP x6 (RFC 6238), base32: all match"
    );
}

pub fn production_tips() {
    println!("== Production tips and tricks");
    let s = Svc::new(1000);
    // 1. Never SHA-256(password): same input -> same output, GPU-fast. Salts differ per hash here.
    let (a, b) = (
        s.hash_password("same password", 1000),
        s.hash_password("same password", 1000),
    );
    assert_ne!(a, b);
    // 2. Encode algorithm+params in the stored string so you can migrate; verify returns needs_rehash.
    assert!(s.verify_password("same password", &a).0 && !s.verify_password("same password", &a).1);
    // 3. Compare MACs/codes with ct_eq. WHY: `==` returns at the first differing byte (timing oracle).
    assert!(!ct_eq(b"123456", b"123457"));
    // 4. Random tokens: >= 128 bits, from the OS CSPRNG (`getrandom`), hex/base64url. Hash before storing: a DB leak must not yield live links.
    assert_eq!(s.rand_bytes(32).len(), 32);
    // 5. Reset always answers "if that address exists we sent a link". WHY: no account enumeration. (asserted in everyday_core)
    // 6. Password policy: min 8 (ideally 12+), max 64-128 (cap to stop hash-DoS), no composition rules, block breached lists (HIBP k-anonymity).
    assert_eq!(
        Svc::check_policy(&"x".repeat(65)),
        Err(AuthError::WeakPassword("too_long"))
    );
    // 7. Run the KDF off the async runtime (`spawn_blocking`): 250 ms of CPU on a reactor thread stalls every other request.
    // 8. Throttle per ACCOUNT and per IP; per-account alone lets an attacker lock victims out (DoS): prefer backoff over hard lock.
    // 9. Normalise email (trim + lowercase) on EVERY entry point; unique index on the normalised column.
    // 10. TOTP: window +-1, store last counter (anti-replay), rate-limit attempts (1e6 space), show recovery codes once, hash them.
    assert_eq!(totp(b"12345678901234567890", 59, 8), 94287082);
    // 11. Cookies: HttpOnly + Secure + SameSite=Lax + __Host- prefix; session ids hashed at rest (done: sessions.hash).
    // 12. On password change/reset: revoke sessions and remember tokens; email the user about it (security notification).
    // 13. Anti-pattern: logging the request body of /login or /reset. Use redaction (backend_request_context_observability).
    println!("   13 tips asserted/noted");
}
