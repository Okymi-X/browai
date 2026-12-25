//! Passkeys as the standard for them has it (WebAuthn, level 3): a key for one site, made
//! and used here. The secret half never leaves the browser process and the keyring.

use super::random;
use crate::engine::web;
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// ECDSA on P-256 with SHA-256, which every site has to take.
const ALGORITHM: i64 = -7;
const PRESENT: u8 = 0x01;
const VERIFIED: u8 = 0x04;
const HAS_KEY: u8 = 0x40;
/// A public key of this kind up to its point, as certificates write it.
const KEY_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];
const LONGEST_NAME: usize = 64;

/// What is known of a passkey without its secret. Ids are written in base64url.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passkey {
    pub site: String,
    pub id: String,
    pub user: String,
    pub name: String,
}

/// Whether the site wants to know that it is the person, and not just somebody.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verify {
    Required,
    Discouraged,
    #[default]
    #[serde(other)]
    Preferred,
}

/// What a page asks for. All of it is the page's word, so it is checked.
#[derive(Debug, Clone, Deserialize)]
pub struct Wish {
    /// Tells the requests of a page apart.
    pub turn: u64,
    pub challenge: String,
    pub site: Option<String>,
    #[serde(default)]
    pub verify: Verify,
    /// Set when a new key is wanted.
    pub make: Option<Making>,
    /// Keys that would do; none means any.
    #[serde(default)]
    pub allow: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Making {
    pub user: String,
    pub name: String,
    #[serde(default)]
    pub algorithms: Vec<i64>,
    /// Keys the person has already.
    #[serde(default)]
    pub exclude: Vec<String>,
}

impl Making {
    pub fn takes_our_kind(&self) -> bool {
        self.algorithms.is_empty() || self.algorithms.contains(&ALGORITHM)
    }

    /// The name as it is shown and kept.
    pub fn plain_name(&self) -> String {
        let words: Vec<_> = self.name.split_whitespace().collect();
        let name = words.join(" ").replace(char::is_control, "");
        if name.is_empty() {
            "you".to_owned()
        } else {
            name.chars().take(LONGEST_NAME).collect()
        }
    }
}

/// The site a key is for: the host itself, or a domain above it that belongs to somebody.
pub fn site_of(host: &str, wanted: Option<&str>) -> Result<String> {
    let host = host.to_lowercase();
    if host
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .is_ok()
    {
        bail!("passkeys need a site with a name");
    }
    let wanted = wanted.map_or_else(|| host.clone(), str::to_lowercase);
    let is_above = host
        .strip_suffix(&wanted)
        .is_some_and(|rest| rest.ends_with('.'));
    if wanted == host || (is_above && !web::is_public_suffix(&wanted)) {
        Ok(wanted)
    } else {
        bail!("{host} may not use passkeys of {wanted}")
    }
}

/// What the site is told that was signed: for which question, and where it was asked.
fn client_data(kind: &str, challenge: &str, origin: &str) -> String {
    // The order of the fields is part of the standard.
    format!(
        r#"{{"type":"{kind}","challenge":{},"origin":{},"crossOrigin":false}}"#,
        json!(challenge),
        json!(origin)
    )
}

/// The part that the key itself vouches for.
fn authenticator_data(site: &str, flags: u8) -> Vec<u8> {
    let mut data = Sha256::digest(site.as_bytes()).to_vec();
    data.push(flags);
    // No counter: keys that count would seem copied when a backup is restored.
    data.extend([0; 4]);
    data
}

fn flags(is_verified: bool) -> u8 {
    PRESENT | if is_verified { VERIFIED } else { 0 }
}

/// A new key: what is known of it, its secret, and what the site gets.
pub fn make(
    wish: &Wish,
    making: &Making,
    site: &str,
    origin: &str,
    is_verified: bool,
) -> Result<(Passkey, String, Value)> {
    let secret = loop {
        // Nearly every number is a key; the others are drawn again.
        if let Ok(key) = SigningKey::from_slice(&random::<32>()?) {
            break key;
        }
    };
    let id = random::<16>()?;
    let point = secret.verifying_key().to_sec1_point(false);
    let point = point.as_bytes();
    let (x, y) = (&point[1..33], &point[33..65]);

    let mut data = authenticator_data(site, flags(is_verified) | HAS_KEY);
    data.extend([0; 16]);
    data.extend([0, id.len() as u8]);
    data.extend(id);
    // {1: 2, 3: -7, -1: 1, -2: x, -3: y} in CBOR.
    data.extend([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]);
    data.extend(x);
    data.extend([0x22, 0x58, 0x20]);
    data.extend(y);

    // {"fmt": "none", "attStmt": {}, "authData": data} in CBOR.
    let mut attestation = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
    attestation.push(u8::try_from(data.len()).context("the key is too long")?);
    attestation.extend(&data);

    let key = Passkey {
        site: site.to_owned(),
        id: BASE64.encode(id),
        user: making.user.clone(),
        name: making.plain_name(),
    };
    let answer = json!({
        "id": key.id,
        "clientData": BASE64.encode(client_data("webauthn.create", &wish.challenge, origin)),
        "data": BASE64.encode(&data),
        "attestation": BASE64.encode(attestation),
        "publicKey": BASE64.encode([&KEY_HEAD[..], point].concat()),
    });
    Ok((key, BASE64.encode(secret.to_bytes()), answer))
}

/// Signs what the site asked, to show that the key is here.
pub fn sign(
    wish: &Wish,
    key: &Passkey,
    secret: &str,
    origin: &str,
    is_verified: bool,
) -> Result<Value> {
    let broken = "the passkey in the keyring cannot be read";
    let secret = BASE64.decode(secret).context(broken)?;
    let secret = SigningKey::from_slice(&secret).ok().context(broken)?;
    let client_data = client_data("webauthn.get", &wish.challenge, origin);
    let data = authenticator_data(&key.site, flags(is_verified));
    let signed = [&data[..], &Sha256::digest(client_data.as_bytes())].concat();
    let signature: Signature = secret.sign(&signed);
    Ok(json!({
        "id": key.id,
        "clientData": BASE64.encode(client_data),
        "data": BASE64.encode(data),
        "signature": BASE64.encode(signature.to_der()),
        "user": key.user,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier;

    fn bytes(answer: &Value, field: &str) -> Vec<u8> {
        BASE64.decode(answer[field].as_str().unwrap()).unwrap()
    }

    #[test]
    fn a_key_signs_for_its_site() {
        let wish: Wish = serde_json::from_value(json!({"turn": 1, "challenge": "abc",
            "make": {"user": "dTE", "name": " Ann\n Lee ", "algorithms": [-257, -7]}}))
        .unwrap();
        assert_eq!(wish.verify, Verify::Preferred);
        let making = wish.make.as_ref().unwrap();
        assert!(making.takes_our_kind());
        let origin = "https://login.shop.example";
        let (key, secret, made) = make(&wish, making, "shop.example", origin, true).unwrap();
        assert_eq!((key.name.as_str(), key.user.as_str()), ("Ann Lee", "dTE"));
        let data = bytes(&made, "data");
        assert_eq!(data[..32], Sha256::digest(b"shop.example")[..]);
        assert_eq!(data[32], PRESENT | VERIFIED | HAS_KEY);
        assert_eq!(data.len(), 37 + 16 + 2 + 16 + 77);
        assert!(bytes(&made, "attestation").ends_with(&data));

        let used = sign(&wish, &key, &secret, origin, false).unwrap();
        let (data, client) = (bytes(&used, "data"), bytes(&used, "clientData"));
        assert_eq!(data[32], PRESENT);
        let told: Value = serde_json::from_slice(&client).unwrap();
        assert_eq!(told["origin"], origin);
        assert_eq!(told["type"], "webauthn.get");
        let public = bytes(&made, "publicKey");
        let public = VerifyingKey::from_sec1_bytes(&public[KEY_HEAD.len()..]).unwrap();
        let signature = Signature::from_der(&bytes(&used, "signature")).unwrap();
        let signed = [&data[..], &Sha256::digest(&client)].concat();
        public.verify(&signed, &signature).unwrap();
        assert!(public.verify(b"something else", &signature).is_err());
    }

    #[test]
    fn a_page_gets_keys_of_its_own_site_only() {
        let site = |host, wanted| site_of(host, wanted).ok();
        assert_eq!(site("shop.example.com", None).unwrap(), "shop.example.com");
        let above = Some("example.com");
        assert_eq!(site("shop.example.com", above).unwrap(), "example.com");
        for (host, wanted) in [
            ("shop.example.com", "com"),
            ("shop.example.co.uk", "co.uk"),
            ("ann.github.io", "github.io"),
            ("badexample.com", "example.com"),
            ("example.com", "shop.example.com"),
            ("example.com", "other.com"),
            ("example.com", ""),
            ("127.0.0.1", "127.0.0.1"),
            ("127.0.0.1", "0.0.1"),
        ] {
            assert!(site(host, Some(wanted)).is_none(), "{host} {wanted}");
        }
    }
}
