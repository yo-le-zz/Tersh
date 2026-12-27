//! Runbooks (a list of commands run on many servers) and their schedule.

use crate::admin::is_dangerous;
use crate::model::{Server, Workspace};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

fn four() -> usize {
    4
}
fn yes() -> bool {
    true
}
fn minute() -> u64 {
    60
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub run: String,
    #[serde(default = "minute")]
    pub timeout: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runbook {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Servers handled at the same time.
    #[serde(default = "four")]
    pub concurrency: usize,
    #[serde(default = "yes")]
    pub stop_on_error: bool,
    pub steps: Vec<Step>,
}

impl Runbook {
    pub fn from_toml(s: &str) -> Result<Self> {
        let r: Runbook = toml::from_str(s).map_err(|e| Error::Invalid(format!("runbook: {e}")))?;
        let bad = |m: &str| Err(Error::Invalid(format!("runbook: {m}")));
        if r.name.trim().is_empty() {
            return bad("name is empty");
        }
        if r.steps.is_empty() || r.steps.len() > 50 {
            return bad("needs 1 to 50 steps");
        }
        if !(1..=32).contains(&r.concurrency) {
            return bad("concurrency must be 1 to 32");
        }
        if r.steps.iter().any(|s| {
            s.run.trim().is_empty() || s.run.len() > 8192 || !(1..=3600).contains(&s.timeout)
        }) {
            return bad("each step needs a command (8192 bytes max) and a timeout of 1 to 3600 s");
        }
        Ok(r)
    }

    /// Commands that must be confirmed, and can never run on a schedule.
    pub fn dangerous(&self) -> Vec<&str> {
        self.steps
            .iter()
            .filter(|s| is_dangerous(&s.run))
            .map(|s| s.run.as_str())
            .collect()
    }
}

/// `all`, `group:NAME`, `workspace:NAME` or `server:NAME`.
pub fn targets(target: &str, server: &Server, workspaces: &[Workspace]) -> bool {
    match target.split_once(':') {
        None => target == "all",
        Some(("group", g)) => server.group.as_deref() == Some(g),
        Some(("server", n)) => server.name == n,
        Some(("workspace", w)) => workspaces
            .iter()
            .any(|x| x.name == w && x.servers.contains(&server.id)),
        Some(_) => false,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub server: String,
    pub step: String,
    pub ok: bool,
    pub code: Option<u32>,
    pub millis: u64,
    pub output: String,
}

fn csv_field(s: &str) -> String {
    // A spreadsheet must not execute server output as a formula.
    let guard = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", s.replace('"', "\"\""))
}

pub fn to_csv(rows: &[Row]) -> String {
    let mut out = String::from("server,step,ok,code,millis,output\n");
    for r in rows {
        let code = r.code.map(|c| c.to_string()).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{code},{},{}\n",
            csv_field(&r.server),
            csv_field(&r.step),
            r.ok,
            r.millis,
            csv_field(&r.output)
        ));
    }
    out
}

/// A runbook run again and again while Tersh is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub runbook: String,
    pub target: String,
    /// `15m`, `2h` or `daily@07:30` (UTC).
    pub every: String,
}

#[derive(Debug, PartialEq)]
enum When {
    Every(u64),
    Daily(u64),
}

fn when(s: &str) -> Option<When> {
    if let Some(t) = s.strip_prefix("daily@") {
        let (h, m) = t.split_once(':')?;
        let (h, m): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
        return (h < 24 && m < 60).then_some(When::Daily(h * 3600 + m * 60));
    }
    let unit = match s.chars().last()? {
        'm' => 60,
        'h' => 3600,
        _ => return None,
    };
    let n: u64 = s[..s.len() - 1].parse().ok()?;
    (1..=10_000).contains(&n).then_some(When::Every(n * unit))
}

impl Task {
    pub fn is_valid(&self) -> bool {
        when(&self.every).is_some()
    }

    /// `since` is when the task last ran, or when Tersh started watching it.
    pub fn due(&self, since: u64, now: u64) -> bool {
        match when(&self.every) {
            Some(When::Every(secs)) => now.saturating_sub(since) >= secs,
            Some(When::Daily(at)) => {
                let slot = now - now % 86_400 + at;
                now >= slot && since < slot
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_flags_dangerous_steps() {
        let r = Runbook::from_toml(
            "name='x'\n[[steps]]\nname='a'\nrun='uptime'\n[[steps]]\nname='b'\nrun='rm -rf /tmp/x'",
        )
        .unwrap();
        assert_eq!((r.concurrency, r.stop_on_error), (4, true));
        assert_eq!(r.dangerous(), ["rm -rf /tmp/x"]);
        assert!(Runbook::from_toml("name='x'\nsteps=[]").is_err());
    }

    #[test]
    fn schedules() {
        let t = |every: &str| Task {
            runbook: "r".into(),
            target: "all".into(),
            every: every.into(),
        };
        assert!(t("5m").due(0, 300) && !t("5m").due(0, 299));
        let day = 86_400 * 10;
        assert!(t("daily@01:00").due(day, day + 3600));
        assert!(!t("daily@01:00").due(day + 3600, day + 7200));
        assert!(!t("soon").is_valid() && !t("0m").is_valid() && !t("é").is_valid());
    }

    #[test]
    fn csv_neutralises_formulas() {
        let row = Row {
            server: "s".into(),
            step: "=cmd".into(),
            ok: true,
            code: Some(0),
            millis: 1,
            output: "a\"b".into(),
        };
        assert!(to_csv(&[row]).contains("\"'=cmd\",true,0,1,\"a\"\"b\""));
    }
}
