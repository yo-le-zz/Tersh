//! Optional TPM 2.0 protection of the vault passphrase (Linux, via tpm2-tools).
//!
//! The passphrase is sealed under the TPM owner hierarchy: the blobs stored on
//! disk are useless on any other machine. Detection is automatic and the TPM
//! stays optional. EXPERIMENTAL: the command sequence follows the tpm2-tools
//! documentation but has not been validated against real TPM hardware.

use crate::{Error, Result};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TpmStatus {
    pub device: bool,
    pub tools: bool,
}

impl TpmStatus {
    pub fn usable(&self) -> bool {
        self.device && self.tools
    }
    pub fn describe(&self) -> &'static str {
        match (self.device, self.tools) {
            (true, true) => "TPM 2.0 detected and usable",
            (true, false) => "TPM 2.0 detected, install tpm2-tools to use it",
            _ => "no TPM 2.0 detected",
        }
    }
}

fn in_path(tool: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()))
}

pub fn detect() -> TpmStatus {
    let device = cfg!(target_os = "linux")
        && (Path::new("/dev/tpmrm0").exists() || Path::new("/sys/class/tpm/tpm0").exists());
    TpmStatus {
        device,
        tools: in_path("tpm2_unseal") && in_path("tpm2_create"),
    }
}

fn run(cmd: &str, args: &[&str], stdin: Option<&[u8]>, cwd: &Path) -> Result<Vec<u8>> {
    let mut c = Command::new(cmd);
    c.args(args)
        .current_dir(cwd)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| Error::Vault(format!("{cmd}: {e}")))?;
    if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
        si.write_all(data)
            .map_err(|e| Error::Vault(e.to_string()))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| Error::Vault(e.to_string()))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(Error::Vault(format!(
            "{cmd} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// Seals `secret`; the blobs are written next to `dir` as `tpm.pub` / `tpm.priv`.
pub fn seal(dir: &Path, secret: &str) -> Result<()> {
    if !detect().usable() {
        return Err(Error::Incompatible(detect().describe().into()));
    }
    let tmp = std::env::temp_dir().join(format!("tersh-tpm-{}", crate::model::new_id()));
    std::fs::create_dir_all(&tmp).map_err(|e| Error::io(&tmp, e))?;
    let res = (|| {
        run(
            "tpm2_createprimary",
            &["-C", "o", "-g", "sha256", "-G", "ecc", "-c", "primary.ctx"],
            None,
            &tmp,
        )?;
        run(
            "tpm2_create",
            &[
                "-C",
                "primary.ctx",
                "-i",
                "-",
                "-u",
                "tpm.pub",
                "-r",
                "tpm.priv",
            ],
            Some(secret.as_bytes()),
            &tmp,
        )?;
        for f in ["tpm.pub", "tpm.priv"] {
            std::fs::copy(tmp.join(f), dir.join(f)).map_err(|e| Error::io(dir.join(f), e))?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

pub fn unseal(dir: &Path) -> Result<String> {
    if !detect().usable() {
        return Err(Error::Incompatible(detect().describe().into()));
    }
    let tmp = std::env::temp_dir().join(format!("tersh-tpm-{}", crate::model::new_id()));
    std::fs::create_dir_all(&tmp).map_err(|e| Error::io(&tmp, e))?;
    let res = (|| {
        for f in ["tpm.pub", "tpm.priv"] {
            std::fs::copy(dir.join(f), tmp.join(f)).map_err(|e| Error::io(dir.join(f), e))?;
        }
        run(
            "tpm2_createprimary",
            &["-C", "o", "-g", "sha256", "-G", "ecc", "-c", "primary.ctx"],
            None,
            &tmp,
        )?;
        run(
            "tpm2_load",
            &[
                "-C",
                "primary.ctx",
                "-u",
                "tpm.pub",
                "-r",
                "tpm.priv",
                "-c",
                "seal.ctx",
            ],
            None,
            &tmp,
        )?;
        let out = run("tpm2_unseal", &["-c", "seal.ctx"], None, &tmp)?;
        String::from_utf8(out).map_err(|_| Error::Vault("unsealed data is not text".into()))
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

pub fn has_sealed(dir: &Path) -> bool {
    dir.join("tpm.pub").is_file() && dir.join("tpm.priv").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_never_panics_and_describes_itself() {
        let s = detect();
        assert!(!s.describe().is_empty());
        if !s.usable() {
            let d = tempfile::tempdir().unwrap();
            assert!(
                seal(d.path(), "x").is_err(),
                "must refuse cleanly without a TPM"
            );
            assert!(unseal(d.path()).is_err());
            assert!(!has_sealed(d.path()));
        }
    }
}
