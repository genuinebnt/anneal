//! The PKI every check starts from, built by hand: a root, an intermediate with pathLen 0, and a leaf for
//! www.example.com and *.example.org. Each check builds its own copy, which is cheap and deterministic.

use crate::crypto::sha256;
use crate::time::utc;
use crate::x509::{
    Ca, Cert, KU_DIGITAL_SIGNATURE, KU_KEY_CERT_SIGN, Name, Spec, issue, parse_cert,
};

/// The "public key" bytes of the toy signature scheme for `label`.
pub(crate) fn key(label: &str) -> Vec<u8> {
    sha256(label.as_bytes()).to_vec()
}

/// The root and intermediate CAs, the three certificates as DER, and the same three parsed back.
pub(crate) struct Pki {
    pub(crate) root: Ca,
    pub(crate) inter: Ca,
    pub(crate) root_der: Vec<u8>,
    pub(crate) inter_der: Vec<u8>,
    pub(crate) leaf_der: Vec<u8>,
    pub(crate) leaf_pub: Vec<u8>,
    pub(crate) rc: Cert,
    pub(crate) ic: Cert,
    pub(crate) lc: Cert,
}

/// root -> intermediate (pathLen 0) -> leaf, valid from 2025-01-01 to 2026-01-01.
pub(crate) fn build_pki() -> Pki {
    let root = Ca {
        name: Name::new("Example Root CA", "Example Trust"),
        pubkey: key("root"),
    };
    let inter = Ca {
        name: Name::new("Example Intermediate CA", "Example Trust"),
        pubkey: key("inter"),
    };
    let root_der = issue(
        &Spec {
            subject: root.name.clone(),
            subject_pub: root.pubkey.clone(),
            serial: 1,
            not_before: utc(2020, 1, 1),
            not_after: utc(2040, 1, 1),
            ca: Some((true, None)),
            key_usage: Some(KU_KEY_CERT_SIGN),
            sans: &[],
        },
        &root,
    );
    let inter_der = issue(
        &Spec {
            subject: inter.name.clone(),
            subject_pub: inter.pubkey.clone(),
            serial: 0x1234_5678_9abc,
            not_before: utc(2022, 1, 1),
            not_after: utc(2035, 1, 1),
            ca: Some((true, Some(0))),
            key_usage: Some(KU_KEY_CERT_SIGN),
            sans: &[],
        },
        &root,
    );
    let leaf_pub = key("leaf");
    let leaf_der = issue(
        &Spec {
            subject: Name::new("www.example.com", "Example Inc"),
            subject_pub: leaf_pub.clone(),
            serial: 0xdead_beef_cafe,
            not_before: utc(2025, 1, 1),
            not_after: utc(2026, 1, 1),
            ca: Some((false, None)),
            key_usage: Some(KU_DIGITAL_SIGNATURE),
            sans: &["www.example.com", "*.example.org"],
        },
        &inter,
    );
    let (rc, ic, lc) = (
        parse_cert(&root_der).unwrap(),
        parse_cert(&inter_der).unwrap(),
        parse_cert(&leaf_der).unwrap(),
    );
    Pki {
        root,
        inter,
        root_der,
        inter_der,
        leaf_der,
        leaf_pub,
        rc,
        ic,
        lc,
    }
}
