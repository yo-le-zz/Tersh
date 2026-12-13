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

/// Saves the passphrase, then reads it back: some providers (a locked wallet,
/// a non-compliant Secret Service) accept the write and return nothing later.
/// In that case the value is removed again and an explicit error is returned.
pub fn store_passphrase(p: &str) -> Result<()> {
    entry()?
        .set_password(p)
        .map_err(|e| Error::Vault(format!("cannot save to the OS keystore: {e}")))?;
    match load_passphrase() {
        Ok(Some(back)) if back == p => Ok(()),
        _ => {
            let _ = delete_passphrase();
            Err(Error::Vault(
                "the OS keystore accepted the write but returned nothing when reading it back (is the wallet locked, or is this provider not Secret Service compatible?)".into(),
            ))
        }
    }
}

/// Checks that the keystore really persists a value (write, read back, delete).
pub fn probe() -> Result<()> {
    let e = keyring::Entry::new(SERVICE, "probe")
        .map_err(|e| Error::Vault(format!("OS keystore unavailable: {e}")))?;
    e.set_password("probe")
        .map_err(|e| Error::Vault(format!("OS keystore cannot store secrets: {e}")))?;
    let ok = keyring::Entry::new(SERVICE, "probe")
        .and_then(|x| x.get_password())
        .is_ok_and(|v| v == "probe");
    // Best effort cleanup: a leftover probe entry is harmless.
    let _ = keyring::Entry::new(SERVICE, "probe").and_then(|x| x.delete_credential());
    if ok {
        Ok(())
    } else {
        Err(Error::Vault("the OS keystore accepts writes but does not return them (locked wallet or incompatible provider)".into()))
    }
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
        // Set TERSH_TEST_KEYSTORE=1 on a machine with a working keystore to make
        // this test strict; elsewhere (CI, containers, locked wallets) it skips.
        let strict = std::env::var_os("TERSH_TEST_KEYSTORE").is_some();
        if let Err(e) = store_passphrase("test-passphrase-123") {
            assert!(!strict, "keystore required but unusable: {e}");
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
