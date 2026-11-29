//! Checks of layer (c): the key schedule against the RFC 8448 trace, then full handshakes: success, failures inside
//! the handshake, an imposter server, one-bit tampering of every message, and the Finished MAC.

use crate::Rng;
use crate::chain::FixedClock;
use crate::corpus::{Pki, build_pki, key};
use crate::crypto::{hex, hkdf_expand, hkdf_extract, sha256, unhex};
use crate::handshake::{ServerCfg, handshake};
use crate::key_schedule::{derive_secret, expand_label, finished_mac};
use crate::messages::HsError;
use crate::time::utc;

pub fn key_schedule() -> String {
    // RFC 8448 section 3 ("Simple 1-RTT Handshake"): early secret with no PSK and the "derived" secret from it.
    let early = hkdf_extract(&[0u8; 32], &[0u8; 32]);
    assert_eq!(
        hex(&early),
        "33ad0a1c607ec03b09e6cd9893680ce210adf300aa1f2660e1b22e10f170f92a",
        "RFC 8448 early secret"
    );
    let derived = derive_secret(&early, "derived", &sha256(b""));
    assert_eq!(
        hex(&derived),
        "6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba",
        "RFC 8448 derived secret"
    );
    // ... and with the trace's (EC)DHE shared secret the handshake secret must come out as published
    let shared = unhex("8bd4054fb55b9d63fdfbacf9f04b9f0d35e6d63f537563efd46272900f89492d");
    assert_eq!(
        hex(&hkdf_extract(&derived, &shared)),
        "1dc826e93606aa6fdc0aadc12f741b01046aa6b99f691ed221a9f0ca043fbeac",
        "RFC 8448 handshake secret"
    );
    let line =
        "-- key schedule: early/derived/handshake secrets match the RFC 8448 trace byte for byte"
            .to_string();
    // HKDF-Expand-Label layout: 00 20 | 0d "tls13 derived" | 20 <hash>
    let mut info = vec![0, 32, 13];
    info.extend(b"tls13 derived");
    info.push(32);
    info.extend(sha256(b""));
    assert_eq!(
        expand_label(&early, "derived", &sha256(b""), 32),
        hkdf_expand(&early, &info, 32)
    );
    line
}

pub fn handshakes() -> Vec<String> {
    let mut lines = Vec::new();
    let Pki {
        inter_der,
        leaf_der,
        leaf_pub,
        rc,
        ..
    } = build_pki();
    let now = FixedClock(utc(2025, 6, 1));
    let roots = vec![rc.clone()];
    let cfg = ServerCfg {
        chain_der: vec![leaf_der.clone(), inter_der.clone()],
        leaf_pub: leaf_pub.clone(),
    };
    let (ck, sk) =
        handshake(42, None, &cfg, &roots, "www.example.com", &now).expect("handshake succeeds");
    assert_eq!(
        (&ck.c_ap, &ck.s_ap, &ck.c_hs, &ck.s_hs),
        (&sk.c_ap, &sk.s_ap, &sk.c_hs, &sk.s_hs),
        "both sides derive identical secrets"
    );
    assert_eq!(
        (&ck.c_key, &ck.c_iv, &ck.s_key, &ck.s_iv),
        (&sk.c_key, &sk.c_iv, &sk.s_key, &sk.s_iv)
    );
    assert_ne!(ck.c_ap, ck.s_ap);
    assert_ne!(ck.c_key, ck.s_key, "directions use different keys");
    lines.push("-- TLS 1.3 handshake (ClientHello, ServerHello, EncryptedExtensions, Certificate, CertificateVerify, Finished x2):".to_string());
    lines.push(format!(
        "   client_application_traffic_secret_0 = {}",
        hex(&ck.c_ap)
    ));
    lines.push(format!(
        "   server write key {} iv {} (AES-128-GCM sizes: 16 + 12 bytes)",
        hex(&ck.s_key),
        hex(&ck.s_iv)
    ));
    let (ck2, _) = handshake(44, None, &cfg, &roots, "www.example.com", &now).unwrap();
    assert_ne!(
        ck.c_ap, ck2.c_ap,
        "fresh randoms and DH shares give fresh keys per connection"
    );
    // wrong server name / expired certificate / unknown root fail INSIDE the handshake
    for (what, r) in [
        (
            "wrong host name",
            handshake(1, None, &cfg, &roots, "mail.example.net", &now),
        ),
        (
            "expired certificate",
            handshake(
                1,
                None,
                &cfg,
                &roots,
                "www.example.com",
                &FixedClock(utc(2027, 1, 1)),
            ),
        ),
        (
            "untrusted root",
            handshake(1, None, &cfg, &[], "www.example.com", &now),
        ),
    ] {
        match r {
            Err(HsError::Cert(why)) => lines.push(format!("   {what}: handshake aborted ({why})")),
            _ => panic!("{what} must abort the handshake"),
        }
    }
    // a server that does not hold the leaf private key cannot produce a valid CertificateVerify
    let imposter = ServerCfg {
        chain_der: cfg.chain_der.clone(),
        leaf_pub: key("not-the-leaf-key"),
    };
    assert!(matches!(
        handshake(5, None, &imposter, &roots, "www.example.com", &now),
        Err(HsError::BadCertVerify)
    ));
    lines.push(
        "   a server replaying the real certificate chain without the key fails CertificateVerify"
            .to_string(),
    );

    // transcript binding: flip ONE bit in ANY handshake message and the handshake must fail
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    let mut rng = Rng(0x7157_0000_0001);
    let sizes = [
        200usize,
        90,
        4 + 2,
        4 + 3 + 1 + 3 + 3 + leaf_der.len() + inter_der.len(),
        4 + 2 + 2 + 32,
        4 + 32,
    ];
    let mut flips = 0;
    for (msg, &size) in sizes.iter().enumerate() {
        for _ in 0..120 {
            let (byte, bit) = (rng.below(size.max(1) * 4), rng.below(8) as u8);
            match handshake(
                7 + flips as u64,
                Some((msg, byte, bit)),
                &cfg,
                &roots,
                "www.example.com",
                &now,
            ) {
                Ok(_) => {
                    panic!("a bit flip in message {msg} (byte {byte}, bit {bit}) was not detected")
                }
                Err(e) => {
                    let s = format!("{e:?}");
                    *kinds
                        .entry(s.split(['(', ' ']).next().unwrap().to_string())
                        .or_default() += 1;
                }
            }
            flips += 1;
        }
    }
    lines.push(format!(
        "   {flips} one-bit tamperings (client hello, server hello, EE, Certificate, CertificateVerify, Finished) all failed the handshake: {kinds:?}"
    ));
    // the Finished MAC itself: same keys, one bit different transcript
    let th = sha256(b"transcript");
    let base = [9u8; 32];
    let mac = finished_mac(&base, &th);
    for bit in 0..256 {
        let mut t = th;
        t[bit / 8] ^= 1 << (bit % 8);
        assert_ne!(finished_mac(&base, &t), mac);
    }
    lines.push("   Finished = HMAC(finished_key, transcript hash): all 256 single-bit changes of the hash change the MAC".to_string());
    lines
}
