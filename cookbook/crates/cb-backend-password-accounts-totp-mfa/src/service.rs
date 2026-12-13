//! The account service's store and tools. Five SQLite tables (users, one-time tokens, sessions, remember-me cookies and
//! recovery codes) behind one lock, a clock the checks move by hand, and a seeded random source so runs repeat.
//! Passwords are stored as `pbkdf2-sha256$iters$salt$hash`, so the cost can rise later. Tokens are stored only as
//! their SHA-256, and a token is used up by one atomic `UPDATE`.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::{ct_eq, hex, pbkdf2_sha256, sha256, unhex};

#[derive(Debug, PartialEq)]
pub(crate) enum AuthError {
    InvalidCredentials, // same for unknown email and wrong password
    Locked { retry_after: u64 },
    NotVerified,
    MfaRequired,
    WeakPassword(&'static str),
    BadToken,
}
pub(crate) const LOCK_AFTER: i64 = 5;
pub(crate) const SESSION_TTL: u64 = 12 * 3600;
pub(crate) const REMEMBER_TTL: u64 = 30 * 86400;
pub(crate) const RESET_TTL: u64 = 30 * 60;
pub(crate) const VERIFY_TTL: u64 = 24 * 3600;

pub(crate) struct Svc {
    pub(crate) db: Mutex<Connection>,
    now: AtomicU64,
    rng: Mutex<u64>,
    pub(crate) iters: AtomicU32,
    pub(crate) hash_calls: AtomicU32,
}
pub(crate) struct UserRow {
    pub(crate) id: i64,
    pub(crate) pw: String,
    pub(crate) verified: bool,
    pub(crate) fails: i64,
    pub(crate) locked_until: i64,
    pub(crate) totp: Option<String>,
    pub(crate) totp_on: bool,
    pub(crate) last_counter: i64,
}

#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) id: String,
    #[expect(
        dead_code,
        reason = "when the session ends; the HTTP layer sends the same TTL as the cookie's Max-Age"
    )]
    pub(crate) expires: u64,
    pub(crate) remember: Option<String>,
}

impl Svc {
    pub(crate) fn new(iters: u32) -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE users(id INTEGER PRIMARY KEY, email TEXT UNIQUE NOT NULL, pw TEXT NOT NULL, verified INT NOT NULL DEFAULT 0,
               fails INT NOT NULL DEFAULT 0, locked_until INT NOT NULL DEFAULT 0, totp TEXT, totp_on INT NOT NULL DEFAULT 0, last_counter INT NOT NULL DEFAULT 0);
             CREATE TABLE tokens(hash TEXT PRIMARY KEY, user_id INT NOT NULL, purpose TEXT NOT NULL, expires INT NOT NULL, used INT NOT NULL DEFAULT 0);
             CREATE TABLE sessions(hash TEXT PRIMARY KEY, user_id INT NOT NULL, expires INT NOT NULL);
             CREATE TABLE remember(selector TEXT PRIMARY KEY, vhash TEXT NOT NULL, user_id INT NOT NULL, expires INT NOT NULL);
             CREATE TABLE recovery(user_id INT NOT NULL, hash TEXT NOT NULL, used INT NOT NULL DEFAULT 0, PRIMARY KEY(user_id, hash));",
        )
        .unwrap();
        Svc {
            db: Mutex::new(db),
            now: AtomicU64::new(1_700_000_000),
            rng: Mutex::new(0x2545F4914F6CDD1D),
            iters: AtomicU32::new(iters),
            hash_calls: AtomicU32::new(0),
        }
    }
    pub(crate) fn now(&self) -> u64 {
        self.now.load(Ordering::Relaxed)
    }
    pub(crate) fn advance(&self, secs: u64) {
        self.now.fetch_add(secs, Ordering::Relaxed);
    }
    pub(crate) fn rand_bytes(&self, n: usize) -> Vec<u8> {
        let mut s = self.rng.lock();
        (0..n)
            .map(|_| {
                *s ^= *s << 13;
                *s ^= *s >> 7;
                *s ^= *s << 17;
                (*s >> 24) as u8
            })
            .collect()
    }
    // ---- password hashing: "pbkdf2-sha256$iters$salt$hash"
    pub(crate) fn hash_password(&self, pw: &str, iters: u32) -> String {
        self.hash_calls.fetch_add(1, Ordering::Relaxed);
        let salt = self.rand_bytes(16);
        format!(
            "pbkdf2-sha256${iters}${}${}",
            hex(&salt),
            hex(&pbkdf2_sha256(pw.as_bytes(), &salt, iters, 32))
        )
    }
    pub(crate) fn verify_password(&self, pw: &str, stored: &str) -> (bool, bool) {
        self.hash_calls.fetch_add(1, Ordering::Relaxed);
        let p: Vec<&str> = stored.split('$').collect();
        let iters: u32 = p[1].parse().unwrap();
        let got = pbkdf2_sha256(pw.as_bytes(), &unhex(p[2]), iters, 32);
        (
            ct_eq(&got, &unhex(p[3])),
            iters < self.iters.load(Ordering::Relaxed),
        ) // (ok, needs_rehash)
    }
    pub(crate) fn check_policy(pw: &str) -> Result<(), AuthError> {
        // NIST 800-63B: length matters, composition rules do not; block known-bad passwords.
        const COMMON: [&str; 4] = ["password", "12345678", "qwertyui", "letmein1"];
        match pw.chars().count() {
            0..8 => Err(AuthError::WeakPassword("too_short")),
            65.. => Err(AuthError::WeakPassword("too_long")),
            _ if COMMON.contains(&pw.to_lowercase().as_str()) => {
                Err(AuthError::WeakPassword("too_common"))
            }
            _ => Ok(()),
        }
    }
    // ---- one-time tokens: only the hash is stored
    pub(crate) fn issue_token(
        &self,
        c: &Connection,
        user_id: i64,
        purpose: &str,
        ttl: u64,
    ) -> String {
        let raw = hex(&self.rand_bytes(32));
        c.execute(
            "INSERT INTO tokens(hash,user_id,purpose,expires) VALUES(?,?,?,?)",
            params![
                hex(&sha256(raw.as_bytes())),
                user_id,
                purpose,
                (self.now() + ttl) as i64
            ],
        )
        .unwrap();
        raw
    }
    pub(crate) fn consume_token(
        &self,
        c: &Connection,
        raw: &str,
        purpose: &str,
    ) -> Result<i64, AuthError> {
        let h = hex(&sha256(raw.as_bytes()));
        // single atomic UPDATE: two concurrent requests cannot both consume the token
        let n = c
            .execute(
                "UPDATE tokens SET used=1 WHERE hash=? AND purpose=? AND used=0 AND expires>?",
                params![h, purpose, self.now() as i64],
            )
            .unwrap();
        if n != 1 {
            return Err(AuthError::BadToken);
        }
        Ok(
            c.query_row("SELECT user_id FROM tokens WHERE hash=?", [h], |r| r.get(0))
                .unwrap(),
        )
    }
    pub(crate) fn user(c: &Connection, email: &str) -> Option<UserRow> {
        c.query_row("SELECT id,pw,verified,fails,locked_until,totp,totp_on,last_counter FROM users WHERE email=?", [email], |r| {
            Ok(UserRow { id: r.get(0)?, pw: r.get(1)?, verified: r.get::<_, i64>(2)? != 0, fails: r.get(3)?, locked_until: r.get(4)?, totp: r.get(5)?, totp_on: r.get::<_, i64>(6)? != 0, last_counter: r.get(7)? })
        })
        .optional()
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_counts_characters_not_bytes() {
        assert_eq!(
            Svc::check_policy("ééééééé"),
            Err(AuthError::WeakPassword("too_short"))
        );
        assert!(Svc::check_policy(&"é".repeat(64)).is_ok());
        assert_eq!(
            Svc::check_policy("LetMeIn1"),
            Err(AuthError::WeakPassword("too_common"))
        );
    }

    #[test]
    fn a_raised_cost_asks_for_a_rehash() {
        let s = Svc::new(2000);
        let old = s.hash_password("long enough pw", 1000);
        assert!(old.starts_with("pbkdf2-sha256$1000$"));
        assert_eq!(s.verify_password("long enough pw", &old), (true, true));
        assert_eq!(s.verify_password("wrong", &old), (false, true));
    }
}
