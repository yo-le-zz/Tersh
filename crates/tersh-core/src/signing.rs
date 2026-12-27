//! Publisher signatures of catalog artifacts (Ed25519).

use crate::{b64, Error, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

/// What is signed: the artifact cannot be passed off as another one.
fn message(id: &str, version: &str, sha256: &str) -> Vec<u8> {
    format!(
        "tersh-sig-v1\n{id}\n{version}\n{}",
        sha256.to_ascii_lowercase()
    )
    .into_bytes()
}

/// Returns `(secret, public)` in base64.
pub fn keygen() -> Result<(String, String)> {
    let mut seed = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *seed).map_err(|e| Error::Vault(format!("system RNG failure: {e}")))?;
    let key = SigningKey::from_bytes(&seed);
    Ok((
        b64::encode(&*seed, true),
        b64::encode(key.verifying_key().as_bytes(), true),
    ))
}

/// Returns `(signature, public)` in base64.
pub fn sign(secret: &str, id: &str, version: &str, sha256: &str) -> Result<(String, String)> {
    let seed: [u8; 32] = b64::decode(secret.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| Error::Invalid("not a signing key".into()))?;
    let key = SigningKey::from_bytes(&seed);
    let sig = key.sign(&message(id, version, sha256));
    Ok((
        b64::encode(&sig.to_bytes(), true),
        b64::encode(key.verifying_key().as_bytes(), true),
    ))
}

pub fn verify(
    publisher: &str,
    signature: &str,
    id: &str,
    version: &str,
    sha256: &str,
) -> Result<()> {
    let bad = || Error::Invalid(format!("'{id}': the publisher signature is not valid"));
    let key: [u8; 32] = b64::decode(publisher)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(bad)?;
    let sig: [u8; 64] = b64::decode(signature)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(bad)?;
    VerifyingKey::from_bytes(&key)
        .map_err(|_| bad())?
        .verify_strict(&message(id, version, sha256), &Signature::from_bytes(&sig))
        .map_err(|_| bad())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_cover_id_version_and_content() {
        let (secret, public) = keygen().unwrap();
        let (sig, p) = sign(&secret, "a", "1.0.0", "AB").unwrap();
        assert_eq!(p, public);
        assert!(verify(&public, &sig, "a", "1.0.0", "ab").is_ok());
        assert!(verify(&public, &sig, "b", "1.0.0", "ab").is_err());
        assert!(verify(&public, &sig, "a", "1.0.1", "ab").is_err());
        assert!(verify("", "", "a", "1.0.0", "ab").is_err());
    }
}
