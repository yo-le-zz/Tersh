//! Optional storage of the vault passphrase in the operating system keystore:
//! Windows Credential Manager, macOS Keychain, Secret Service on Linux.
//! Everything degrades gracefully: when no keystore is reachable (headless
//! Linux, no D-Bus session) the caller simply falls back to asking.

use crate::{Error, Result};

const SERVICE: &str = "tersh";
const USER: &str = "vault-passphrase";

fn entry() -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, USER)
        .map_err(|e| Error::Vault(format!("OS keystore unavailable: {e}")))
}

pub fn store_passphrase(p: &str) -> Result<()> {
    entry()?
        .set_password(p)
        .map_err(|e| Error::Vault(format!("cannot save to the OS keystore: {e}")))
}

/// `Ok(None)` when nothing is stored; `Err` when the keystore cannot be reached.
pub fn load_passphrase() -> Result<Option<String>> {
    match entry()?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(Error::Vault(format!("cannot read the OS keystore: {e}"))),
    }
}

pub fn delete_passphrase() -> Result<()> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(Error::Vault(format!(
            "cannot delete from the OS keystore: {e}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_when_a_keystore_exists() {
        // CI machines and containers usually have no keystore: only assert
        // behaviour when one answers, and never panic when it does not.
        if store_passphrase("test-passphrase-123").is_err() {
            return;
        }
        assert_eq!(
            load_passphrase().unwrap().as_deref(),
            Some("test-passphrase-123")
        );
        delete_passphrase().unwrap();
        assert_eq!(load_passphrase().unwrap(), None);
    }

    #[test]
    fn errors_are_values_not_panics() {
        let _ = load_passphrase();
        let _ = delete_passphrase();
    }
}
