//! The account lifecycle. Register (the same answer for a new and a known address), verify the email, log in with
//! one error for every wrong part and an exponential lock, mint a fresh session, keep a remember-me cookie that rotates
//! and revokes everything when a stale one comes back, and reset a password, which ends every session.

use std::sync::atomic::Ordering;

use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::{ct_eq, hex, sha256};
use crate::service::{
    AuthError, LOCK_AFTER, REMEMBER_TTL, RESET_TTL, SESSION_TTL, Session, Svc, VERIFY_TTL,
};

impl Svc {
    // ---- lifecycle
    /// Returns the verification token to e-mail. `None` when the address already exists: the HTTP answer must be identical either way.
    pub(crate) fn register(&self, email: &str, pw: &str) -> Result<Option<String>, AuthError> {
        Self::check_policy(pw)?;
        let email = email.trim().to_lowercase();
        let hash = self.hash_password(pw, self.iters.load(Ordering::Relaxed));
        let c = self.db.lock();
        let n = c
            .execute(
                "INSERT OR IGNORE INTO users(email,pw) VALUES(?,?)",
                params![email, hash],
            )
            .unwrap();
        if n == 0 {
            return Ok(None);
        }
        Ok(Some(self.issue_token(
            &c,
            c.last_insert_rowid(),
            "verify",
            VERIFY_TTL,
        )))
    }
    pub(crate) fn verify_email(&self, token: &str) -> Result<(), AuthError> {
        let c = self.db.lock();
        let uid = self.consume_token(&c, token, "verify")?;
        c.execute("UPDATE users SET verified=1 WHERE id=?", [uid])
            .unwrap();
        Ok(())
    }
    pub(crate) fn login(
        &self,
        email: &str,
        pw: &str,
        second: Option<&str>,
        pre_session: Option<&str>,
        remember: bool,
    ) -> Result<Session, AuthError> {
        let email = email.trim().to_lowercase();
        let c = self.db.lock();
        let Some(u) = Self::user(&c, &email) else {
            // equalise work: unknown email still pays for one hash, so timing does not reveal existence
            let _ =
                self.verify_password(pw, "pbkdf2-sha256$1000$00000000000000000000000000000000$00");
            return Err(AuthError::InvalidCredentials);
        };
        if u.locked_until as u64 > self.now() {
            return Err(AuthError::Locked {
                retry_after: u.locked_until as u64 - self.now(),
            });
        }
        let (ok, rehash) = self.verify_password(pw, &u.pw);
        if !ok {
            let fails = u.fails + 1;
            let lock = if fails >= LOCK_AFTER {
                self.now() + (60u64 << (fails - LOCK_AFTER).min(6))
            } else {
                0
            }; // 60 s, 120 s, ... cap ~1 h
            c.execute(
                "UPDATE users SET fails=?, locked_until=? WHERE id=?",
                params![fails, lock as i64, u.id],
            )
            .unwrap();
            return Err(AuthError::InvalidCredentials);
        }
        if !u.verified {
            return Err(AuthError::NotVerified);
        }
        if u.totp_on {
            let code = second.ok_or(AuthError::MfaRequired)?;
            if !self.check_second_factor(&c, &u, code) {
                c.execute("UPDATE users SET fails=fails+1 WHERE id=?", [u.id])
                    .unwrap();
                return Err(AuthError::InvalidCredentials);
            }
        }
        c.execute(
            "UPDATE users SET fails=0, locked_until=0 WHERE id=?",
            [u.id],
        )
        .unwrap();
        if rehash {
            let h = self.hash_password(pw, self.iters.load(Ordering::Relaxed));
            c.execute("UPDATE users SET pw=? WHERE id=?", params![h, u.id])
                .unwrap();
        }
        // session fixation defence: the pre-login id dies, a fresh one is minted
        if let Some(old) = pre_session {
            c.execute(
                "DELETE FROM sessions WHERE hash=?",
                [hex(&sha256(old.as_bytes()))],
            )
            .unwrap();
        }
        Ok(self.new_session(&c, u.id, remember))
    }
    fn new_session(&self, c: &Connection, uid: i64, remember: bool) -> Session {
        let id = hex(&self.rand_bytes(32));
        let expires = self.now() + SESSION_TTL;
        c.execute(
            "INSERT INTO sessions VALUES(?,?,?)",
            params![hex(&sha256(id.as_bytes())), uid, expires as i64],
        )
        .unwrap();
        let remember = remember.then(|| {
            let (sel, val) = (hex(&self.rand_bytes(8)), hex(&self.rand_bytes(16)));
            c.execute(
                "INSERT INTO remember VALUES(?,?,?,?)",
                params![
                    sel,
                    hex(&sha256(val.as_bytes())),
                    uid,
                    (self.now() + REMEMBER_TTL) as i64
                ],
            )
            .unwrap();
            format!("{sel}:{val}")
        });
        Session {
            id,
            expires,
            remember,
        }
    }
    pub(crate) fn session_user(&self, id: &str) -> Option<i64> {
        self.db
            .lock()
            .query_row(
                "SELECT user_id FROM sessions WHERE hash=? AND expires>?",
                params![hex(&sha256(id.as_bytes())), self.now() as i64],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
    }
    /// Cookie "selector:validator" -> new session + ROTATED validator. Wrong validator for a known selector = stolen cookie: revoke all.
    pub(crate) fn login_remembered(&self, cookie: &str) -> Result<Session, AuthError> {
        let (sel, val) = cookie.split_once(':').ok_or(AuthError::BadToken)?;
        let c = self.db.lock();
        let row: Option<(String, i64, i64)> = c
            .query_row(
                "SELECT vhash,user_id,expires FROM remember WHERE selector=?",
                [sel],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .unwrap();
        let (vhash, uid, exp) = row.ok_or(AuthError::BadToken)?;
        if !ct_eq(vhash.as_bytes(), hex(&sha256(val.as_bytes())).as_bytes()) {
            c.execute("DELETE FROM remember WHERE user_id=?", [uid])
                .unwrap();
            c.execute("DELETE FROM sessions WHERE user_id=?", [uid])
                .unwrap();
            return Err(AuthError::BadToken);
        }
        if (exp as u64) < self.now() {
            return Err(AuthError::BadToken);
        }
        // rotate the VALIDATOR, keep the selector: a replay of the old cookie now matches the selector but not the validator = theft signal
        let newval = hex(&self.rand_bytes(16));
        c.execute(
            "UPDATE remember SET vhash=?, expires=? WHERE selector=?",
            params![
                hex(&sha256(newval.as_bytes())),
                (self.now() + REMEMBER_TTL) as i64,
                sel
            ],
        )
        .unwrap();
        let mut s = self.new_session(&c, uid, false);
        s.remember = Some(format!("{sel}:{newval}"));
        Ok(s)
    }
    pub(crate) fn request_reset(&self, email: &str) -> Option<String> {
        let c = self.db.lock();
        let u = Self::user(&c, &email.trim().to_lowercase())?;
        c.execute(
            "UPDATE tokens SET used=1 WHERE user_id=? AND purpose='reset'",
            [u.id],
        )
        .unwrap(); // older links die
        Some(self.issue_token(&c, u.id, "reset", RESET_TTL))
    }
    pub(crate) fn reset_password(&self, token: &str, new_pw: &str) -> Result<(), AuthError> {
        Self::check_policy(new_pw)?;
        let c = self.db.lock();
        let uid = self.consume_token(&c, token, "reset")?;
        let h = self.hash_password(new_pw, self.iters.load(Ordering::Relaxed));
        c.execute(
            "UPDATE users SET pw=?, fails=0, locked_until=0 WHERE id=?",
            params![h, uid],
        )
        .unwrap();
        c.execute("DELETE FROM sessions WHERE user_id=?", [uid])
            .unwrap(); // a reset means "I may be compromised"
        c.execute("DELETE FROM remember WHERE user_id=?", [uid])
            .unwrap();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::service::{AuthError, Svc};

    #[test]
    fn every_entry_point_normalises_the_email() {
        let s = Svc::new(1000);
        let token = s
            .register("Mixed@Case.Co", "long enough pw")
            .unwrap()
            .unwrap();
        s.verify_email(&token).unwrap();
        assert!(
            s.login("  mixed@CASE.co ", "long enough pw", None, None, false)
                .is_ok()
        );
        assert_eq!(s.register("MIXED@case.co", "another long one"), Ok(None));
        assert!(s.request_reset(" Mixed@Case.Co ").is_some());
    }

    #[test]
    fn an_expired_verification_link_is_refused() {
        let s = Svc::new(1000);
        let token = s.register("v@x.co", "long enough pw").unwrap().unwrap();
        s.advance(24 * 3600 + 1);
        assert_eq!(s.verify_email(&token), Err(AuthError::BadToken));
    }
}
