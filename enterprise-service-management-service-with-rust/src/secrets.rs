//! Authenticated at-rest encryption for signing secrets (spec §12).
//!
//! When `ESM_SECRET_KEY` (32-byte key as 64-char hex or base64) or `ESM_SECRET_KEY_FILE` is set,
//! webhook and federation signing secrets are sealed with AES-256-GCM bound to tenant+purpose AAD
//! (`enc:v1:<base64(nonce || ciphertext || tag)>`). Legacy plaintext rows remain readable during
//! key rollout; configured keys fail closed if malformed.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use axa::{Error, Result, error::ErrorDetail};
use base64::Engine as _;

const PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 12;

tokio::task_local! {
    /// Set while serving a request in a production-like environment.
    static KEY_REQUIRED: bool;
}

/// Runs `serve`, within which [`seal`] refuses to hand back plaintext when `required`.
pub(crate) async fn requiring_key<F: Future>(required: bool, serve: F) -> F::Output {
    KEY_REQUIRED.scope(required, serve).await
}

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

fn read_env_key(raw_var: &str) -> Result<Option<[u8; 32]>> {
    let Some(raw) =
        axa::environment::secret_from_env(raw_var).map_err(|e| Error::string(&e.to_string()))?
    else {
        return Ok(None);
    };
    decode_key(&raw).map(Some)
}

fn configured_key() -> Result<Option<[u8; 32]>> {
    read_env_key("ESM_SECRET_KEY")
}

fn configured_previous_key() -> Result<Option<[u8; 32]>> {
    read_env_key("ESM_SECRET_KEY_PREVIOUS")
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
/// otherwise returns `plaintext` unchanged, except while serving production.
///
/// # Errors
///
/// Returns an error if the configured key is malformed or encryption fails, and `422` when
/// production has no key.
pub fn seal(plaintext: &str, aad: &str) -> Result<String> {
    match configured_key()? {
        Some(key) => seal_with_key(&key, plaintext, aad),
        None if KEY_REQUIRED.try_with(|required| *required) == Ok(true) => Err(Error::CustomError(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            ErrorDetail::new(
                "invalid",
                "set ESM_SECRET_KEY or ESM_SECRET_KEY_FILE before storing a secret",
            ),
        )),
        None => Ok(plaintext.to_owned()),
    }
}

/// Decrypts an `enc:v1:` secret when stored encrypted, or returns legacy plaintext rows unchanged.
/// Supports zero-downtime key rotation by trying `ESM_SECRET_KEY` first and falling back to
/// `ESM_SECRET_KEY_PREVIOUS` / `ESM_SECRET_KEY_PREVIOUS_FILE` when configured.
///
/// # Errors
///
/// Returns an error if the value is encrypted (`enc:v1:`) and the key is missing, wrong, or
/// authentication fails.
pub fn open(stored: &str, aad: &str) -> Result<String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    let primary = configured_key()?.ok_or_else(|| {
        Error::string("encrypted secret present but ESM_SECRET_KEY is not configured")
    })?;
    match open_with_key(&primary, encoded, aad) {
        Ok(plain) => Ok(plain),
        Err(first_err) => {
            if let Some(prev) = configured_previous_key()? {
                open_with_key(&prev, encoded, aad)
            } else {
                Err(first_err)
            }
        }
    }
}

/// Counts of rows re-encrypted by [`rotate_in_tx`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationSummary {
    /// Re-encrypted webhook signing secrets.
    pub webhooks: usize,
    /// Re-encrypted federation peer signing secrets.
    pub federation_peers: usize,
    /// Re-encrypted external connector signing secrets.
    pub connectors: usize,
    /// Re-encrypted tenant AI provider API keys.
    pub ai_policies: usize,
}

fn open_any(
    stored: &str,
    aad: &str,
    new_key: &[u8; 32],
    old_key: Option<&[u8; 32]>,
) -> Result<String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    match open_with_key(new_key, encoded, aad) {
        Ok(plain) => Ok(plain),
        Err(first_err) => match old_key {
            Some(prev) => open_with_key(prev, encoded, aad),
            None => Err(first_err),
        },
    }
}

/// Re-encrypts all webhook, federation peer, and connector signing secrets in the caller's
/// tenant transaction under `new_key` (reading legacy plaintext, `new_key`, or `old_key`).
///
/// # Errors
///
/// Returns an error if decryption with both keys fails or the database refuses.
pub async fn rotate_in_tx(
    tx: &mut crate::db::Tx,
    tenant: &str,
    new_key: &[u8; 32],
    old_key: Option<&[u8; 32]>,
) -> Result<RotationSummary> {
    let mut summary = RotationSummary {
        webhooks: 0,
        federation_peers: 0,
        connectors: 0,
        ai_policies: 0,
    };
    let webhook_rows: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT id, secret FROM webhooks FOR UPDATE")
            .fetch_all(&mut **tx)
            .await?;
    let wh_aad = format!("{tenant}:webhook");
    for (id, stored) in webhook_rows {
        let plain = open_any(&stored, &wh_aad, new_key, old_key)?;
        let resealed = seal_with_key(new_key, &plain, &wh_aad)?;
        sqlx::query("UPDATE webhooks SET secret = $2 WHERE id = $1")
            .bind(id)
            .bind(&resealed)
            .execute(&mut **tx)
            .await?;
        summary.webhooks += 1;
    }

    let fed_rows: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT id, secret FROM federation_peers FOR UPDATE")
            .fetch_all(&mut **tx)
            .await?;
    let fed_aad = format!("{tenant}:federation");
    for (id, stored) in fed_rows {
        let plain = open_any(&stored, &fed_aad, new_key, old_key)?;
        let resealed = seal_with_key(new_key, &plain, &fed_aad)?;
        sqlx::query("UPDATE federation_peers SET secret = $2 WHERE id = $1")
            .bind(id)
            .bind(&resealed)
            .execute(&mut **tx)
            .await?;
        summary.federation_peers += 1;
    }

    let conn_rows: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT id, secret FROM connectors FOR UPDATE")
            .fetch_all(&mut **tx)
            .await?;
    let conn_aad = format!("{tenant}:connector");
    for (id, stored) in conn_rows {
        let plain = open_any(&stored, &conn_aad, new_key, old_key)?;
        let resealed = seal_with_key(new_key, &plain, &conn_aad)?;
        sqlx::query("UPDATE connectors SET secret = $2 WHERE id = $1")
            .bind(id)
            .bind(&resealed)
            .execute(&mut **tx)
            .await?;
        summary.connectors += 1;
    }

    let ai_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT tenant, api_key FROM ai_policies WHERE api_key IS NOT NULL FOR UPDATE",
    )
    .fetch_all(&mut **tx)
    .await?;
    let ai_aad = format!("{tenant}:ai");
    for (row_tenant, stored) in ai_rows {
        let plain = open_any(&stored, &ai_aad, new_key, old_key)?;
        let resealed = seal_with_key(new_key, &plain, &ai_aad)?;
        sqlx::query("UPDATE ai_policies SET api_key = $2 WHERE tenant = $1")
            .bind(row_tenant)
            .bind(&resealed)
            .execute(&mut **tx)
            .await?;
        summary.ai_policies += 1;
    }

    Ok(summary)
}

/// Re-encrypts tenant secrets using the currently configured `ESM_SECRET_KEY` (and optional
/// `ESM_SECRET_KEY_PREVIOUS`). Returns `Ok(None)` when `ESM_SECRET_KEY` is not configured.
///
/// # Errors
///
/// Returns an error if configured keys are malformed or rotation fails.
pub async fn rotate_configured_in_tx(
    tx: &mut crate::db::Tx,
    tenant: &str,
) -> Result<Option<RotationSummary>> {
    let Some(new_key) = configured_key()? else {
        return Ok(None);
    };
    let old_key = configured_previous_key()?;
    rotate_in_tx(tx, tenant, &new_key, old_key.as_ref())
        .await
        .map(Some)
}

/// Exposes key-based seal/open helpers for integration tests verifying rotation without global env races.
///
/// # Errors
///
/// Returns an error if encryption fails.
pub fn seal_explicit(key_bytes: &[u8; 32], plaintext: &str, aad: &str) -> Result<String> {
    seal_with_key(key_bytes, plaintext, aad)
}

/// Opens an `enc:v1:` secret with an explicit key.
///
/// # Errors
///
/// Returns an error if authentication or decoding fails.
pub fn open_explicit(key_bytes: &[u8; 32], stored: &str, aad: &str) -> Result<String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    open_with_key(key_bytes, encoded, aad)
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
