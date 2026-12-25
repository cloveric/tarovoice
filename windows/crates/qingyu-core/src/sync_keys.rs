//! The encryption that every device of one owner uses. The server gets no key, no code and no text.

use std::fmt;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;
use x25519_dalek::{PublicKey, StaticSecret};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum SyncError {
    #[error("not a code")]
    NotACode,
    /// Made with another key, for something else, or by a newer version.
    #[error("unknown format")]
    UnknownFormat,
    /// Something between the two devices is not what it says it is.
    #[error("not the device")]
    NotTheDevice,
}

const LABEL: &str = "tarovoice/v1/";
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn derive<const N: usize>(key: &[u8], purpose: &str, salt: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    Hkdf::<Sha256>::new(Some(salt), key)
        .expand(format!("{LABEL}{purpose}").as_bytes(), &mut out)
        .expect("a key is short enough for HKDF");
    out
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("the system has random numbers");
    out
}

fn mac(key: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key");
    for part in parts {
        mac.update(part);
    }
    mac
}

/// Version, nonce, text, tag.
fn seal(text: &[u8], key: &[u8; 32], about: &str) -> Vec<u8> {
    let nonce: [u8; 12] = random();
    let aad = format!("{LABEL}{about}");
    let sealed = ChaCha20Poly1305::new(key.into())
        .encrypt(&nonce.into(), Payload { msg: text, aad: aad.as_bytes() })
        .expect("a record is short enough for ChaCha20");
    [&[1], &nonce[..], &sealed].concat()
}

fn open(sealed: &[u8], key: &[u8; 32], about: &str) -> Result<Vec<u8>, SyncError> {
    let Some((nonce, text)) = sealed.strip_prefix(&[1]).and_then(|rest| rest.split_first_chunk::<12>()) else {
        return Err(SyncError::UnknownFormat);
    };
    let aad = format!("{LABEL}{about}");
    ChaCha20Poly1305::new(key.into())
        .decrypt(nonce.into(), Payload { msg: text, aad: aad.as_bytes() })
        .map_err(|_| SyncError::UnknownFormat)
}

fn new_code(length: usize) -> String {
    let mut code = String::new();
    for at in 0..length {
        if at > 0 && at % 4 == 0 {
            code.push('-');
        }
        code.push(LETTERS[usize::from(random::<1>()[0] & 31)].into());
    }
    code
}

/// Letters that look like digits count as those.
fn read_code(typed: &str) -> Result<Vec<u8>, SyncError> {
    let clean: String = typed
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            _ => c,
        })
        .collect();
    if clean.is_empty() || !clean.bytes().all(|b| LETTERS.contains(&b)) {
        return Err(SyncError::NotACode);
    }
    Ok(clean.into_bytes())
}

pub fn to_base64_url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn from_base64_url(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncCollection {
    Clipboard,
    Lexicon,
    Memory,
}

impl SyncCollection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clipboard => "clipboard",
            Self::Lexicon => "lexicon",
            Self::Memory => "memory",
        }
    }
}

/// Encrypts everything that is synchronized. Only the owner's devices have it.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountKey {
    bytes: [u8; 32],
    id: String,
}

impl fmt::Debug for AccountKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountKey({})", self.id)
    }
}

impl AccountKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SyncError> {
        let bytes: [u8; 32] = bytes.try_into().map_err(|_| SyncError::UnknownFormat)?;
        Ok(Self { bytes, id: to_base64_url(&derive::<16>(&bytes, "key-id", &[])) })
    }

    pub fn generate() -> Self {
        Self::from_bytes(&random::<32>()).expect("32 bytes")
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The owner writes it down: 28 characters, 140 bits.
    pub fn new_recovery_code() -> String {
        new_code(28)
    }

    pub fn wrapped(&self, recovery_code: &str) -> Result<Vec<u8>, SyncError> {
        Ok(seal(&self.bytes, &derive(&read_code(recovery_code)?, "recovery", &[]), "recovery"))
    }

    pub fn unwrapped(wrapped: &[u8], recovery_code: &str) -> Result<Self, SyncError> {
        Self::from_bytes(&open(wrapped, &derive(&read_code(recovery_code)?, "recovery", &[]), "recovery")?)
    }

    /// The same word has the same number on every device. Without the key nobody can tell which word it is.
    pub fn record_id(&self, collection: SyncCollection, name: &[&str]) -> String {
        let name = [&[collection.as_str()], name].concat().join("\0");
        let mark = mac(&derive::<32>(&self.bytes, "record-id", &[]), &[name.as_bytes()]).finalize().into_bytes();
        to_base64_url(&mark[..16])
    }

    fn records(&self, collection: SyncCollection) -> [u8; 32] {
        derive(&self.bytes, &format!("records/{}", collection.as_str()), &[])
    }

    /// The length is rounded up to 64, so that it does not give a password away.
    pub fn encrypt(&self, text: &[u8], collection: SyncCollection, id: &str) -> Vec<u8> {
        let mut padded = [text, &[0x80]].concat();
        padded.resize(padded.len().next_multiple_of(64), 0);
        seal(&padded, &self.records(collection), &format!("record/{}/{id}", collection.as_str()))
    }

    pub fn decrypt(&self, blob: &[u8], collection: SyncCollection, id: &str) -> Result<Vec<u8>, SyncError> {
        let mut padded = open(blob, &self.records(collection), &format!("record/{}/{id}", collection.as_str()))?;
        let end = padded.iter().rposition(|b| *b == 0x80).ok_or(SyncError::UnknownFormat)?;
        padded.truncate(end);
        Ok(padded)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncPlatform {
    Ios,
    Android,
    Macos,
    Windows,
}

impl SyncPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDevice {
    pub name: String,
    pub platform: SyncPlatform,
}

impl SyncDevice {
    pub fn new(name: &str, platform: SyncPlatform) -> Self {
        // The server takes 60 characters, counted the way JavaScript does.
        let mut length = 0;
        let short: String = name
            .trim()
            .graphemes(true)
            .filter(|c| !c.contains(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']))
            .take_while(|c| {
                length += c.encode_utf16().count();
                length <= 60
            })
            .collect();
        Self { name: if short.is_empty() { platform.as_str().into() } else { short }, platform }
    }

    fn mark(&self, secret: &[u8], public_key: &[u8]) -> Hmac<Sha256> {
        let about = format!("{}\0{}", self.platform.as_str(), self.name);
        mac(&derive::<32>(secret, "pairing/mark", &[]), &[public_key, about.as_bytes()])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequest {
    pub lookup: String,
    pub public_key: String,
    pub mac: String,
    pub device: SyncDevice,
}

/// A device on its way in. It shows `code`, as a QR code and as 12 characters. The server only sees a number made from it.
/// The code proves to either side that the other one saw it, so the server cannot put itself between them.
pub struct PairingOffer {
    pub code: String,
    pub device: SyncDevice,
    own: StaticSecret,
}

impl PairingOffer {
    pub fn new(device: SyncDevice) -> Self {
        Self::with_secrets(device, new_code(12), random())
    }

    pub(crate) fn with_secrets(device: SyncDevice, code: String, own: [u8; 32]) -> Self {
        Self { code, device, own: own.into() }
    }

    /// What the phone scans.
    pub fn link(&self) -> String {
        format!("tarovoice://pair/{}", self.code.replace('-', ""))
    }

    pub fn request(&self) -> Result<PairingRequest, SyncError> {
        let secret = read_code(&self.code)?;
        let public_key = PublicKey::from(&self.own).to_bytes();
        Ok(PairingRequest {
            lookup: Self::lookup(&self.code)?,
            public_key: to_base64_url(&public_key),
            mac: to_base64_url(&self.device.mark(&secret, &public_key).finalize().into_bytes()),
            device: self.device.clone(),
        })
    }

    pub fn lookup(typed_code: &str) -> Result<String, SyncError> {
        Ok(to_base64_url(&derive::<16>(&read_code(typed_code)?, "pairing/lookup", &[])))
    }

    fn key(own: &StaticSecret, other: [u8; 32], secret: &[u8], from: &[u8; 32], to: &[u8; 32]) -> Result<[u8; 32], SyncError> {
        let shared = own.diffie_hellman(&other.into());
        if !shared.was_contributory() {
            return Err(SyncError::NotTheDevice);
        }
        Ok(derive(&[shared.as_bytes(), secret].concat(), "pairing/key", &[&from[..], to].concat()))
    }

    pub fn receive(&self, sealed: &[u8], account_id: &str) -> Result<AccountKey, SyncError> {
        let (from, sealed) = sealed.split_first_chunk::<32>().ok_or(SyncError::UnknownFormat)?;
        let to = PublicKey::from(&self.own).to_bytes();
        let key = Self::key(&self.own, *from, &read_code(&self.code)?, from, &to)?;
        AccountKey::from_bytes(&open(sealed, &key, &format!("pairing/{account_id}"))?)
    }

    /// On a device that is already in, once the owner typed or scanned the code and agreed.
    pub fn let_in(found: &PairingRequest, typed_code: &str, key: &AccountKey, account_id: &str) -> Result<Vec<u8>, SyncError> {
        let secret = read_code(typed_code)?;
        let public_key: [u8; 32] =
            from_base64_url(&found.public_key).and_then(|bytes| bytes.try_into().ok()).ok_or(SyncError::NotTheDevice)?;
        let mark = from_base64_url(&found.mac).ok_or(SyncError::NotTheDevice)?;
        found.device.mark(&secret, &public_key).verify_slice(&mark).map_err(|_| SyncError::NotTheDevice)?;
        let own = StaticSecret::from(random::<32>());
        let from = PublicKey::from(&own).to_bytes();
        let shared = Self::key(&own, public_key, &secret, &from, &public_key)?;
        Ok([&from[..], &seal(key.bytes(), &shared, &format!("pairing/{account_id}"))].concat())
    }
}
