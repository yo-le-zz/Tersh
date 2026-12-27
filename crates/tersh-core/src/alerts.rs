//! Threshold alerts evaluated on derived metrics.

use crate::metrics::{Derived, Snapshot};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Cpu,
    Memory,
    Disk,
    Temperature,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertRule {
    pub metric: Metric,
    pub threshold: f64,
    /// The value must stay above the threshold this long before alerting.
    #[serde(default)]
    pub for_secs: u64,
    /// Limit the rule to one server group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Critical alerts are labelled as such (warning otherwise).
    #[serde(default)]
    pub critical: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookKind {
    Slack,
    Discord,
    Ntfy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Webhook {
    pub kind: HookKind,
    pub url: String,
}

impl Webhook {
    /// Body and content type of the notification.
    pub fn payload(&self, text: &str) -> (&'static str, String) {
        match self.kind {
            HookKind::Slack => (
                "application/json",
                serde_json::json!({ "text": text }).to_string(),
            ),
            // No mention may be triggered by a server name.
            HookKind::Discord => (
                "application/json",
                serde_json::json!({ "content": text, "allowed_mentions": { "parse": [] } })
                    .to_string(),
            ),
            HookKind::Ntfy => ("text/plain", text.to_string()),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct State {
    since: Option<u64>,
    firing: bool,
    acked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The alert and whether its rule is critical.
    Fired(Alert, bool),
    Resolved(Metric),
}

/// Remembers what is firing, so that each problem is reported once.
#[derive(Debug, Default)]
pub struct Engine {
    states: std::collections::HashMap<(String, usize), State>,
    silenced: std::collections::HashMap<String, u64>,
}

impl Engine {
    pub fn update(
        &mut self,
        server: &str,
        group: Option<&str>,
        rules: &[AlertRule],
        d: &Derived,
        s: &Snapshot,
        now: u64,
    ) -> Vec<Change> {
        let silenced = self.silenced.get(server).is_some_and(|until| now < *until);
        let mut out = Vec::new();
        for (i, r) in rules.iter().enumerate() {
            if r.group.as_deref().is_some_and(|g| Some(g) != group) {
                continue;
            }
            let st = self.states.entry((server.to_string(), i)).or_default();
            match evaluate(std::slice::from_ref(r), d, s).pop() {
                Some(a) => {
                    let since = *st.since.get_or_insert(now);
                    if !st.firing && now.saturating_sub(since) >= r.for_secs {
                        st.firing = true;
                        if !silenced && !st.acked {
                            out.push(Change::Fired(a, r.critical));
                        }
                    }
                }
                None => {
                    if st.firing && !silenced {
                        out.push(Change::Resolved(r.metric));
                    }
                    *st = State::default();
                }
            }
        }
        out
    }

    /// Mutes a server until `until`.
    pub fn silence(&mut self, server: &str, until: u64) {
        self.silenced.insert(server.to_string(), until);
    }

    /// Acknowledges everything firing: nothing repeats until it has resolved.
    pub fn acknowledge(&mut self) -> usize {
        let mut n = 0;
        for st in self.states.values_mut().filter(|s| s.firing && !s.acked) {
            st.acked = true;
            n += 1;
        }
        n
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub metric: Metric,
    pub value: f64,
    pub threshold: f64,
}

/// Unavailable metrics never trigger anything.
pub fn evaluate(rules: &[AlertRule], d: &Derived, s: &Snapshot) -> Vec<Alert> {
    rules
        .iter()
        .filter_map(|r| {
            let v = match r.metric {
                Metric::Cpu => d.cpu_pct,
                Metric::Memory => d.mem_used_pct,
                Metric::Disk => s.disk_used_pct.map(f64::from),
                Metric::Temperature => s.temp_c,
            }?;
            (v >= r.threshold).then_some(Alert {
                metric: r.metric,
                value: v,
                threshold: r.threshold,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_only_on_available_metrics() {
        let rules = [
            AlertRule {
                metric: Metric::Cpu,
                threshold: 90.0,
                for_secs: 0,
                group: None,
                critical: false,
            },
            AlertRule {
                metric: Metric::Temperature,
                threshold: 80.0,
                for_secs: 0,
                group: None,
                critical: false,
            },
        ];
        let d = Derived {
            cpu_pct: Some(95.0),
            ..Default::default()
        };
        let a = evaluate(&rules, &d, &Snapshot::default());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].metric, Metric::Cpu);
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn fires_once_after_the_delay_then_resolves() {
        let rules = [AlertRule {
            metric: Metric::Cpu,
            threshold: 90.0,
            for_secs: 60,
            group: None,
            critical: false,
        }];
        let mut e = Engine::default();
        let mut step = |cpu: f64, now| {
            let d = Derived {
                cpu_pct: Some(cpu),
                ..Default::default()
            };
            e.update("s", None, &rules, &d, &Snapshot::default(), now)
        };
        assert!(step(95.0, 0).is_empty());
        assert!(matches!(step(95.0, 60)[..], [Change::Fired(..)]));
        assert!(step(99.0, 90).is_empty());
        assert_eq!(step(5.0, 120), [Change::Resolved(Metric::Cpu)]);
    }
}
