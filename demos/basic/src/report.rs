// @relation(SPH-STK-043, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The summary that the demonstration prints.

use hs_sophron_host::{LogRecord, RunReport};
use std::collections::BTreeMap;

/// The statistics of one diagnostic label.
#[derive(Default)]
struct Statistics {
    count: u64,
    sum: i128,
    values: Vec<i64>,
}

impl Statistics {
    fn percentile(&self, fraction: f64) -> i64 {
        let mut sorted = self.values.clone();
        sorted.sort_unstable();
        let last = sorted.len().saturating_sub(1);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let index = ((last as f64) * fraction).round() as usize;
        sorted.get(index).copied().unwrap_or(0)
    }
}

fn statistics(logs: &[LogRecord]) -> BTreeMap<&'static str, Statistics> {
    let mut by_label: BTreeMap<&'static str, Statistics> = BTreeMap::new();
    for record in logs {
        let entry = by_label.entry(record.label).or_default();
        entry.count += 1;
        entry.sum += i128::from(record.value);
        entry.values.push(record.value);
    }
    by_label
}

/// Prints the end of the run and a table of the diagnostic labels.
pub fn print(report: &RunReport) {
    println!("run ended: {:?}", report.end);
    println!(
        "{:<22} {:>8} {:>10} {:>10} {:>10} {:>10}",
        "label", "count", "mean", "p50", "p99", "max"
    );
    for (label, stats) in statistics(&report.logs) {
        let mean = stats.sum / i128::from(stats.count.max(1));
        println!(
            "{label:<22} {:>8} {mean:>10} {:>10} {:>10} {:>10}",
            stats.count,
            stats.percentile(0.5),
            stats.percentile(0.99),
            stats.percentile(1.0)
        );
    }
    let restarts = report
        .logs
        .iter()
        .filter(|record| record.label == "restart")
        .count();
    println!("QM restarts by the supervisor: {restarts}");
}
