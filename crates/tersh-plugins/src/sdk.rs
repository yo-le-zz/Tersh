//! Tiny synchronous SDK for Tersh plugins: JSON lines over stdin/stdout.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

pub const API: &str = ">=1.0.0,<2.0.0";

#[derive(Debug, Clone)]
pub struct Event {
    pub name: String,
    pub data: Value,
}

enum Incoming {
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
    Event(Event),
}

pub struct Host {
    rx: Receiver<Incoming>,
    next: u64,
    events: VecDeque<Event>,
}

#[derive(Debug, Clone, Default)]
pub struct ExecResult {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i64>,
}

impl ExecResult {
    pub fn combined(&self) -> String {
        if self.stderr.trim().is_empty() {
            self.stdout.clone()
        } else {
            format!("{}\n{}", self.stdout, self.stderr)
        }
    }
}

/// Quotes a value for a POSIX shell.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn parse(line: &str) -> Option<Incoming> {
    let v: Value = serde_json::from_str(line).ok()?;
    let id = v.get("id").and_then(Value::as_u64).unwrap_or(0);
    match v.get("type")?.as_str()? {
        "ok" => Some(Incoming::Reply {
            id,
            result: Ok(v.get("data").cloned().unwrap_or(Value::Null)),
        }),
        "error" => Some(Incoming::Reply {
            id,
            result: Err(v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("error")
                .to_string()),
        }),
        "event" => Some(Incoming::Event(Event {
            name: v.get("name")?.as_str()?.to_string(),
            data: v.get("data").cloned().unwrap_or(Value::Null),
        })),
        _ => None,
    }
}

/// Starts the reader thread and performs the `hello` handshake.
pub fn connect(plugin_id: &str) -> Result<Host, String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if let Some(m) = parse(&line) {
                if tx.send(m).is_err() {
                    break;
                }
            }
        }
    });
    let mut h = Host {
        rx,
        next: 1,
        events: VecDeque::new(),
    };
    h.call("hello", json!({ "plugin": plugin_id, "api": API }))?;
    Ok(h)
}

impl Host {
    fn send(&self, id: u64, ty: &str, fields: Value) -> Result<(), String> {
        let mut obj = match fields {
            Value::Object(m) => m,
            _ => serde_json::Map::new(),
        };
        obj.insert("id".into(), json!(id));
        obj.insert("type".into(), json!(ty));
        let line = serde_json::to_string(&Value::Object(obj)).map_err(|e| e.to_string())?;
        let mut out = std::io::stdout().lock();
        writeln!(out, "{line}").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())
    }

    /// Sends a request and waits (at most 60 s) for its reply. Events received meanwhile are queued.
    pub fn call(&mut self, ty: &str, fields: Value) -> Result<Value, String> {
        self.call_with(ty, fields, Duration::from_secs(60))
    }

    /// Like `call` with a custom wait, for dialogs and slow HTTP requests.
    pub fn call_with(&mut self, ty: &str, fields: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(id, ty, fields)?;
        loop {
            match self.rx.recv_timeout(wait) {
                Ok(Incoming::Reply { id: rid, result }) if rid == id => return result,
                Ok(Incoming::Reply { .. }) => {}
                Ok(Incoming::Event(e)) => self.events.push_back(e),
                Err(RecvTimeoutError::Timeout) => return Err("Tersh did not answer in time".into()),
                Err(RecvTimeoutError::Disconnected) => return Err("closed".into()),
            }
        }
    }

    /// Waits up to `timeout` for the next event. `Err` means Tersh closed the connection.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<Event>, String> {
        if let Some(e) = self.events.pop_front() {
            return Ok(Some(e));
        }
        loop {
            match self.rx.recv_timeout(timeout) {
                Ok(Incoming::Event(e)) => return Ok(Some(e)),
                Ok(Incoming::Reply { .. }) => continue,
                Err(RecvTimeoutError::Timeout) => return Ok(None),
                Err(RecvTimeoutError::Disconnected) => return Err("closed".into()),
            }
        }
    }

    pub fn notify(&mut self, text: &str) {
        let _ = self.call("notify", json!({ "text": text }));
    }

    /// Shows a dialog and returns when the user closes it.
    pub fn show_text(&mut self, title: &str, text: &str) {
        let body = if text.trim().is_empty() {
            "(no output)"
        } else {
            text
        };
        if let Err(e) = self.call_with(
            "show_text",
            json!({ "title": title, "text": body }),
            Duration::from_secs(1000),
        ) {
            if e != "closed" {
                self.notify(&format!("{title}: {e}"));
            }
        }
    }

    /// Asks the user for a line of text. `Ok(None)` when cancelled or empty.
    pub fn ask(
        &mut self,
        title: &str,
        default: &str,
        secret: bool,
    ) -> Result<Option<String>, String> {
        let v = self.call_with(
            "ask_user",
            json!({ "title": title, "default": default, "secret": secret }),
            Duration::from_secs(1000),
        )?;
        Ok(v["text"]
            .as_str()
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty()))
    }

    /// HTTP request made by Tersh (needs the `network` permission). Returns (status, body).
    pub fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
        timeout_secs: u64,
    ) -> Result<(u16, String), String> {
        let h: serde_json::Map<String, Value> = headers
            .iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        let v = self.call_with(
            "http_request",
            json!({ "method": method, "url": url, "headers": h, "body": body, "timeout_secs": timeout_secs }),
            Duration::from_secs(timeout_secs + 40),
        )?;
        Ok((
            v["status"].as_u64().unwrap_or(0) as u16,
            v["body"].as_str().unwrap_or("").to_string(),
        ))
    }

    pub fn vault_get(&mut self, key: &str) -> Result<Option<String>, String> {
        Ok(self.call("vault_get", json!({ "key": key }))?["value"]
            .as_str()
            .map(str::to_string))
    }

    pub fn vault_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.call("vault_set", json!({ "key": key, "value": value }))
            .map(|_| ())
    }

    pub fn vault_delete(&mut self, key: &str) -> Result<(), String> {
        self.call("vault_delete", json!({ "key": key })).map(|_| ())
    }

    /// (server id, server name) of the active connected server, if any.
    pub fn active_server(&mut self) -> Result<Option<(String, String)>, String> {
        let v = self.call("active_server", json!({}))?;
        Ok(v["server_id"].as_str().map(|id| {
            (
                id.to_string(),
                v["server_name"].as_str().unwrap_or("server").to_string(),
            )
        }))
    }

    pub fn exec(&mut self, server_id: &str, command: &str) -> Result<ExecResult, String> {
        let v = self.call(
            "exec",
            json!({ "server_id": server_id, "command": command }),
        )?;
        Ok(ExecResult {
            stdout: v["stdout"].as_str().unwrap_or("").to_string(),
            stderr: v["stderr"].as_str().unwrap_or("").to_string(),
            code: v["code"].as_i64(),
        })
    }

    pub fn list_servers(&mut self) -> Result<Vec<Value>, String> {
        Ok(self
            .call("list_servers", json!({}))?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    pub fn get_metrics(&mut self, server_id: &str) -> Result<Value, String> {
        self.call("get_metrics", json!({ "server_id": server_id }))
    }
}

/// Runs `f`, turning a "closed" error (Tersh quit) into a clean exit.
pub fn finish(r: Result<(), String>) -> Result<(), String> {
    match r {
        Err(e) if e == "closed" => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replies_and_events() {
        assert!(matches!(
            parse(r#"{"id":3,"type":"ok","data":{"a":1}}"#),
            Some(Incoming::Reply {
                id: 3,
                result: Ok(_)
            })
        ));
        assert!(matches!(
            parse(r#"{"id":4,"type":"error","message":"no"}"#),
            Some(Incoming::Reply {
                id: 4,
                result: Err(_)
            })
        ));
        match parse(r#"{"id":0,"type":"event","name":"command","data":{"name":"x"}}"#) {
            Some(Incoming::Event(e)) => assert_eq!(e.name, "command"),
            _ => panic!("expected an event"),
        }
        assert!(parse("garbage").is_none());
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
