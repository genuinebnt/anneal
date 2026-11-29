//! The attacks on [`crate::requests`]: an `is_admin` the form never offered, and a transfer posted from another site.

use std::collections::HashMap;

use crate::requests::*;
use crate::secrets::os_token;
pub fn mass_assignment() {
    let current = User {
        display_name: "ann".into(),
        is_admin: false,
    };
    let attack = r#"{"display_name":"ann","is_admin":true}"#;
    assert!(
        vuln_update(&current, attack).unwrap().is_admin,
        "attack: set a field the form never offered"
    );
    assert!(fixed_update(&current, attack).is_none());
    assert_eq!(
        fixed_update(&current, r#"{"display_name":"Ann B"}"#).unwrap(),
        User {
            display_name: "Ann B".into(),
            is_admin: false
        }
    );
}

pub fn csrf() {
    let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let token = hex(os_token().unwrap());
    let mut bank = Bank::new(HashMap::from([(
        "sess-1".into(),
        ("alice".into(), token.clone()),
    )]));
    let forged = Request {
        cookie_session: Some("sess-1"),
        origin: Some("https://evil.example"),
        csrf_field: None,
    };
    assert!(
        bank.vuln_transfer(&forged),
        "attack: the victim's browser supplies the cookie"
    );
    bank.transfers.clear();
    assert!(!bank.fixed_transfer(&forged));
    let stolen_origin_only = Request {
        origin: Some(Bank::ORIGIN),
        csrf_field: Some("guess"),
        ..forged
    };
    assert!(!bank.fixed_transfer(&stolen_origin_only));
    let right_token_wrong_origin = Request {
        cookie_session: Some("sess-1"),
        origin: Some("https://bank.example.evil.test"),
        csrf_field: Some(&token),
    };
    assert!(!bank.fixed_transfer(&right_token_wrong_origin) && bank.transfers.is_empty());
    let honest = Request {
        cookie_session: Some("sess-1"),
        origin: Some(Bank::ORIGIN),
        csrf_field: Some(&token),
    };
    assert!(bank.fixed_transfer(&honest));
    assert_eq!(bank.transfers, ["alice"]);
}
