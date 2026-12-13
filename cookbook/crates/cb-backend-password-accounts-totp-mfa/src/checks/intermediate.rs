//! The intermediate corners: a planted pre-login session dies at login, a replayed remember-me cookie revokes the whole
//! family, a raised cost rewrites the hash on the next login, and TOTP refuses a replayed code and a reused recovery
//! code.

use std::sync::atomic::Ordering;

use rusqlite::params;

use crate::crypto::{b32_decode, hex, sha256, totp};
use crate::service::{AuthError, Session, Svc};

pub fn intermediate() {
    println!(
        "== Intermediate: session rotation, remember-me theft detection, hash upgrade, TOTP + recovery codes"
    );
    let s = Svc::new(1000);
    let t = s.register("b@x.co", "long enough pw").unwrap().unwrap();
    s.verify_email(&t).unwrap();
    // session fixation: the attacker planted `pre`; after login it is worthless
    let pre = Session {
        id: hex(&s.rand_bytes(8)),
        expires: 0,
        remember: None,
    };
    s.db.lock()
        .execute(
            "INSERT INTO sessions VALUES(?,?,?)",
            params![hex(&sha256(pre.id.as_bytes())), 0, (s.now() + 99) as i64],
        )
        .unwrap();
    assert!(s.session_user(&pre.id).is_some());
    let sess = s
        .login("b@x.co", "long enough pw", None, Some(&pre.id), true)
        .unwrap();
    assert!(
        s.session_user(&pre.id).is_none()
            && s.session_user(&sess.id).is_some()
            && sess.id != pre.id
    );
    // remember-me: normal use rotates; replaying the old cookie = theft = everything revoked
    let c1 = sess.remember.clone().unwrap();
    let s2 = s.login_remembered(&c1).unwrap();
    let c2 = s2.remember.clone().unwrap();
    assert_ne!(c1, c2);
    assert!(s.login_remembered(&c1).is_err()); // replay of the OLD cookie: selector known, validator stale
    assert!(
        s.session_user(&s2.id).is_none() && s.login_remembered(&c2).is_err(),
        "theft revokes the whole family"
    );
    // hash upgrade: raise the cost, old hash verifies once and is rewritten
    s.iters.store(2000, Ordering::Relaxed);
    s.login("b@x.co", "long enough pw", None, None, false)
        .unwrap();
    let stored: String =
        s.db.lock()
            .query_row("SELECT pw FROM users WHERE email='b@x.co'", [], |r| {
                r.get(0)
            })
            .unwrap();
    assert!(stored.starts_with("pbkdf2-sha256$2000$"));
    // TOTP enrol (needs a valid code), enforce, replay protection, recovery code
    let secret = s.begin_totp("b@x.co");
    let key = b32_decode(&secret).unwrap();
    let code = |s: &Svc| format!("{:06}", totp(&key, s.now(), 6));
    assert!(s.confirm_totp("b@x.co", "000000").is_none() || code(&s) == "000000");
    let codes = s.confirm_totp("b@x.co", &code(&s)).unwrap();
    assert_eq!(codes.len(), 8);
    assert_eq!(
        s.login("b@x.co", "long enough pw", None, None, false)
            .unwrap_err(),
        AuthError::MfaRequired
    );
    s.advance(30);
    let c = code(&s);
    assert!(
        s.login("b@x.co", "long enough pw", Some(&c), None, false)
            .is_ok()
    );
    assert!(
        s.login("b@x.co", "long enough pw", Some(&c), None, false)
            .is_err(),
        "same code twice = replay, refused"
    );
    s.advance(30);
    assert!(
        s.login("b@x.co", "long enough pw", Some(&codes[0]), None, false)
            .is_ok()
    );
    assert!(
        s.login("b@x.co", "long enough pw", Some(&codes[0]), None, false)
            .is_err(),
        "recovery code is single use"
    );
    let stored_codes: i64 =
        s.db.lock()
            .query_row(
                "SELECT count(*) FROM recovery WHERE hash=?",
                [&codes[1]],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(stored_codes, 0, "recovery codes stored hashed");
    println!("   fixation, remember-me rotation, hash upgrade, TOTP replay + recovery code: ok");
}
