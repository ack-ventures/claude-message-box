//! Keys, invite codes and the encryption of wake tokens.

use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine, engine::general_purpose::STANDARD, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the platform has randomness");
    bytes
}

/// 256 random bits with a prefix that says what they are.
pub fn new(prefix: &str) -> String {
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(random::<32>()))
}

/// The keys are random and long, so a plain hash is enough to keep them.
pub fn hash(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(value))
}

fn cipher(key: &str) -> Option<Aes256Gcm> {
    Aes256Gcm::new_from_slice(&STANDARD.decode(key.trim()).ok()?).ok()
}

pub fn seal(key: &str, plain: &str) -> Option<String> {
    let nonce = random::<12>();
    let sealed = cipher(key)?
        .encrypt(Nonce::from_slice(&nonce), plain.as_bytes())
        .ok()?;
    Some(STANDARD.encode([&nonce[..], &sealed].concat()))
}

pub fn open(key: &str, sealed: &str) -> Option<String> {
    let bytes = STANDARD.decode(sealed).ok()?;
    let (nonce, sealed) = bytes.split_at_checked(12)?;
    String::from_utf8(
        cipher(key)?
            .decrypt(Nonce::from_slice(nonce), sealed)
            .ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_token_opens_only_with_its_key_and_only_whole() {
        let (key, other) = (STANDARD.encode([1; 32]), STANDARD.encode([2; 32]));
        let sealed = seal(&key, "a token").unwrap();
        assert_eq!(open(&key, &sealed).as_deref(), Some("a token"));
        assert_ne!(sealed, seal(&key, "a token").unwrap());
        assert_eq!(open(&other, &sealed), None);
        let mut bytes = STANDARD.decode(&sealed).unwrap();
        bytes[14] ^= 1;
        assert_eq!(open(&key, &STANDARD.encode(bytes)), None);
        assert_eq!(open(&key, "AAAA"), None);
        assert!(seal("too short", "a token").is_none());
    }
}
