//! "Add server" wizard: basic fields, then a clear choice of authentication
//! method, a menu of detected key files, and secret entry.

use crate::app::{App, Form, Modal, Pending, PromptKind};
use crate::util::{self, FormValues};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use tersh_core::keyscan::{self, Encrypted, KeyInfo};
use tersh_core::model::Auth;
use tersh_core::vault::Vault;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthKind {
    Agent,
    Key,
    Password,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    KeyPassphrase { required: bool },
}

#[derive(Clone)]
pub struct Draft {
    pub name: String,
    pub host: String,
    pub user: String,
    pub port: String,
    pub group: String,
    pub kind: AuthKind,
    pub key: Option<KeyInfo>,
    pub secret: String,
}

/// True when an SSH agent (ssh-agent, Pageant bridge, 1Password...) is reachable.
pub fn agent_available() -> bool {
    #[cfg(unix)]
    {
        std::env::var_os("SSH_AUTH_SOCK").is_some_and(|p| std::path::Path::new(&p).exists())
    }
    #[cfg(windows)]
    {
        std::path::Path::new(r"\\.\pipe\openssh-ssh-agent").exists()
            || std::env::var_os("SSH_AUTH_SOCK").is_some()
    }
}

pub const CHOICES: [(&str, &str, &str); 3] = [
    ("SSH agent (ssh-agent)", "HIGH",
     "Your keys stay inside the ssh-agent program (or Pageant, 1Password, Windows OpenSSH agent). Tersh never sees the private key and stores nothing. Needs a running agent with a key loaded (ssh-add)."),
    ("Private key file", "HIGH with a passphrase, MEDIUM without",
     "Tersh reads the key file when connecting. With a passphrase, a stolen file is useless; without one, anyone who gets the file can log in. A passphrase you give is kept in the encrypted vault."),
    ("Password", "LOWEST",
     "Can be guessed, phished or reused, and Tersh must store it (encrypted in the vault). Use it only when the server does not allow keys."),
];

impl App {
    pub fn start_auth_wizard(&mut self, f: Form) {
        let v = &f.values;
        let check = FormValues {
            name: &v[0],
            host: &v[1],
            user: &v[2],
            port: &v[3],
            auth: "agent",
            credential: "",
            passphrase: "",
            group: &v[4],
        };
        if let Err(e) = util::build_server(&check) {
            self.notify(e, true);
            self.modal = Modal::Form(f);
            return;
        }
        let draft = Draft {
            name: v[0].clone(),
            host: v[1].clone(),
            user: v[2].clone(),
            port: v[3].clone(),
            group: v[4].clone(),
            kind: AuthKind::Agent,
            key: None,
            secret: String::new(),
        };
        self.modal = Modal::AuthChoice {
            draft: Box::new(draft),
            sel: 0,
        };
    }

    pub fn auth_choice_key(&mut self, k: KeyEvent, mut draft: Box<Draft>, mut sel: usize) {
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Down | KeyCode::Char('j') => {
                sel = (sel + 1) % 3;
                self.modal = Modal::AuthChoice { draft, sel };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                sel = (sel + 2) % 3;
                self.modal = Modal::AuthChoice { draft, sel };
            }
            KeyCode::Char(c @ '1'..='3') => {
                sel = c as usize - '1' as usize;
                self.modal = Modal::AuthChoice { draft, sel };
            }
            KeyCode::Enter => match sel {
                0 => {
                    draft.kind = AuthKind::Agent;
                    if !agent_available() {
                        self.notify("no SSH agent detected: start ssh-agent and run ssh-add before connecting", true);
                    }
                    self.finish_draft(*draft);
                }
                1 => {
                    draft.kind = AuthKind::Key;
                    let dir = keyscan::default_dir()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "~/.ssh".into());
                    self.open_key_picker(draft, dir);
                }
                _ => {
                    draft.kind = AuthKind::Password;
                    self.modal = Modal::Secret {
                        title: "Password for the server (stored encrypted in the vault)".into(),
                        input: String::new(),
                        draft,
                        kind: SecretKind::Password,
                    };
                }
            },
            _ => self.modal = Modal::AuthChoice { draft, sel },
        }
    }

    pub fn open_key_picker(&mut self, draft: Box<Draft>, dir: String) {
        let keys = keyscan::scan_dir(&keyscan::expand_home(&dir));
        self.modal = Modal::KeyPicker {
            draft,
            dir,
            keys,
            sel: 0,
        };
    }

    pub fn key_picker_key(
        &mut self,
        k: KeyEvent,
        draft: Box<Draft>,
        dir: String,
        keys: Vec<KeyInfo>,
        mut sel: usize,
    ) {
        match k.code {
            KeyCode::Esc => self.modal = Modal::AuthChoice { draft, sel: 1 },
            KeyCode::Down | KeyCode::Char('j') => {
                sel = (sel + 1).min(keys.len().saturating_sub(1));
                self.modal = Modal::KeyPicker {
                    draft,
                    dir,
                    keys,
                    sel,
                };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                sel = sel.saturating_sub(1);
                self.modal = Modal::KeyPicker {
                    draft,
                    dir,
                    keys,
                    sel,
                };
            }
            KeyCode::Char('f') => {
                self.modal = Modal::Prompt {
                    title: "Folder to scan for private keys".into(),
                    input: dir,
                    kind: PromptKind::KeyFolder(draft),
                }
            }
            KeyCode::Char('m') => {
                self.modal = Modal::Prompt {
                    title: "Path of a private key file".into(),
                    input: String::new(),
                    kind: PromptKind::KeyManual(draft),
                }
            }
            KeyCode::Enter => match keys.get(sel).cloned() {
                Some(key) => self.select_key(draft, key),
                None => {
                    self.modal = Modal::KeyPicker {
                        draft,
                        dir,
                        keys,
                        sel,
                    }
                }
            },
            _ => {
                self.modal = Modal::KeyPicker {
                    draft,
                    dir,
                    keys,
                    sel,
                }
            }
        }
    }

    fn select_key(&mut self, mut draft: Box<Draft>, key: KeyInfo) {
        let enc = key.encrypted;
        draft.key = Some(key);
        match enc {
            Encrypted::Yes => self.modal = Modal::Secret {
                title:
                    "This key is protected: enter its passphrase (stored encrypted in the vault)"
                        .into(),
                input: String::new(),
                draft,
                kind: SecretKind::KeyPassphrase { required: true },
            },
            Encrypted::Unknown => {
                self.modal = Modal::Secret {
                    title: "Key passphrase (leave empty if the key has none)".into(),
                    input: String::new(),
                    draft,
                    kind: SecretKind::KeyPassphrase { required: false },
                }
            }
            Encrypted::No => {
                self.notify("this key has NO passphrase: anyone who obtains the file can log in. Consider protecting it (ssh-keygen -p).", true);
                self.finish_draft(*draft);
            }
        }
    }

    pub fn secret_key(
        &mut self,
        k: KeyEvent,
        title: String,
        mut input: String,
        mut draft: Box<Draft>,
        kind: SecretKind,
    ) {
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Backspace => {
                input.pop();
                self.modal = Modal::Secret {
                    title,
                    input,
                    draft,
                    kind,
                };
            }
            KeyCode::Char(c) => {
                input.push(c);
                self.modal = Modal::Secret {
                    title,
                    input,
                    draft,
                    kind,
                };
            }
            KeyCode::Enter => {
                let needed = matches!(
                    kind,
                    SecretKind::Password | SecretKind::KeyPassphrase { required: true }
                );
                if needed && input.is_empty() {
                    self.notify("this value cannot be empty", true);
                    self.modal = Modal::Secret {
                        title,
                        input,
                        draft,
                        kind,
                    };
                    return;
                }
                draft.secret = input;
                self.finish_draft(*draft);
            }
            _ => {
                self.modal = Modal::Secret {
                    title,
                    input,
                    draft,
                    kind,
                }
            }
        }
    }

    pub fn key_prompt(&mut self, kind: PromptKind, input: String) {
        match kind {
            PromptKind::KeyFolder(draft) => self.open_key_picker(draft, input),
            PromptKind::KeyManual(draft) => match keyscan::inspect(&keyscan::expand_home(&input)) {
                Some(key) => self.select_key(draft, key),
                None => {
                    self.notify("that file is not a readable SSH private key", true);
                    let dir = keyscan::default_dir()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "~/.ssh".into());
                    self.open_key_picker(draft, dir);
                }
            },
            _ => {}
        }
    }

    fn finish_draft(&mut self, d: Draft) {
        let (auth, cred, pass) = match (d.kind, &d.key) {
            (AuthKind::Agent, _) => ("agent", String::new(), String::new()),
            (AuthKind::Key, Some(k)) => (
                "key",
                k.path.to_string_lossy().into_owned(),
                d.secret.clone(),
            ),
            (AuthKind::Key, None) => {
                self.notify("no key selected", true);
                return;
            }
            (AuthKind::Password, _) => ("password", d.secret.clone(), String::new()),
        };
        let vals = FormValues {
            name: &d.name,
            host: &d.host,
            user: &d.user,
            port: &d.port,
            auth,
            credential: &cred,
            passphrase: &pass,
            group: &d.group,
        };
        let mut n = match util::build_server(&vals) {
            Ok(n) => n,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        // A matching OpenSSH certificate next to the key is used automatically.
        if let (
            Some(k),
            Auth::Key {
                path,
                passphrase_secret,
            },
        ) = (&d.key, n.server.auth.clone())
        {
            if let Some(cert) = &k.cert {
                n.server.auth = Auth::Certificate {
                    key_path: path,
                    cert_path: cert.to_string_lossy().into_owned(),
                    passphrase_secret,
                };
                self.notify(
                    "a certificate was found next to the key and will be used",
                    false,
                );
            }
        }
        if n.secrets.is_empty() || self.vault.is_some() {
            self.save_new_server(n);
            return;
        }
        if self.try_auto_unlock() {
            self.save_new_server(n);
            return;
        }
        let create = !Vault::exists(&self.paths.vault_file());
        self.modal = Modal::Passphrase {
            create,
            input: String::new(),
            pending: Pending::Save(Box::new(n)),
        };
    }
}
