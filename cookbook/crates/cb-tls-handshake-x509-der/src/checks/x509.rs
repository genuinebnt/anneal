//! Checks of layer (b): time and names, the certificates the PKI is built from, every chain-validation rule, and
//! every single-bit corruption of the leaf certificate.

use crate::chain::{ChainError, FixedClock, hostname_matches, validate_chain};
use crate::corpus::{Pki, build_pki, key};
use crate::crypto::hex;
use crate::der::{Der, decode, encode};
use crate::time::{fmt_time, time_to_unix, utc};
use crate::x509::{Ca, KU_DIGITAL_SIGNATURE, KU_KEY_CERT_SIGN, Name, Spec, issue, parse_cert};

pub fn time_and_names() -> String {
    assert_eq!(utc(1970, 1, 1), 0);
    assert_eq!(utc(2000, 3, 1), 951_868_800);
    assert_eq!(fmt_time(951_868_800 + 3661), "2000-03-01 01:01:01Z");
    assert_eq!(
        time_to_unix(&Der::UtcTime("490101000000Z".into())),
        Some(utc(2049, 1, 1)),
        "YY < 50 means 20YY"
    );
    assert_eq!(
        time_to_unix(&Der::UtcTime("500101000000Z".into())),
        Some(utc(1950, 1, 1)),
        "YY >= 50 means 19YY"
    );
    assert_eq!(
        time_to_unix(&Der::GenTime("20510101000000Z".into())),
        Some(utc(2051, 1, 1))
    );
    assert_eq!(
        time_to_unix(&Der::UtcTime("251301000000Z".into())),
        None,
        "month 13"
    );
    let cases = [
        ("www.example.com", "www.example.com", true),
        ("WWW.Example.COM", "www.example.com", true),
        ("*.example.org", "a.example.org", true),
        ("*.example.org", "example.org", false),
        ("*.example.org", "a.b.example.org", false),
        ("*.com", "example.com", false),
        ("w*.example.org", "www.example.org", false),
        ("a.*.example.org", "a.b.example.org", false),
        ("*.example.org", "*.example.org", false),
        ("*.example.org", "", false),
        ("example.com.", "example.com", true),
    ];
    for (p, h, want) in cases {
        assert_eq!(hostname_matches(p, h), want, "pattern {p:?} host {h:?}");
    }
    let line = format!(
        "-- names/time: {} wildcard and case rules, UTCTime pivot (49 -> 2049, 50 -> 1950), civil-date arithmetic OK",
        cases.len()
    );
    line
}

/// Prints the three certificates of the PKI as parsed back, and checks what the encoder promised.
pub fn certificates() -> Vec<String> {
    let mut lines = Vec::new();
    let Pki {
        root_der,
        inter_der,
        leaf_der,
        rc,
        ic,
        lc,
        ..
    } = build_pki();
    lines.push(format!(
        "-- certificates assembled with the DER encoder and parsed back ({} / {} / {} bytes):",
        root_der.len(),
        inter_der.len(),
        leaf_der.len()
    ));
    for (label, c) in [("root", &rc), ("intermediate", &ic), ("leaf", &lc)] {
        lines.push(format!(
            "   {label:<12} v{} serial {} subject [{}] issuer [{}] valid {} .. {} CA {:?} keyUsage {:?} SAN {:?}",
            c.version,
            hex(&c.serial),
            c.subject.show(),
            c.issuer.show(),
            fmt_time(c.not_before),
            fmt_time(c.not_after),
            c.ca,
            c.key_usage.map(|k| format!("{k:#b}")),
            c.san_dns
        ));
        assert_eq!(c.version, 3);
    }
    assert_eq!(
        lc.serial,
        vec![0x00, 0xde, 0xad, 0xbe, 0xef, 0xca, 0xfe],
        "serial gets a 00 pad because its top bit is set"
    );
    assert_eq!(rc.issuer, rc.subject, "root is self-issued");
    assert_eq!(
        decode(&leaf_der).map(|d| encode(&d)).unwrap(),
        leaf_der,
        "DER round-trips a whole certificate"
    );
    lines
}

pub fn chain_validation() -> String {
    let Pki {
        root,
        inter,
        leaf_pub,
        rc,
        ic,
        lc,
        ..
    } = build_pki();
    let now = FixedClock(utc(2025, 6, 1));
    let roots = vec![rc.clone()];
    let chain = vec![lc.clone(), ic.clone()];
    assert_eq!(
        validate_chain(&chain, &roots, "www.example.com", &now),
        Ok(())
    );
    assert_eq!(
        validate_chain(&chain, &roots, "foo.example.org", &now),
        Ok(()),
        "wildcard SAN"
    );
    assert_eq!(
        validate_chain(&chain, &roots, "example.org", &now),
        Err(ChainError::NameMismatch)
    );
    assert_eq!(
        validate_chain(&chain, &roots, "evil.example.com", &now),
        Err(ChainError::NameMismatch),
        "CN is ignored when SAN exists"
    );
    assert_eq!(
        validate_chain(
            &chain,
            &roots,
            "www.example.com",
            &FixedClock(utc(2026, 6, 1))
        ),
        Err(ChainError::Expired(0))
    );
    assert_eq!(
        validate_chain(
            &chain,
            &roots,
            "www.example.com",
            &FixedClock(utc(2024, 6, 1))
        ),
        Err(ChainError::NotYetValid(0))
    );
    assert_eq!(
        validate_chain(
            &chain,
            &roots,
            "www.example.com",
            &FixedClock(utc(2036, 1, 1))
        ),
        Err(ChainError::Expired(0))
    );
    assert_eq!(
        validate_chain(&chain, &[], "www.example.com", &now),
        Err(ChainError::UnknownRoot)
    );
    assert_eq!(
        validate_chain(std::slice::from_ref(&lc), &roots, "www.example.com", &now),
        Err(ChainError::UnknownRoot),
        "missing intermediate"
    );
    // a leaf pretending to be a CA-signed cert but signed by the WRONG key
    let rogue = Ca {
        name: inter.name.clone(),
        pubkey: key("attacker"),
    };
    let forged = parse_cert(&issue(
        &Spec {
            subject: Name::new("www.example.com", "Evil"),
            subject_pub: key("evil"),
            serial: 9,
            not_before: utc(2025, 1, 1),
            not_after: utc(2026, 1, 1),
            ca: None,
            key_usage: None,
            sans: &["www.example.com"],
        },
        &rogue,
    ))
    .unwrap();
    assert_eq!(
        validate_chain(&[forged, ic.clone()], &roots, "www.example.com", &now),
        Err(ChainError::BadSignature(0))
    );
    // issuer is not a CA
    let leaf_ca = Ca {
        name: lc.subject.clone(),
        pubkey: leaf_pub.clone(),
    };
    let child = parse_cert(&issue(
        &Spec {
            subject: Name::new("sub.example.com", "X"),
            subject_pub: key("child"),
            serial: 3,
            not_before: utc(2025, 1, 1),
            not_after: utc(2026, 1, 1),
            ca: None,
            key_usage: None,
            sans: &["sub.example.com"],
        },
        &leaf_ca,
    ))
    .unwrap();
    assert_eq!(
        validate_chain(
            &[child, lc.clone(), ic.clone()],
            &roots,
            "sub.example.com",
            &now
        ),
        Err(ChainError::NotCa(1))
    );
    // pathLen: intermediate with pathLen 0 may not sign another intermediate
    let inter2 = Ca {
        name: Name::new("Sub Intermediate", "Example Trust"),
        pubkey: key("inter2"),
    };
    let inter2_c = parse_cert(&issue(
        &Spec {
            subject: inter2.name.clone(),
            subject_pub: inter2.pubkey.clone(),
            serial: 4,
            not_before: utc(2023, 1, 1),
            not_after: utc(2030, 1, 1),
            ca: Some((true, None)),
            key_usage: Some(KU_KEY_CERT_SIGN),
            sans: &[],
        },
        &inter,
    ))
    .unwrap();
    let leaf2 = parse_cert(&issue(
        &Spec {
            subject: Name::new("deep.example.com", "Example Inc"),
            subject_pub: key("l2"),
            serial: 5,
            not_before: utc(2025, 1, 1),
            not_after: utc(2026, 1, 1),
            ca: None,
            key_usage: None,
            sans: &["deep.example.com"],
        },
        &inter2,
    ))
    .unwrap();
    assert_eq!(
        validate_chain(
            &[leaf2, inter2_c, ic.clone()],
            &roots,
            "deep.example.com",
            &now
        ),
        Err(ChainError::PathLen(2))
    );
    // key usage without keyCertSign
    let weak = Ca {
        name: Name::new("No Sign CA", "X"),
        pubkey: key("weak"),
    };
    let weak_c = parse_cert(&issue(
        &Spec {
            subject: weak.name.clone(),
            subject_pub: weak.pubkey.clone(),
            serial: 6,
            not_before: utc(2023, 1, 1),
            not_after: utc(2030, 1, 1),
            ca: Some((true, None)),
            key_usage: Some(KU_DIGITAL_SIGNATURE),
            sans: &[],
        },
        &root,
    ))
    .unwrap();
    let l3 = parse_cert(&issue(
        &Spec {
            subject: Name::new("w.example.com", "X"),
            subject_pub: key("l3"),
            serial: 7,
            not_before: utc(2025, 1, 1),
            not_after: utc(2026, 1, 1),
            ca: None,
            key_usage: None,
            sans: &["w.example.com"],
        },
        &weak,
    ))
    .unwrap();
    assert_eq!(
        validate_chain(&[l3, weak_c], &roots, "w.example.com", &now),
        Err(ChainError::KeyUsage(1))
    );

    "-- chain validation: ok, wildcard SAN, name mismatch, expired, not yet valid, unknown root, missing intermediate, forged signature, non-CA issuer, pathLen, keyUsage: all as expected".to_string()
}

pub fn bit_flips() -> String {
    let Pki {
        leaf_der, rc, ic, ..
    } = build_pki();
    let now = FixedClock(utc(2025, 6, 1));
    let roots = vec![rc.clone()];
    let (mut parse_fail, mut validate_fail) = (0, 0);
    for byte in 0..leaf_der.len() {
        for bit in 0..8 {
            let mut d = leaf_der.clone();
            d[byte] ^= 1 << bit;
            match parse_cert(&d) {
                Err(_) => parse_fail += 1,
                Ok(c) => {
                    let r = validate_chain(&[c, ic.clone()], &roots, "www.example.com", &now);
                    assert!(
                        r.is_err(),
                        "bit flip at byte {byte} bit {bit} went unnoticed"
                    );
                    validate_fail += 1;
                }
            }
        }
    }
    let line = format!(
        "-- all {} single-bit corruptions of the leaf certificate rejected ({parse_fail} by the DER/X.509 parser, {validate_fail} by name/validity/signature checks)",
        leaf_der.len() * 8
    );
    line
}
