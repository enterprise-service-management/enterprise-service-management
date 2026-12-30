//! Authenticated at-rest encryption for signing secrets (spec §12).
//!
//! When `ESM_SECRET_KEY` (32-byte key as 64-char hex or base64) or `ESM_SECRET_KEY_FILE` is set,
//! webhook and federation signing secrets are sealed with AES-256-GCM bound to tenant+purpose AAD
//! (`enc:v1:<base64(nonce || ciphertext || tag)>`). Legacy plaintext rows remain readable during
//! key rollout; configured keys fail closed if malformed.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use axa::{Error, Result};
use base64::Engine as _;

const PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 12;

fn decode_key(raw: &str) -> Result<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&trimmed[i * 2..i * 2 + 2], 16)
                .map_err(|_| Error::string("ESM_SECRET_KEY must be valid hex or base64"))?;
        }
        return Ok(out);
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|_| Error::string("ESM_SECRET_KEY must be 32 bytes (64 hex chars or base64)"))?;
    let bytes: [u8; 32] = decoded
        .try_into()
        .map_err(|_| Error::string("ESM_SECRET_KEY must decode to exactly 32 bytes"))?;
    Ok(bytes)
}

fn configured_key() -> Result<Option<[u8; 32]>> {
    if let Ok(path) = std::env::var("ESM_SECRET_KEY_FILE")
        && !path.trim().is_empty()
    {
        let contents = std::fs::read_to_string(path.trim())
            .map_err(|e| Error::string(&format!("cannot read ESM_SECRET_KEY_FILE: {e}")))?;
        return decode_key(&contents).map(Some);
    }
    if let Ok(raw) = std::env::var("ESM_SECRET_KEY")
        && !raw.trim().is_empty()
    {
        return decode_key(&raw).map(Some);
    }
    Ok(None)
}

/// Seals `plaintext` using `key` and associated data `aad`.
fn seal_with_key(key_bytes: &[u8; 32], plaintext: &str, aad: &str) -> Result<String> {
    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| Error::string("invalid secret encryption key"))?;
    let key = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes).map_err(|e| Error::string(&e.to_string()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(aad.as_bytes()), &mut in_out)
        .map_err(|_| Error::string("failed to encrypt secret"))?;
    let mut combined = Vec::with_capacity(NONCE_LEN + in_out.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&in_out);
    Ok(format!(
        "{PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(combined)
    ))
}

/// Opens an `enc:v1:` ciphertext using `key` and associated data `aad`.
fn open_with_key(key_bytes: &[u8; 32], encoded: &str, aad: &str) -> Result<String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| Error::string("corrupt encrypted secret"))?;
    if raw.len() <= NONCE_LEN {
        return Err(Error::string("corrupt encrypted secret"));
    }
    let nonce_bytes: [u8; NONCE_LEN] = raw[..NONCE_LEN]
        .try_into()
        .map_err(|_| Error::string("corrupt encrypted secret"))?;
    let unbound = UnboundKey::new(&AES_256_GCM, key_bytes)
        .map_err(|_| Error::string("invalid secret encryption key"))?;
    let key = LessSafeKey::new(unbound);
    let mut ciphertext = raw[NONCE_LEN..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(aad.as_bytes()),
            &mut ciphertext,
        )
        .map_err(|_| Error::string("failed to decrypt secret"))?;
    String::from_utf8(plain.to_vec())
        .map_err(|_| Error::string("decrypted secret is not valid UTF-8"))
}

/// Encrypts a secret for storage when `ESM_SECRET_KEY` / `ESM_SECRET_KEY_FILE` is configured;
/// otherwise returns `plaintext` unchanged.
///
/// # Errors
///
/// Returns an error if the configured key is malformed or encryption fails.
pub fn seal(plaintext: &str, aad: &str) -> Result<String> {
    match configured_key()? {
        Some(key) => seal_with_key(&key, plaintext, aad),
        None => Ok(plaintext.to_owned()),
    }
}

/// Decrypts an `enc:v1:` secret when stored encrypted, or returns legacy plaintext rows unchanged.
///
/// # Errors
///
/// Returns an error if the value is encrypted (`enc:v1:`) and the key is missing, wrong, or
/// authentication fails.
pub fn open(stored: &str, aad: &str) -> Result<String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    let key = configured_key()?.ok_or_else(|| {
        Error::string("encrypted secret present but ESM_SECRET_KEY is not configured")
    })?;
    open_with_key(&key, encoded, aad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_envelope_seals_opens_and_rejects_tampering_or_wrong_aad() {
        let key_hex = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let key = decode_key(key_hex).unwrap();
        let key_b64 = base64::engine::general_purpose::STANDARD.encode(key);
        assert_eq!(decode_key(&key_b64).unwrap(), key);

        let sealed_a = seal_with_key(&key, "whsec_supersecret", "acme:webhook").unwrap();
        let sealed_b = seal_with_key(&key, "whsec_supersecret", "acme:webhook").unwrap();
        assert!(sealed_a.starts_with(PREFIX));
        assert!(!sealed_a.contains("whsec_supersecret"));
        // Fresh random nonce every time.
        assert_ne!(sealed_a, sealed_b);

        let body = sealed_a.strip_prefix(PREFIX).unwrap();
        assert_eq!(
            open_with_key(&key, body, "acme:webhook").unwrap(),
            "whsec_supersecret"
        );
        // Wrong tenant/purpose AAD fails authentication.
        assert!(open_with_key(&key, body, "globex:webhook").is_err());
        assert!(open_with_key(&key, body, "acme:federation").is_err());
        // Wrong key fails authentication.
        let other_key = [7u8; 32];
        assert!(open_with_key(&other_key, body, "acme:webhook").is_err());
        // Tampered ciphertext fails authentication.
        let mut raw = base64::engine::general_purpose::STANDARD
            .decode(body)
            .unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xFF;
        let tampered = base64::engine::general_purpose::STANDARD.encode(raw);
        assert!(open_with_key(&key, &tampered, "acme:webhook").is_err());
        // Legacy plaintext passes through open() transparently.
        assert_eq!(
            open("whsec_legacy", "acme:webhook").unwrap(),
            "whsec_legacy"
        );
        // Invalid key sizes are refused.
        assert!(decode_key("short").is_err());
    }
}
