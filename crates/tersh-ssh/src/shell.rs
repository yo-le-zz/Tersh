//! Interactive shell driven through channels so a UI can own both ends.

use crate::{Session, SshError};
use russh::ChannelMsg;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

#[derive(Debug)]
pub enum ShellCmd {
    Data(Vec<u8>),
    Resize(u16, u16),
    Close,
}

#[derive(Debug)]
pub enum ShellEvent {
    Data(Vec<u8>),
    Closed,
}

impl Session {
    /// Starts a PTY shell and returns its command sender and event receiver.
    pub async fn start_shell(
        &self,
        cols: u16,
        rows: u16,
    ) -> Result<(UnboundedSender<ShellCmd>, UnboundedReceiver<ShellEvent>), SshError> {
        let mut ch = self.open_shell(cols as u32, rows as u32).await?;
        let (cmd_tx, mut cmd_rx) = unbounded_channel::<ShellCmd>();
        let (ev_tx, ev_rx) = unbounded_channel::<ShellEvent>();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    msg = ch.wait() => match msg {
                        Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                            if ev_tx.send(ShellEvent::Data(data.to_vec())).is_err() { break; }
                        }
                        Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                            // The receiver may be gone already; nothing more to do either way.
                            let _ = ev_tx.send(ShellEvent::Closed);
                            break;
                        }
                        _ => {}
                    },
                    cmd = cmd_rx.recv() => match cmd {
                        Some(ShellCmd::Data(b)) => {
                            if ch.data(&b[..]).await.is_err() { let _ = ev_tx.send(ShellEvent::Closed); break; }
                        }
                        Some(ShellCmd::Resize(c, r)) => {
                            // A failed resize is cosmetic; the shell keeps working.
                            let _ = ch.window_change(c as u32, r as u32, 0, 0).await;
                        }
                        Some(ShellCmd::Close) | None => { let _ = ch.close().await; break; }
                    }
                }
            }
        });
        Ok((cmd_tx, ev_rx))
    }
}
