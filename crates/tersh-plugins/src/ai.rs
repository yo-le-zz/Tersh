//! AI chat: talk to an OpenAI-compatible endpoint (OpenAI, Ollama, LM Studio,
//! OpenRouter...) or to Anthropic, from inside Tersh.
//!
//! Settings and the API key live in this plugin's encrypted vault. Requests are
//! made by Tersh itself (permission `network`). The plugin only suggests
//! commands: nothing the model says is ever executed.

use crate::common::{register, server_of, StaticUi};
use crate::sdk::{self, Event, Host};
use serde_json::{json, Value};
use std::time::Duration;

const SYSTEM: &str = "You are an experienced Linux and DevOps assistant embedded in Tersh, a terminal control center for servers. \
Be concise and practical. When you suggest commands, explain what they do and warn about risks. You cannot run anything: the user runs commands themselves.";

pub fn ui() -> StaticUi {
    StaticUi::commands(&[
        ("chat", "Chat with the AI"),
        ("server", "Ask the AI about the active server"),
        ("setup", "Set up the AI provider and API key"),
        ("forget", "Forget the current conversation"),
    ])
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

pub fn defaults(provider: &str) -> (&'static str, &'static str) {
    match provider {
        "anthropic" => ("https://api.anthropic.com/v1", "claude-sonnet-4-5"),
        "ollama" => ("http://localhost:11434/v1", "llama3.1"),
        _ => ("https://api.openai.com/v1", "gpt-4o-mini"),
    }
}

/// (url, headers, body) for one chat turn. Pure, tested.
pub fn build_request(
    cfg: &Config,
    system: &str,
    messages: &[(String, String)],
) -> (String, Vec<(String, String)>, String) {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|(r, c)| json!({ "role": r, "content": c }))
        .collect();
    let base = cfg.base_url.trim_end_matches('/');
    if cfg.provider == "anthropic" {
        let body =
            json!({ "model": cfg.model, "max_tokens": 1024, "system": system, "messages": msgs });
        (
            format!("{base}/messages"),
            vec![
                ("x-api-key".into(), cfg.api_key.clone()),
                ("anthropic-version".into(), "2023-06-01".into()),
                ("content-type".into(), "application/json".into()),
            ],
            body.to_string(),
        )
    } else {
        let mut all = vec![json!({ "role": "system", "content": system })];
        all.extend(msgs);
        let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
        if !cfg.api_key.is_empty() {
            headers.push(("authorization".into(), format!("Bearer {}", cfg.api_key)));
        }
        (
            format!("{base}/chat/completions"),
            headers,
            json!({ "model": cfg.model, "messages": all }).to_string(),
        )
    }
}

/// Extracts the answer (or the provider's error message). Pure, tested.
pub fn parse_response(provider: &str, status: u16, body: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let answer = if provider == "anthropic" {
        v["content"].as_array().map(|a| {
            a.iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
    } else {
        v["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_string)
    };
    match answer {
        Some(a) if (200..300).contains(&status) && !a.trim().is_empty() => Ok(a),
        _ => {
            let msg = v["error"]["message"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| body.chars().take(200).collect());
            Err(format!("HTTP {status}: {msg}"))
        }
    }
}

fn load(h: &mut Host) -> Result<Option<Config>, String> {
    let get = |h: &mut Host, k: &str| h.vault_get(k);
    let Some(provider) = get(h, "provider")? else {
        return Ok(None);
    };
    Ok(Some(Config {
        provider,
        base_url: get(h, "base_url")?.unwrap_or_default(),
        model: get(h, "model")?.unwrap_or_default(),
        api_key: get(h, "api_key")?.unwrap_or_default(),
    }))
}

fn setup(h: &mut Host) -> Result<Option<Config>, String> {
    let Some(p) = h.ask(
        "Provider: openai (also LM Studio, OpenRouter...), anthropic or ollama",
        "openai",
        false,
    )?
    else {
        return Ok(None);
    };
    let p = p.trim().to_lowercase();
    if !["openai", "anthropic", "ollama"].contains(&p.as_str()) {
        h.notify("Unknown provider: use openai, anthropic or ollama");
        return Ok(None);
    }
    let (url, model) = defaults(&p);
    let Some(base_url) = h.ask("API base URL", url, false)? else {
        return Ok(None);
    };
    let Some(model) = h.ask("Model name", model, false)? else {
        return Ok(None);
    };
    let key = if p == "ollama" {
        String::new()
    } else {
        h.ask(
            "API key (stored encrypted in this plugin's vault)",
            "",
            true,
        )?
        .unwrap_or_default()
    };
    let provider = if p == "ollama" {
        "openai".to_string()
    } else {
        p
    };
    for (k, v) in [
        ("provider", &provider),
        ("base_url", &base_url),
        ("model", &model),
        ("api_key", &key),
    ] {
        h.vault_set(k, v)?;
    }
    h.notify("AI provider saved");
    Ok(Some(Config {
        provider,
        base_url,
        model,
        api_key: key,
    }))
}

fn config(h: &mut Host) -> Result<Option<Config>, String> {
    match load(h) {
        Ok(Some(c)) => Ok(Some(c)),
        Ok(None) => {
            h.notify("No AI provider yet: set one up first");
            setup(h)
        }
        Err(e) if e == "closed" => Err(e),
        Err(e) => {
            h.notify(&format!("AI: {e}"));
            Ok(None)
        }
    }
}

fn turn(
    h: &mut Host,
    cfg: &Config,
    system: &str,
    history: &[(String, String)],
) -> Result<String, String> {
    let (url, headers, body) = build_request(cfg, system, history);
    let hdr: Vec<(&str, &str)> = headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let (status, text) = h.http("POST", &url, &hdr, Some(&body), 180)?;
    parse_response(&cfg.provider, status, &text)
}

fn chat(
    h: &mut Host,
    cfg: &Config,
    history: &mut Vec<(String, String)>,
    system: &str,
    first: Option<String>,
) -> Result<(), String> {
    let mut next = first;
    loop {
        let q = match next.take() {
            Some(q) => q,
            None => match h.ask("You (empty to end the chat)", "", false)? {
                Some(q) => q,
                None => return Ok(()),
            },
        };
        history.push(("user".into(), q.clone()));
        if history.len() > 20 {
            history.drain(..history.len() - 20);
        }
        match turn(h, cfg, system, history) {
            Ok(a) => {
                history.push(("assistant".into(), a.clone()));
                h.show_text(&format!("AI ({})", cfg.model), &format!("You: {q}\n\n{a}"));
            }
            Err(e) if e == "closed" => return Err(e),
            Err(e) => {
                history.pop();
                h.notify(&format!("AI error: {e}"));
                return Ok(());
            }
        }
    }
}

const CONTEXT: &str = "uptime; echo; free -h; echo; df -hP | head -n 12; echo; systemctl --failed --no-pager 2>&1 | head -n 12; echo; journalctl -p err -n 15 --no-pager 2>&1 | tail -n 15";

fn about_server(h: &mut Host, cfg: &Config, ev: &Event) -> Result<(), String> {
    let Some((id, name)) = server_of(ev) else {
        h.notify("Connect to a server first");
        return Ok(());
    };
    let consent = h.ask(&format!("This sends a status report of '{name}' (load, memory, disks, failed services, recent errors; no secrets) to {}. Type yes to continue", cfg.base_url), "", false)?;
    if consent.as_deref().map(str::to_lowercase).as_deref() != Some("yes") {
        return Ok(());
    }
    let report = match h.exec(&id, CONTEXT) {
        Ok(r) => r.combined(),
        Err(e) if e == "closed" => return Err(e),
        Err(e) => {
            h.notify(&format!("cannot read the server status: {e}"));
            return Ok(());
        }
    };
    let metrics = h
        .get_metrics(&id)
        .map(|m| m.to_string())
        .unwrap_or_default();
    let Some(q) = h.ask(
        "Your question",
        "Is anything wrong with this server? What should I check first?",
        false,
    )?
    else {
        return Ok(());
    };
    let first = format!(
        "Server: {name}\n\nStatus report:\n{}\n\nLive metrics (JSON): {}\n\nQuestion: {q}",
        report.chars().take(6000).collect::<String>(),
        metrics.chars().take(1500).collect::<String>()
    );
    let mut history = Vec::new();
    chat(h, cfg, &mut history, SYSTEM, Some(first))
}

pub fn run() -> Result<(), String> {
    let mut h = sdk::connect("ai-chat")?;
    register(&mut h, &ui())?;
    let mut history: Vec<(String, String)> = Vec::new();
    loop {
        let Some(ev) = h.next_event(Duration::from_secs(3600))? else {
            continue;
        };
        if ev.name != "command" {
            continue;
        }
        match ev.data["name"].as_str().unwrap_or("") {
            "setup" => {
                setup(&mut h)?;
            }
            "forget" => {
                history.clear();
                h.notify("Conversation cleared");
            }
            "chat" => {
                if let Some(cfg) = config(&mut h)? {
                    chat(&mut h, &cfg, &mut history, SYSTEM, None)?;
                }
            }
            "server" => {
                if let Some(cfg) = config(&mut h)? {
                    about_server(&mut h, &cfg, &ev)?;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(provider: &str) -> Config {
        let (u, m) = defaults(provider);
        Config {
            provider: provider.into(),
            base_url: u.into(),
            model: m.into(),
            api_key: "k".into(),
        }
    }

    #[test]
    fn openai_request_shape() {
        let (url, headers, body) =
            build_request(&cfg("openai"), "sys", &[("user".into(), "hi".into())]);
        assert_eq!(url, "https://api.openai.com/v1/chat/completions");
        assert!(headers
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer k"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["content"], "hi");
    }

    #[test]
    fn local_provider_sends_no_key_header() {
        let mut c = cfg("ollama");
        c.provider = "openai".into();
        c.api_key.clear();
        let (_, headers, _) = build_request(&c, "s", &[]);
        assert!(!headers.iter().any(|(k, _)| k == "authorization"));
    }

    #[test]
    fn anthropic_request_shape() {
        let mut c = cfg("anthropic");
        c.base_url = "https://api.anthropic.com/v1/".into();
        let (url, headers, body) = build_request(&c, "sys", &[("user".into(), "hi".into())]);
        assert_eq!(url, "https://api.anthropic.com/v1/messages");
        assert!(headers.iter().any(|(k, v)| k == "x-api-key" && v == "k"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(b["system"], "sys");
        assert_eq!(b["messages"][0]["role"], "user");
    }

    #[test]
    fn parses_answers_and_errors() {
        assert_eq!(
            parse_response(
                "openai",
                200,
                r#"{"choices":[{"message":{"content":"yo"}}]}"#
            )
            .unwrap(),
            "yo"
        );
        assert_eq!(
            parse_response(
                "anthropic",
                200,
                r#"{"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}"#
            )
            .unwrap(),
            "ab"
        );
        let e = parse_response("openai", 401, r#"{"error":{"message":"bad key"}}"#).unwrap_err();
        assert!(e.contains("401") && e.contains("bad key"));
        assert!(parse_response("openai", 200, "not json").is_err());
    }
}
