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
            },
            AlertRule {
                metric: Metric::Temperature,
                threshold: 80.0,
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
