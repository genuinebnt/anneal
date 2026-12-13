//! The everyday core: weak passwords refused, a token stored only as its hash and used once, the same error and the
//! same hashing work for an unknown address and a wrong password, a lock after five failures, and a reset that is
//! single use, expires, and ends the old sessions.

use std::sync::atomic::Ordering;

use crate::service::{AuthError, LOCK_AFTER, RESET_TTL, Svc};

pub fn everyday_core() {
    println!("== Everyday core: register -> verify -> login, uniform errors, lockout, reset");
    let s = Svc::new(1000);
    assert_eq!(
        s.register("a@x.co", "short"),
        Err(AuthError::WeakPassword("too_short"))
    );
    assert_eq!(
        s.register("a@x.co", "Password"),
        Err(AuthError::WeakPassword("too_common"))
    );
    let tok = s
        .register("  A@X.co ", "correct horse battery")
        .unwrap()
        .unwrap();
    assert_eq!(s.register("a@x.co", "another long one").unwrap(), None); // duplicate: same Ok shape for the caller
    // token is stored hashed: the raw token appears nowhere in the DB
    let leaked: i64 =
        s.db.lock()
            .query_row("SELECT count(*) FROM tokens WHERE hash=?", [&tok], |r| {
                r.get(0)
            })
            .unwrap();
    assert_eq!(leaked, 0);
    assert_eq!(
        s.login("a@x.co", "correct horse battery", None, None, false)
            .unwrap_err(),
        AuthError::NotVerified
    );
    s.verify_email(&tok).unwrap();
    assert_eq!(s.verify_email(&tok), Err(AuthError::BadToken)); // single use
    let sess = s
        .login("a@x.co", "correct horse battery", None, None, false)
        .unwrap();
    assert!(s.session_user(&sess.id).is_some());
    // uniform error + equal hashing work for unknown vs wrong password
    let before = s.hash_calls.load(Ordering::Relaxed);
    assert_eq!(
        s.login("ghost@x.co", "whatever123", None, None, false)
            .unwrap_err(),
        AuthError::InvalidCredentials
    );
    let unknown = s.hash_calls.load(Ordering::Relaxed) - before;
    let before = s.hash_calls.load(Ordering::Relaxed);
    assert_eq!(
        s.login("a@x.co", "wrong password", None, None, false)
            .unwrap_err(),
        AuthError::InvalidCredentials
    );
    assert_eq!(s.hash_calls.load(Ordering::Relaxed) - before, unknown);
    // lockout after LOCK_AFTER consecutive failures, even the right password is refused until it expires
    for _ in 0..LOCK_AFTER - 1 {
        let _ = s.login("a@x.co", "nope nope nope", None, None, false);
    }
    assert!(matches!(
        s.login("a@x.co", "correct horse battery", None, None, false),
        Err(AuthError::Locked { retry_after: 60 })
    ));
    s.advance(61);
    assert!(
        s.login("a@x.co", "correct horse battery", None, None, false)
            .is_ok()
    );
    // reset: expiring, single-use, kills sessions
    let r1 = s.request_reset("a@x.co").unwrap();
    let r2 = s.request_reset("a@x.co").unwrap();
    assert_eq!(
        s.reset_password(&r1, "brand new password"),
        Err(AuthError::BadToken)
    ); // superseded
    s.advance(RESET_TTL + 1);
    assert_eq!(
        s.reset_password(&r2, "brand new password"),
        Err(AuthError::BadToken)
    ); // expired
    let r3 = s.request_reset("a@x.co").unwrap();
    s.reset_password(&r3, "brand new password").unwrap();
    assert!(s.session_user(&sess.id).is_none(), "old sessions revoked");
    assert!(s.request_reset("ghost@x.co").is_none()); // HTTP layer answers 202 either way
    assert!(
        s.login("a@x.co", "brand new password", None, None, false)
            .is_ok()
    );
    println!(
        "   lifecycle ok; unknown-email path costs {unknown} hash call(s), same as wrong password"
    );
}
