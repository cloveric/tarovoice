//! The encryption that every device of one owner uses. The server gets no key, no code and no text.

use std::fmt;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use unicode_segmentation::UnicodeSegmentation;
use url::Url;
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
        let mut mark = <Hmac<Sha256> as KeyInit>::new_from_slice(&derive::<32>(&self.bytes, "record-id", &[])).expect("HMAC takes any key");
        mark.update(name.as_bytes());
        to_base64_url(&mark.finalize().into_bytes()[..16])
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
}

/// What a device shows of itself once the answer is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownKey {
    pub public_key: [u8; 32],
    pub number: [u8; 32],
}

impl ShownKey {
    fn commitment(&self, about: &str) -> [u8; 32] {
        let label = format!("{LABEL}key-request/commitment/{about}\0");
        Sha256::new().chain_update(label).chain_update(self.public_key).chain_update(self.number).finalize().into()
    }

    fn digits(&self, answer: &[u8; 32], about: &str) -> String {
        let salt = [self.number, *answer].concat();
        let number = u64::from_be_bytes(derive(&self.public_key, &format!("key-request/digits/{about}"), &salt));
        format!("{:06}", number % 1_000_000)
    }

    fn key(&self, own: &StaticSecret, other: [u8; 32], from: &[u8; 32], answer: &[u8; 32]) -> Result<[u8; 32], SyncError> {
        let shared = own.diffie_hellman(&other.into());
        if !shared.was_contributory() {
            return Err(SyncError::NotTheDevice);
        }
        Ok(derive(shared.as_bytes(), "key-request/key", &[*from, self.public_key, self.number, *answer].concat()))
    }
}

/// A device that is signed in and still needs the key. It sends `commitment`, gets the answer of a device that has the key,
/// and only then shows its public key. Now both know the same six digits; the owner compares them and agrees on the other
/// one. A server that puts itself between them has one chance in a million.
pub struct KeyRequest {
    own: StaticSecret,
    shown: ShownKey,
    about: String,
    answer: Option<[u8; 32]>,
}

impl KeyRequest {
    pub fn new(account_id: &str, device_id: &str) -> Self {
        Self::with_secrets(account_id, device_id, random(), random())
    }

    pub(crate) fn with_secrets(account_id: &str, device_id: &str, own: [u8; 32], number: [u8; 32]) -> Self {
        let own = StaticSecret::from(own);
        let shown = ShownKey { public_key: PublicKey::from(&own).to_bytes(), number };
        Self { own, shown, about: format!("{account_id}/{device_id}"), answer: None }
    }

    pub fn commitment(&self) -> [u8; 32] {
        self.shown.commitment(&self.about)
    }

    /// Never before the answer is there, and only for one. Also gives the six digits.
    pub fn reveal(&mut self, answer: &[u8]) -> Result<(ShownKey, String), SyncError> {
        let (None, Ok(answer)) = (self.answer, answer.try_into()) else { return Err(SyncError::NotTheDevice) };
        self.answer = Some(answer);
        Ok((self.shown.clone(), self.shown.digits(&answer, &self.about)))
    }

    pub fn receive(&self, sealed: &[u8]) -> Result<AccountKey, SyncError> {
        let (from, sealed) = sealed.split_first_chunk::<32>().ok_or(SyncError::UnknownFormat)?;
        let key = self.shown.key(&self.own, *from, from, &self.answer.ok_or(SyncError::NotTheDevice)?)?;
        AccountKey::from_bytes(&open(sealed, &key, &format!("key-request/{}", self.about))?)
    }
}

/// On the device that has the key.
pub struct KeyGrant {
    pub answer: [u8; 32],
    pub(crate) commitment: Vec<u8>,
    about: String,
}

impl KeyGrant {
    pub fn new(account_id: &str, device_id: &str, commitment: &[u8]) -> Self {
        Self { answer: random(), commitment: commitment.into(), about: format!("{account_id}/{device_id}") }
    }

    pub fn digits(&self, shown: &ShownKey) -> Result<String, SyncError> {
        if shown.commitment(&self.about)[..] != self.commitment {
            return Err(SyncError::NotTheDevice);
        }
        Ok(shown.digits(&self.answer, &self.about))
    }

    /// Once the owner saw the same digits on both.
    pub fn seal(&self, key: &AccountKey, shown: &ShownKey) -> Result<Vec<u8>, SyncError> {
        self.digits(shown)?;
        let own = StaticSecret::from(random::<32>());
        let from = PublicKey::from(&own).to_bytes();
        let shared = shown.key(&own, shown.public_key, &from, &self.answer)?;
        Ok([&from[..], &seal(key.bytes(), &shared, &format!("key-request/{}", self.about))].concat())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignInProvider {
    Apple,
    Google,
}

impl SignInProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apple => "apple",
            Self::Google => "google",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum WebSignInFailure {
    /// Not an answer to what was asked here.
    #[error("somebody else")]
    SomebodyElse,
    #[error("cancelled")]
    Cancelled,
    #[error("failed")]
    Failed,
}

/// Signing in with the browser (RFC 7636). The code that comes back is only good together with `verifier`, which stays here.
#[derive(Serialize, Deserialize)]
pub struct WebSignIn {
    pub provider: SignInProvider,
    pub redirect: String,
    pub verifier: String,
    state: String,
}

impl WebSignIn {
    pub fn new(provider: SignInProvider, redirect: String) -> Self {
        Self { provider, redirect, verifier: to_base64_url(&random::<32>()), state: to_base64_url(&random::<32>()) }
    }

    pub fn page(&self, server: &Url) -> Url {
        let mut page = server.join("/v1/login").expect("a path on the server");
        page.query_pairs_mut()
            .append_pair("provider", self.provider.as_str())
            .append_pair("redirect", &self.redirect)
            .append_pair("challenge", &to_base64_url(&Sha256::digest(&self.verifier)))
            .append_pair("state", &self.state);
        page
    }

    /// What the browser brought back.
    pub fn code(&self, address: &str) -> Result<String, WebSignInFailure> {
        let query = address.strip_prefix(&self.redirect).and_then(|rest| rest.strip_prefix('?')).ok_or(WebSignInFailure::SomebodyElse)?;
        let value = |name: &str| url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        if value("state").as_ref() != Some(&self.state) {
            return Err(WebSignInFailure::SomebodyElse);
        }
        value("code").ok_or_else(|| match value("error").as_deref() {
            Some("cancelled") => WebSignInFailure::Cancelled,
            _ => WebSignInFailure::Failed,
        })
    }
}
