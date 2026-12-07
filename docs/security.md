# Security

- **Vault**: `data/vault.bin`, layout `magic | salt | nonce | ciphertext`. Key from the passphrase with Argon2id (64 MiB, 3 passes), XChaCha20-Poly1305 with the header authenticated. Wrong passphrase and tampering are both rejected. Decrypted values are zeroized on drop and `Secret` never prints its content. Written atomically with mode `0600` on Unix.
- **Separation**: servers and settings (`config/*.toml`) contain no secret, only vault identifiers.
- **Host keys**: stored in `data/known_hosts` (`host:port algorithm SHA256:fingerprint`). Unknown keys need `y`; a changed key needs a capital `R` after a warning.
- **Untrusted input**: remote file names are rejected as local paths if they contain separators, `..` or drive markers. Plugin entry points cannot leave their directory. Repository artifacts must use HTTPS and match a SHA-256.
- **Repositories**: only the built-in official URL is official; a config file cannot promote another source. Other sources are "unverified" and must show `repo::UNVERIFIED_WARNING` before any install.
- **Commands**: the dashboard runs only read-only commands. Destructive SFTP actions ask for confirmation.

- **Keystore and TPM (optional)**: the vault passphrase can be kept in the OS keystore (Credential Manager, Keychain, Secret Service) and/or sealed with the TPM 2.0 (Linux, tpm2-tools, experimental). Tersh tries the TPM, then the keystore, then asks. Both fall back silently to asking when unavailable.
- **Plugins**: separate process, permission check on every request, destructive commands refused, no access to secrets. Not an OS sandbox.
- **Repositories**: https only (localhost excepted), SHA-256 verified, unofficial sources flagged UNVERIFIED, archives extracted without links or path escapes.

## Known limits

- Without the keystore/TPM options the vault passphrase is typed once per run. TPM sealing is unvalidated on real hardware.
- Memory protection is best effort: zeroization on drop, no `mlock`.
- Plugins are not OS-sandboxed; install only plugins you trust.
