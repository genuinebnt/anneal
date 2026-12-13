//! Layer (b), part one: X.509 certificates (RFC 5280). A certificate is SEQUENCE { tbsCertificate,
//! signatureAlgorithm, signatureValue }. `issue` assembles one with the DER encoder; `parse_cert` reads it back with
//! the extensions basicConstraints, keyUsage and subjectAltName. SIGNATURES ARE A TOY: HMAC-SHA256 under the issuer's
//! public bytes, which anyone can forge. It only shows WHERE verification sits.

use crate::crypto::hmac_sha256;
use crate::der::{Der, DerError, decode, encode, oid_str};
use crate::time::{der_time, time_to_unix};

const OID_CN: [u32; 4] = [2, 5, 4, 3];
const OID_O: [u32; 4] = [2, 5, 4, 10];
const OID_C: [u32; 4] = [2, 5, 4, 6];
const OID_RSA: [u32; 7] = [1, 2, 840, 113549, 1, 1, 1];
const OID_SHA256_RSA: [u32; 7] = [1, 2, 840, 113549, 1, 1, 11];
const OID_BASIC: [u32; 4] = [2, 5, 29, 19];
const OID_KU: [u32; 4] = [2, 5, 29, 15];
const OID_SAN: [u32; 4] = [2, 5, 29, 17];
pub(crate) const KU_DIGITAL_SIGNATURE: u16 = 1 << 0;
pub(crate) const KU_KEY_CERT_SIGN: u16 = 1 << 5;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Name(Vec<(Vec<u32>, String)>);
impl Name {
    pub(crate) fn new(cn: &str, o: &str) -> Name {
        Name(vec![
            (OID_C.to_vec(), "US".into()),
            (OID_O.to_vec(), o.into()),
            (OID_CN.to_vec(), cn.into()),
        ])
    }
    fn to_der(&self) -> Der {
        Der::Seq(
            self.0
                .iter()
                .map(|(oid, v)| {
                    let val = if oid == &OID_C {
                        Der::Printable(v.clone())
                    } else {
                        Der::Utf8(v.clone())
                    };
                    Der::Set(vec![Der::Seq(vec![Der::Oid(oid.clone()), val])])
                })
                .collect(),
        )
    }
    fn from_der(d: &Der) -> Result<Name, CertError> {
        let Der::Seq(rdns) = d else {
            return Err(CertError::Structure("name is not a SEQUENCE"));
        };
        let mut out = Vec::new();
        for rdn in rdns {
            let Der::Set(atvs) = rdn else {
                return Err(CertError::Structure("RDN is not a SET"));
            };
            for atv in atvs {
                match atv {
                    Der::Seq(p) => match p.as_slice() {
                        [Der::Oid(o), Der::Utf8(s) | Der::Printable(s) | Der::Ia5(s)] => {
                            out.push((o.clone(), s.clone()))
                        }
                        _ => return Err(CertError::Structure("attribute")),
                    },
                    _ => return Err(CertError::Structure("attribute")),
                }
            }
        }
        Ok(Name(out))
    }
    pub(crate) fn cn(&self) -> Option<&str> {
        self.0
            .iter()
            .find(|(o, _)| o == &OID_CN)
            .map(|x| x.1.as_str())
    }
    pub(crate) fn show(&self) -> String {
        self.0
            .iter()
            .map(|(o, v)| {
                format!(
                    "{}={v}",
                    match o.as_slice() {
                        [2, 5, 4, 3] => "CN",
                        [2, 5, 4, 10] => "O",
                        [2, 5, 4, 6] => "C",
                        _ => "?",
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum CertError {
    Der(DerError),
    Structure(&'static str),
    UnknownCriticalExtension(String),
}
impl From<DerError> for CertError {
    fn from(e: DerError) -> Self {
        CertError::Der(e)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Cert {
    #[expect(
        dead_code,
        reason = "the certificate as received; the checks only need its parts"
    )]
    der: Vec<u8>,
    pub(crate) tbs: Vec<u8>,
    pub(crate) version: i64,
    pub(crate) serial: Vec<u8>,
    pub(crate) issuer: Name,
    pub(crate) subject: Name,
    pub(crate) not_before: i64,
    pub(crate) not_after: i64,
    pub(crate) pubkey: Vec<u8>,
    pub(crate) ca: Option<(bool, Option<u32>)>, // basicConstraints (cA, pathLenConstraint)
    pub(crate) key_usage: Option<u16>,
    pub(crate) san_dns: Vec<String>,
    pub(crate) signature: Vec<u8>,
}

/// The toy signature scheme. REAL certificates use RSA/ECDSA over the same TBS bytes; the structure is identical.
pub(crate) fn toy_sign(issuer_pub: &[u8], tbs: &[u8]) -> Vec<u8> {
    hmac_sha256(issuer_pub, tbs).to_vec()
}

pub(crate) struct Ca {
    pub(crate) name: Name,
    pub(crate) pubkey: Vec<u8>,
}

pub(crate) struct Spec<'a> {
    pub(crate) subject: Name,
    pub(crate) subject_pub: Vec<u8>,
    pub(crate) serial: u64,
    pub(crate) not_before: i64,
    pub(crate) not_after: i64,
    pub(crate) ca: Option<(bool, Option<u32>)>,
    pub(crate) key_usage: Option<u16>,
    pub(crate) sans: &'a [&'a str],
}

fn ext(oid: &[u32], critical: bool, value: Der) -> Der {
    let mut v = vec![Der::Oid(oid.to_vec())];
    if critical {
        v.push(Der::Bool(true)); // DEFAULT FALSE: DER omits it when false
    }
    v.push(Der::Octets(encode(&value)));
    Der::Seq(v)
}

pub(crate) fn issue(spec: &Spec, issuer: &Ca) -> Vec<u8> {
    let alg = Der::Seq(vec![Der::Oid(OID_SHA256_RSA.to_vec()), Der::Null]);
    let mut exts = Vec::new();
    if let Some((ca, pl)) = spec.ca {
        let mut bc = Vec::new();
        if ca {
            bc.push(Der::Bool(true));
        }
        if let Some(p) = pl {
            bc.push(Der::uint(p as u64));
        }
        exts.push(ext(&OID_BASIC, true, Der::Seq(bc)));
    }
    if let Some(ku) = spec.key_usage {
        // bit 0 is the MOST significant bit of the first octet; DER drops trailing zero bits
        let b = ku.reverse_bits().to_be_bytes();
        let n = if b[1] != 0 { 2 } else { 1 };
        let last = b[n - 1];
        exts.push(ext(
            &OID_KU,
            true,
            Der::BitString {
                unused: last.trailing_zeros().min(7) as u8,
                bytes: b[..n].to_vec(),
            },
        ));
    }
    if !spec.sans.is_empty() {
        exts.push(ext(
            &OID_SAN,
            false,
            Der::Seq(
                spec.sans
                    .iter()
                    .map(|s| Der::CtxPrim(2, s.as_bytes().to_vec()))
                    .collect(),
            ),
        ));
    }
    let tbs = Der::Seq(vec![
        Der::Ctx(0, vec![Der::uint(2)]), // version v3
        Der::uint(spec.serial),
        alg.clone(),
        issuer.name.to_der(),
        Der::Seq(vec![der_time(spec.not_before), der_time(spec.not_after)]),
        spec.subject.to_der(),
        Der::Seq(vec![
            Der::Seq(vec![Der::Oid(OID_RSA.to_vec()), Der::Null]),
            Der::BitString {
                unused: 0,
                bytes: spec.subject_pub.clone(),
            },
        ]),
        Der::Ctx(3, vec![Der::Seq(exts)]),
    ]);
    let sig = toy_sign(&issuer.pubkey, &encode(&tbs));
    encode(&Der::Seq(vec![
        tbs,
        alg,
        Der::BitString {
            unused: 0,
            bytes: sig,
        },
    ]))
}

pub(crate) fn parse_cert(der: &[u8]) -> Result<Cert, CertError> {
    let root = decode(der)?;
    let Der::Seq(top) = &root else {
        return Err(CertError::Structure("certificate is not a SEQUENCE"));
    };
    let [
        tbs @ Der::Seq(t),
        outer_alg @ Der::Seq(_),
        Der::BitString {
            unused: 0,
            bytes: signature,
        },
    ] = top.as_slice()
    else {
        return Err(CertError::Structure("certificate layout"));
    };
    let mut it = t.iter().peekable();
    let version = match it.peek() {
        Some(Der::Ctx(0, v)) => match v.as_slice() {
            [Der::Int(i)] if i.len() == 1 => {
                it.next();
                i[0] as i64 + 1
            }
            _ => return Err(CertError::Structure("version")),
        },
        _ => 1,
    };
    let Some(Der::Int(serial)) = it.next() else {
        return Err(CertError::Structure("serial"));
    };
    let Some(inner_alg @ Der::Seq(_)) = it.next() else {
        return Err(CertError::Structure("signature algorithm"));
    };
    if inner_alg != outer_alg {
        return Err(CertError::Structure("signature algorithm fields differ"));
    }
    let issuer = Name::from_der(it.next().ok_or(CertError::Structure("issuer"))?)?;
    let (not_before, not_after) = match it.next() {
        Some(Der::Seq(v)) if v.len() == 2 => (
            time_to_unix(&v[0]).ok_or(CertError::Structure("notBefore"))?,
            time_to_unix(&v[1]).ok_or(CertError::Structure("notAfter"))?,
        ),
        _ => return Err(CertError::Structure("validity")),
    };
    let subject = Name::from_der(it.next().ok_or(CertError::Structure("subject"))?)?;
    let pubkey = match it.next() {
        Some(Der::Seq(v)) => match v.as_slice() {
            [Der::Seq(_), Der::BitString { bytes, .. }] => bytes.clone(),
            _ => return Err(CertError::Structure("spki")),
        },
        _ => return Err(CertError::Structure("spki")),
    };
    let (mut ca, mut key_usage, mut san_dns) = (None, None, Vec::new());
    for rest in it {
        let Der::Ctx(3, v) = rest else { continue }; // [1],[2] unique IDs ignored
        let [Der::Seq(exts)] = v.as_slice() else {
            return Err(CertError::Structure("extensions"));
        };
        for e in exts {
            let Der::Seq(f) = e else {
                return Err(CertError::Structure("extension"));
            };
            let (oid, critical, val) = match f.as_slice() {
                [Der::Oid(o), Der::Octets(v)] => (o, false, v),
                [Der::Oid(o), Der::Bool(c), Der::Octets(v)] => (o, *c, v),
                _ => return Err(CertError::Structure("extension layout")),
            };
            match oid.as_slice() {
                [2, 5, 29, 19] => {
                    let Der::Seq(items) = decode(val)? else {
                        return Err(CertError::Structure("basicConstraints"));
                    };
                    let is_ca = matches!(items.first(), Some(Der::Bool(true)));
                    let pl = items.iter().find_map(|i| {
                        if let Der::Int(v) = i {
                            Some(v.iter().fold(0u32, |a, &b| a.wrapping_shl(8) | b as u32))
                        } else {
                            None
                        }
                    });
                    ca = Some((is_ca, pl));
                }
                [2, 5, 29, 15] => {
                    let Der::BitString { bytes, .. } = decode(val)? else {
                        return Err(CertError::Structure("keyUsage"));
                    };
                    let mut bits = 0u16;
                    for i in 0..9 {
                        if bytes.get(i / 8).is_some_and(|b| b & (0x80 >> (i % 8)) != 0) {
                            bits |= 1 << i;
                        }
                    }
                    key_usage = Some(bits);
                }
                [2, 5, 29, 17] => {
                    let Der::Seq(names) = decode(val)? else {
                        return Err(CertError::Structure("subjectAltName"));
                    };
                    for n in names {
                        if let Der::CtxPrim(2, b) = n {
                            san_dns.push(
                                String::from_utf8(b)
                                    .map_err(|_| CertError::Structure("SAN not UTF-8"))?,
                            );
                        }
                    }
                }
                other if critical => {
                    return Err(CertError::UnknownCriticalExtension(oid_str(other)));
                }
                _ => {}
            }
        }
    }
    Ok(Cert {
        der: der.to_vec(),
        tbs: encode(tbs),
        version,
        serial: serial.clone(),
        issuer,
        subject,
        not_before,
        not_after,
        pubkey,
        ca,
        key_usage,
        san_dns,
        signature: signature.clone(),
    })
}
