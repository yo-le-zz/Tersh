//! LAN discovery of Tersh agents and one-step server creation from a result.

use crate::app::{App, Ev, Modal, PromptKind};
use crate::auth::{AuthKind, Draft};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::time::Duration;
use tersh_core::discovery::{self, Device};
use tersh_core::model::{Auth, Server};

impl App {
    /// Scans the LAN (broadcast) or, with `subnet`, every host of that network.
    pub fn start_discovery(&mut self, subnet: Option<String>) {
        let targets = match &subnet {
            Some(c) => match discovery::sweep_targets(c) {
                Ok(t) => t,
                Err(e) => {
                    self.notify(e.to_string(), true);
                    return;
                }
            },
            None => discovery::broadcast_targets(),
        };
        self.modal = Modal::Devices {
            devices: Vec::new(),
            sel: 0,
            scanning: true,
        };
        let tx = self.tx();
        self.rt.spawn_blocking(move || {
            let found = discovery::probe(&targets, Duration::from_secs(3));
            let _ = tx.send(Ev::Devices(found));
        });
    }

    pub fn on_devices(&mut self, found: Vec<Device>) {
        for d in &found {
            if !d.info.hostkey.is_empty() {
                self.announced.insert(
                    (d.addr.to_string(), d.info.ssh_port),
                    d.info.hostkey.clone(),
                );
            }
        }
        if let Modal::Devices {
            devices,
            scanning,
            sel,
        } = &mut self.modal
        {
            *devices = found;
            *scanning = false;
            *sel = 0;
        }
    }

    pub fn already_added(&self, d: &Device) -> bool {
        let ip = d.addr.to_string();
        self.inventory
            .servers
            .iter()
            .any(|s| s.host == ip || s.host == d.info.name)
    }

    fn draft_for(&self, d: &Device) -> Draft {
        Draft {
            name: d.info.name.clone(),
            host: d.addr.to_string(),
            user: std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .unwrap_or_default(),
            port: d.info.ssh_port.to_string(),
            group: "discovered".into(),
            kind: AuthKind::Agent,
            key: None,
            secret: String::new(),
        }
    }

    pub fn devices_key(
        &mut self,
        k: KeyEvent,
        devices: Vec<Device>,
        mut sel: usize,
        scanning: bool,
    ) {
        let reopen = |app: &mut App, devices: Vec<Device>, sel: usize| {
            app.modal = Modal::Devices {
                devices,
                sel,
                scanning,
            }
        };
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Down | KeyCode::Char('j') => {
                sel = (sel + 1).min(devices.len().saturating_sub(1));
                reopen(self, devices, sel);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                sel = sel.saturating_sub(1);
                reopen(self, devices, sel);
            }
            KeyCode::Char('r') => self.start_discovery(None),
            KeyCode::Char('s') => {
                self.modal = Modal::Prompt {
                    title: "Network to scan (e.g. 192.168.1.0/24)".into(),
                    input: String::new(),
                    kind: PromptKind::ScanSubnet,
                }
            }
            KeyCode::Char('A') => {
                let mut added = 0;
                let todo: Vec<&Device> =
                    devices.iter().filter(|d| !self.already_added(d)).collect();
                for d in todo {
                    let mut s = Server::new(
                        &d.info.name,
                        &d.addr.to_string(),
                        &std::env::var("USER")
                            .or_else(|_| std::env::var("USERNAME"))
                            .unwrap_or_else(|_| "root".into()),
                        Auth::Agent,
                    );
                    s.port = d.info.ssh_port;
                    s.group = Some("discovered".into());
                    if self.inventory.add(s).is_ok() {
                        added += 1;
                    }
                }
                self.save_inventory();
                self.notify(
                    format!(
                        "{added} discovered servers added (SSH agent auth; edit them to use a key)"
                    ),
                    false,
                );
            }
            KeyCode::Enter => match devices.get(sel) {
                Some(d) => {
                    let draft = self.draft_for(d);
                    self.modal = Modal::AuthChoice {
                        draft: Box::new(draft),
                        sel: 0,
                    };
                }
                None => reopen(self, devices, sel),
            },
            _ => reopen(self, devices, sel),
        }
    }
}
