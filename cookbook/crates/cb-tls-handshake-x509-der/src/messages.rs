//! Layer (c), part two: the handshake messages. Framing (type, 24-bit length, body), a bounds-checked reader, the
//! extensions this model needs, and a builder and a parser for ClientHello, ServerHello and Certificate.

#[derive(Debug)]
#[expect(
    dead_code,
    reason = "the fields are read through Debug: the report prints them"
)]
pub(crate) enum HsError {
    Parse(&'static str),
    Unexpected(u8),
    Cert(String),
    BadCertVerify,
    BadFinished(&'static str),
}

pub(crate) struct Rd<'a> {
    pub(crate) b: &'a [u8],
}
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], HsError> {
        if self.b.len() < n {
            return Err(HsError::Parse("truncated"));
        }
        let (h, t) = self.b.split_at(n);
        self.b = t;
        Ok(h)
    }
    fn u8(&mut self) -> Result<u8, HsError> {
        Ok(self.take(1)?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<usize, HsError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]) as usize)
    }
    fn u24(&mut self) -> Result<usize, HsError> {
        let b = self.take(3)?;
        Ok((b[0] as usize) << 16 | (b[1] as usize) << 8 | b[2] as usize)
    }
    fn vec8(&mut self) -> Result<&'a [u8], HsError> {
        let n = self.u8()? as usize;
        self.take(n)
    }
    pub(crate) fn vec16(&mut self) -> Result<&'a [u8], HsError> {
        let n = self.u16()?;
        self.take(n)
    }
    fn vec24(&mut self) -> Result<&'a [u8], HsError> {
        let n = self.u24()?;
        self.take(n)
    }
    pub(crate) fn done(&self) -> Result<(), HsError> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(HsError::Parse("trailing bytes"))
        }
    }
}

pub(crate) fn hs_msg(ty: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![
        ty,
        (body.len() >> 16) as u8,
        (body.len() >> 8) as u8,
        body.len() as u8,
    ];
    m.extend(body);
    m
}
pub(crate) fn parse_hs(msg: &[u8]) -> Result<(u8, &[u8]), HsError> {
    let mut r = Rd { b: msg };
    let ty = r.u8()?;
    let body = r.vec24()?;
    r.done()?;
    Ok((ty, body))
}
pub(crate) fn vec16(b: &[u8]) -> Vec<u8> {
    [&(b.len() as u16).to_be_bytes()[..], b].concat()
}
fn ext_item(ty: u16, data: &[u8]) -> Vec<u8> {
    [&ty.to_be_bytes()[..], &vec16(data)].concat()
}
fn parse_exts(b: &[u8]) -> Result<Vec<(usize, &[u8])>, HsError> {
    let mut r = Rd { b };
    let mut out = Vec::new();
    while !r.b.is_empty() {
        let t = r.u16()?;
        out.push((t, r.vec16()?));
    }
    Ok(out)
}
const EXT_SERVER_NAME: u16 = 0;
const EXT_GROUPS: u16 = 10;
const EXT_SIGALGS: u16 = 13;
const EXT_VERSIONS: u16 = 43;
const EXT_KEY_SHARE: u16 = 51;
const TLS_AES_128_GCM_SHA256: u16 = 0x1301;
const GROUP_X25519: u16 = 0x001d;

pub(crate) fn build_client_hello(
    random: &[u8; 32],
    sid: &[u8; 32],
    share: &[u8; 32],
    host: &str,
) -> Vec<u8> {
    let sni = vec16(&[&[0u8][..], &vec16(host.as_bytes())].concat());
    let exts = [
        ext_item(EXT_SERVER_NAME, &sni),
        ext_item(EXT_VERSIONS, &[2, 3, 4]),
        ext_item(EXT_GROUPS, &vec16(&GROUP_X25519.to_be_bytes())),
        ext_item(EXT_SIGALGS, &vec16(&0x0804u16.to_be_bytes())),
        ext_item(
            EXT_KEY_SHARE,
            &vec16(&[&GROUP_X25519.to_be_bytes()[..], &vec16(share)].concat()),
        ),
    ]
    .concat();
    let mut body = vec![3, 3];
    body.extend(random);
    body.push(32);
    body.extend(sid);
    body.extend(vec16(&TLS_AES_128_GCM_SHA256.to_be_bytes()));
    body.extend([1, 0]); // one compression method: null
    body.extend(vec16(&exts));
    hs_msg(1, &body)
}
pub(crate) fn parse_client_hello(msg: &[u8]) -> Result<(Vec<u8>, [u8; 32]), HsError> {
    let (ty, body) = parse_hs(msg)?;
    if ty != 1 {
        return Err(HsError::Unexpected(ty));
    }
    let mut r = Rd { b: body };
    if r.take(2)? != [3, 3] {
        return Err(HsError::Parse("legacy_version"));
    }
    r.take(32)?;
    let sid = r.vec8()?.to_vec();
    let suites = r.vec16()?;
    if !suites
        .chunks(2)
        .any(|c| c == TLS_AES_128_GCM_SHA256.to_be_bytes())
    {
        return Err(HsError::Parse("no common cipher suite"));
    }
    r.vec8()?;
    let exts = parse_exts(r.vec16()?)?;
    r.done()?;
    let ks = exts
        .iter()
        .find(|e| e.0 == EXT_KEY_SHARE as usize)
        .ok_or(HsError::Parse("no key_share"))?
        .1;
    let mut k = Rd { b: ks };
    let mut shares = Rd { b: k.vec16()? };
    if shares.u16()? != GROUP_X25519 as usize {
        return Err(HsError::Parse("unsupported group"));
    }
    let share: [u8; 32] = shares
        .vec16()?
        .try_into()
        .map_err(|_| HsError::Parse("share length"))?;
    Ok((sid, share))
}
pub(crate) fn build_server_hello(random: &[u8; 32], sid: &[u8], share: &[u8; 32]) -> Vec<u8> {
    let exts = [
        ext_item(EXT_VERSIONS, &[3, 4]),
        ext_item(
            EXT_KEY_SHARE,
            &[&GROUP_X25519.to_be_bytes()[..], &vec16(share)].concat(),
        ),
    ]
    .concat();
    let mut body = vec![3, 3];
    body.extend(random);
    body.push(sid.len() as u8);
    body.extend(sid);
    body.extend(TLS_AES_128_GCM_SHA256.to_be_bytes());
    body.push(0);
    body.extend(vec16(&exts));
    hs_msg(2, &body)
}
pub(crate) fn parse_server_hello(msg: &[u8]) -> Result<[u8; 32], HsError> {
    let (ty, body) = parse_hs(msg)?;
    if ty != 2 {
        return Err(HsError::Unexpected(ty));
    }
    let mut r = Rd { b: body };
    if r.take(2)? != [3, 3] {
        return Err(HsError::Parse("legacy_version"));
    }
    r.take(32)?;
    r.vec8()?;
    if r.u16()? != TLS_AES_128_GCM_SHA256 as usize || r.u8()? != 0 {
        return Err(HsError::Parse("cipher/compression"));
    }
    let exts = parse_exts(r.vec16()?)?;
    r.done()?;
    if exts
        .iter()
        .find(|e| e.0 == EXT_VERSIONS as usize)
        .map(|e| e.1)
        != Some(&[3, 4])
    {
        return Err(HsError::Parse("not TLS 1.3"));
    }
    let ks = exts
        .iter()
        .find(|e| e.0 == EXT_KEY_SHARE as usize)
        .ok_or(HsError::Parse("no key_share"))?
        .1;
    let mut k = Rd { b: ks };
    if k.u16()? != GROUP_X25519 as usize {
        return Err(HsError::Parse("group"));
    }
    let s: [u8; 32] = k
        .vec16()?
        .try_into()
        .map_err(|_| HsError::Parse("share length"))?;
    k.done()?;
    Ok(s)
}
pub(crate) fn build_certificate(chain: &[Vec<u8>]) -> Vec<u8> {
    let list: Vec<u8> = chain
        .iter()
        .flat_map(|c| {
            [
                &[(c.len() >> 16) as u8, (c.len() >> 8) as u8, c.len() as u8][..],
                c,
                &[0, 0],
            ]
            .concat()
        })
        .collect();
    let mut body = vec![0]; // certificate_request_context: empty in a server's message
    body.extend([
        (list.len() >> 16) as u8,
        (list.len() >> 8) as u8,
        list.len() as u8,
    ]);
    body.extend(list);
    hs_msg(11, &body)
}
pub(crate) fn parse_certificate(msg: &[u8]) -> Result<Vec<Vec<u8>>, HsError> {
    let (ty, body) = parse_hs(msg)?;
    if ty != 11 {
        return Err(HsError::Unexpected(ty));
    }
    let mut r = Rd { b: body };
    r.vec8()?;
    let mut list = Rd { b: r.vec24()? };
    r.done()?;
    let mut out = Vec::new();
    while !list.b.is_empty() {
        out.push(list.vec24()?.to_vec());
        list.vec16()?; // per-certificate extensions
    }
    Ok(out)
}
/// The bytes the server signs in CertificateVerify: 64 spaces, a context string, a zero byte, the transcript hash.
pub(crate) fn cert_verify_content(th: &[u8; 32]) -> Vec<u8> {
    [
        &[0x20u8; 64][..],
        b"TLS 1.3, server CertificateVerify",
        &[0],
        th,
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handshake_message_is_type_then_a_24_bit_length() {
        let m = hs_msg(20, &[1, 2, 3]);
        assert_eq!(m, [20, 0, 0, 3, 1, 2, 3]);
        let (ty, body) = parse_hs(&m).unwrap();
        assert_eq!((ty, body), (20, &[1u8, 2, 3][..]));
    }

    #[test]
    fn a_wrong_length_is_a_parse_error() {
        assert!(
            matches!(parse_hs(&[20, 0, 0, 4, 1, 2, 3]), Err(HsError::Parse(_))),
            "too short"
        );
        assert!(
            matches!(parse_hs(&[20, 0, 0, 2, 1, 2, 3]), Err(HsError::Parse(_))),
            "trailing byte"
        );
    }

    #[test]
    fn a_certificate_message_carries_the_whole_chain() {
        let chain = vec![vec![1, 2, 3], vec![4; 300]];
        assert_eq!(
            parse_certificate(&build_certificate(&chain)).unwrap(),
            chain
        );
    }
}
