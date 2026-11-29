//! The second factor. Enrolment stores a base32 secret, and turns MFA on only after a valid code. A code is accepted
//! one step either side for clock skew, but never at or before the last accepted step, so a sniffed code cannot be
//! replayed. Eight recovery codes are shown once, stored hashed, and each works once.

use rusqlite::{Connection, params};

use crate::crypto::{b32_decode, b32_encode, ct_eq, hex, hotp, sha256};
use crate::service::{Svc, UserRow};

impl Svc {
    // ---- MFA
    pub(crate) fn begin_totp(&self, email: &str) -> String {
        let secret = b32_encode(&self.rand_bytes(20));
        self.db
            .lock()
            .execute(
                "UPDATE users SET totp=?, totp_on=0 WHERE email=?",
                params![secret, email],
            )
            .unwrap();
        secret
    }
    /// User proves they scanned the QR code by entering a valid code; only then is MFA enforced. Returns the recovery codes (shown once).
    pub(crate) fn confirm_totp(&self, email: &str, code: &str) -> Option<Vec<String>> {
        let c = self.db.lock();
        let u = Self::user(&c, email)?;
        let key = b32_decode(u.totp.as_deref()?)?;
        let step = self.now() / 30;
        if !(step - 1..=step + 1).any(|s| {
            ct_eq(
                format!("{:06}", hotp(&key, s, 6)).as_bytes(),
                code.as_bytes(),
            )
        }) {
            return None;
        }
        c.execute(
            "UPDATE users SET totp_on=1, last_counter=? WHERE id=?",
            params![step as i64, u.id],
        )
        .unwrap();
        let codes: Vec<String> = (0..8)
            .map(|_| {
                let b = self.rand_bytes(5);
                format!("{}-{}", hex(&b[..2]), hex(&b[2..]))
            })
            .collect();
        for code in &codes {
            c.execute(
                "INSERT INTO recovery(user_id,hash) VALUES(?,?)",
                params![u.id, hex(&sha256(code.as_bytes()))],
            )
            .unwrap();
        }
        Some(codes)
    }
    pub(crate) fn check_second_factor(&self, c: &Connection, u: &UserRow, code: &str) -> bool {
        if let Some(key) = u.totp.as_deref().and_then(b32_decode) {
            let step = self.now() / 30;
            // accept +-1 step for clock skew, but never a step <= last accepted one (replay of a sniffed code)
            for s in (step - 1..=step + 1).filter(|s| *s as i64 > u.last_counter) {
                if ct_eq(
                    format!("{:06}", hotp(&key, s, 6)).as_bytes(),
                    code.as_bytes(),
                ) {
                    c.execute(
                        "UPDATE users SET last_counter=? WHERE id=?",
                        params![s as i64, u.id],
                    )
                    .unwrap();
                    return true;
                }
            }
        }
        // recovery code: single use
        c.execute(
            "UPDATE recovery SET used=1 WHERE user_id=? AND hash=? AND used=0",
            params![u.id, hex(&sha256(code.as_bytes()))],
        )
        .unwrap()
            == 1
    }
}

#[cfg(test)]
mod tests {
    use crate::crypto::{b32_decode, hotp};
    use crate::service::Svc;

    #[test]
    fn one_step_of_skew_is_accepted_and_two_are_not() {
        let s = Svc::new(1000);
        let token = s.register("m@x.co", "long enough pw").unwrap().unwrap();
        s.verify_email(&token).unwrap();
        let key = b32_decode(&s.begin_totp("m@x.co")).unwrap();
        let step = s.now() / 30;
        let code = |at: u64| format!("{:06}", hotp(&key, at, 6));
        // two steps ahead is outside the window, unless its code happens to equal one inside it
        let too_far = code(step + 2);
        if !(step - 1..=step + 1).any(|at| code(at) == too_far) {
            assert!(s.confirm_totp("m@x.co", &too_far).is_none());
        }
        assert!(s.confirm_totp("m@x.co", &code(step - 1)).is_some());
    }
}
