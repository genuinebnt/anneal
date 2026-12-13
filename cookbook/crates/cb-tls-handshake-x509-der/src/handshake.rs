//! Layer (c), part three: a full handshake between an in-process client and server. ClientHello -> ServerHello ->
//! {EncryptedExtensions, Certificate, CertificateVerify, Finished} -> client Finished. The client validates the chain
//! inside the handshake, and a man in the middle can flip a bit in any message on its way. Record protection (AEAD) is
//! not modelled.

use crate::Rng;
use crate::chain::{Clock, validate_chain};
use crate::key_schedule::{
    Keys, P, Transcript, ap_secrets, expand_label, finished_mac, hs_secrets, powmod, share_bytes,
    share_value,
};
use crate::messages::{
    HsError, Rd, build_certificate, build_client_hello, build_server_hello, cert_verify_content,
    hs_msg, parse_certificate, parse_client_hello, parse_hs, parse_server_hello, vec16,
};
use crate::x509::{Cert, parse_cert, toy_sign};

pub(crate) struct ServerCfg {
    pub(crate) chain_der: Vec<Vec<u8>>,
    pub(crate) leaf_pub: Vec<u8>,
}

/// Run a full handshake between an in-process client and server. `tamper` flips one bit of the message with
/// that index as it is "delivered" (0 ClientHello, 1 ServerHello, 2 EncryptedExtensions, 3 Certificate,
/// 4 CertificateVerify, 5 server Finished): a man in the middle.
pub(crate) fn handshake(
    seed: u64,
    tamper: Option<(usize, usize, u8)>,
    cfg: &ServerCfg,
    roots: &[Cert],
    host: &str,
    clock: &dyn Clock,
) -> Result<(Keys, Keys), HsError> {
    let mut rng = Rng(seed | 1);
    let deliver = |i: usize, m: &[u8]| -> Vec<u8> {
        let mut m = m.to_vec();
        if let Some((ti, byte, bit)) = tamper
            && ti == i
        {
            let n = m.len();
            m[byte % n] ^= 1 << (bit % 8);
        }
        m
    };
    // ---- client: ClientHello
    let c_priv = rng.next() % (P - 2) + 1;
    let c_share = share_bytes(powmod(3, c_priv));
    let (c_random, sid): ([u8; 32], [u8; 32]) = (
        rng.bytes(32).try_into().unwrap(),
        rng.bytes(32).try_into().unwrap(),
    );
    let ch = build_client_hello(&c_random, &sid, &c_share, host);
    // ---- server: processes ClientHello, answers with ServerHello + the encrypted flight
    let ch_at_server = deliver(0, &ch);
    let (sid_s, peer_share) = parse_client_hello(&ch_at_server)?;
    let s_priv = rng.next() % (P - 2) + 1;
    let s_share = share_bytes(powmod(3, s_priv));
    let s_random: [u8; 32] = rng.bytes(32).try_into().unwrap();
    let sh = build_server_hello(&s_random, &sid_s, &s_share);
    let mut ts_s = Transcript::new();
    ts_s.add(&ch_at_server);
    ts_s.add(&sh);
    let shared_s = share_bytes(powmod(share_value(&peer_share), s_priv));
    let (hs_s, c_hs_s, s_hs_s) = hs_secrets(&shared_s, &ts_s.hash());
    let ee = hs_msg(8, &[0, 0]);
    let cert = build_certificate(&cfg.chain_der);
    ts_s.add(&ee);
    ts_s.add(&cert);
    let sig = toy_sign(&cfg.leaf_pub, &cert_verify_content(&ts_s.hash()));
    let cv = hs_msg(15, &[&0x0804u16.to_be_bytes()[..], &vec16(&sig)].concat());
    ts_s.add(&cv);
    let sfin = hs_msg(20, &finished_mac(&s_hs_s, &ts_s.hash()));
    ts_s.add(&sfin);
    let th_sfin_s = ts_s.hash();
    let (_, c_ap_s, s_ap_s) = ap_secrets(&hs_s, &th_sfin_s);
    // ---- client: processes the server flight
    let flight = [sh, ee, cert, cv, sfin];
    let got: Vec<Vec<u8>> = flight
        .iter()
        .enumerate()
        .map(|(i, m)| deliver(i + 1, m))
        .collect();
    let mut ts_c = Transcript::new();
    ts_c.add(&ch);
    let s_share_c = parse_server_hello(&got[0])?;
    ts_c.add(&got[0]);
    let shared_c = share_bytes(powmod(share_value(&s_share_c), c_priv));
    let (hs_c, c_hs_c, s_hs_c) = hs_secrets(&shared_c, &ts_c.hash());
    let (ty, _) = parse_hs(&got[1])?;
    if ty != 8 {
        return Err(HsError::Unexpected(ty));
    }
    ts_c.add(&got[1]);
    let chain_der = parse_certificate(&got[2])?;
    let chain: Vec<Cert> = chain_der
        .iter()
        .map(|d| parse_cert(d).map_err(|e| HsError::Cert(format!("{e:?}"))))
        .collect::<Result<_, _>>()?;
    validate_chain(&chain, roots, host, clock).map_err(|e| HsError::Cert(format!("{e:?}")))?;
    ts_c.add(&got[2]);
    let (ty, body) = parse_hs(&got[3])?;
    if ty != 15 {
        return Err(HsError::Unexpected(ty));
    }
    let mut r = Rd { b: body };
    if r.u16()? != 0x0804 {
        return Err(HsError::Parse("signature scheme"));
    }
    let sig = r.vec16()?;
    r.done()?;
    if toy_sign(&chain[0].pubkey, &cert_verify_content(&ts_c.hash())) != sig {
        return Err(HsError::BadCertVerify);
    }
    ts_c.add(&got[3]);
    let (ty, body) = parse_hs(&got[4])?;
    if ty != 20 {
        return Err(HsError::Unexpected(ty));
    }
    if body != finished_mac(&s_hs_c, &ts_c.hash()) {
        return Err(HsError::BadFinished(
            "server Finished does not match the client's transcript",
        ));
    }
    ts_c.add(&got[4]);
    let th_sfin_c = ts_c.hash();
    let (_, c_ap_c, s_ap_c) = ap_secrets(&hs_c, &th_sfin_c);
    // client Finished (sent under the client handshake traffic key); the server checks it against ITS transcript
    let cfin = finished_mac(&c_hs_c, &th_sfin_c);
    if cfin != finished_mac(&c_hs_s, &th_sfin_s) {
        return Err(HsError::BadFinished(
            "client Finished does not match the server's transcript",
        ));
    }
    let keys = |c_hs, s_hs, c_ap: [u8; 32], s_ap: [u8; 32]| Keys {
        c_hs,
        s_hs,
        c_key: expand_label(&c_ap, "key", b"", 16),
        c_iv: expand_label(&c_ap, "iv", b"", 12),
        s_key: expand_label(&s_ap, "key", b"", 16),
        s_iv: expand_label(&s_ap, "iv", b"", 12),
        c_ap,
        s_ap,
    };
    Ok((
        keys(c_hs_c, s_hs_c, c_ap_c, s_ap_c),
        keys(c_hs_s, s_hs_s, c_ap_s, s_ap_s),
    ))
}
