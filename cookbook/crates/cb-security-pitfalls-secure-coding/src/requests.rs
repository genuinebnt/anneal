//! Requests that carry more than they should. Mass assignment: a body that sets a field the form never offered.
//! CSRF: a request from another site that arrives with the victim's cookie.

use std::collections::HashMap;

use serde::Deserialize;

use crate::secrets::fixed_eq;

// ---- 15. mass assignment
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub(crate) struct User {
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) is_admin: bool,
}
/// The request type lists only what a client may change.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileUpdate {
    display_name: String,
}
pub(crate) fn vuln_update(_current: &User, body: &str) -> Option<User> {
    serde_json::from_str(body).ok()
}
pub(crate) fn fixed_update(current: &User, body: &str) -> Option<User> {
    let u: ProfileUpdate = serde_json::from_str(body).ok()?;
    Some(User {
        display_name: u.display_name,
        ..current.clone()
    })
}

// ---- 16. CSRF
pub(crate) struct Request<'a> {
    pub(crate) cookie_session: Option<&'a str>, // the browser attaches this even on cross-site requests (without SameSite)
    pub(crate) origin: Option<&'a str>,
    pub(crate) csrf_field: Option<&'a str>,
}
pub(crate) struct Bank {
    sessions: HashMap<String, (String, String)>, // session id -> (user, csrf token)
    pub(crate) transfers: Vec<String>,           // who was charged: the checks read and clear it
}
impl Bank {
    pub(crate) const ORIGIN: &'static str = "https://bank.example";
    pub(crate) fn new(sessions: HashMap<String, (String, String)>) -> Self {
        Bank {
            sessions,
            transfers: vec![],
        }
    }
    pub(crate) fn vuln_transfer(&mut self, r: &Request) -> bool {
        let Some((user, _)) = r.cookie_session.and_then(|s| self.sessions.get(s)) else {
            return false;
        };
        self.transfers.push(user.clone());
        true
    }
    /// Two independent checks: the Origin header (browsers set it, pages cannot forge it) and a per-session token that
    /// another site cannot read. SameSite cookies are a third layer.
    pub(crate) fn fixed_transfer(&mut self, r: &Request) -> bool {
        let Some((_, token)) = r.cookie_session.and_then(|s| self.sessions.get(s)) else {
            return false;
        };
        let token_ok = r
            .csrf_field
            .is_some_and(|f| fixed_eq(f.as_bytes(), token.as_bytes()).0);
        r.origin == Some(Self::ORIGIN) && token_ok && self.vuln_transfer(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_the_client_may_not_change_keep_their_stored_value() {
        let admin = User {
            display_name: "root".into(),
            is_admin: true,
        };
        let renamed = fixed_update(&admin, r#"{"display_name":"Root"}"#).unwrap();
        assert!(renamed.is_admin, "a rename does not demote an admin");
        assert!(
            fixed_update(&admin, r#"{}"#).is_none(),
            "the name is required"
        );
    }

    #[test]
    fn a_request_without_a_session_changes_nothing() {
        let mut bank = Bank::new(HashMap::new());
        let anonymous = Request {
            cookie_session: None,
            origin: Some(Bank::ORIGIN),
            csrf_field: Some("x"),
        };
        assert!(!bank.vuln_transfer(&anonymous) && !bank.fixed_transfer(&anonymous));
        assert!(bank.transfers.is_empty());
    }
}
