use cpd_core::boundaries::BoundaryReport;
use cpd_core::history::History;
use cpd_core::models::{CpdClone, Statistics};
use cpd_core::repeats::RepeatedResponse;
use cpd_core::summary::Summary;
use std::time::Duration;

/// Context for reporting that includes statistics and timing information.
///
/// The duration is formatted adaptively:
/// - Milliseconds (ms) when < 1000ms
/// - Seconds (s) when >= 1000ms
pub struct ReportContext<'a> {
    /// Reference to the clone detection statistics
    pub stats: &'a Statistics,
    /// Time taken for clone detection
    pub duration: Duration,
    /// Opt-in codebase summary (`--summary`); None when disabled.
    pub summary: Option<&'a Summary>,
    /// Opt-in duplication trend over git history (`--history`); None when disabled.
    pub history: Option<&'a History>,
    /// Every pair `--similarity` found, most similar first, the ones the
    /// clones cover included; empty without it.
    pub similar: &'a [CpdClone],
    /// What the boundary rules of the config file found; None without
    /// rules.
    pub boundaries: Option<&'a BoundaryReport>,
    /// The responses the recording of `--har` holds more than once, the most
    /// repeated bytes first; None without it.
    pub repeats: Option<&'a [RepeatedResponse]>,
}

impl<'a> ReportContext<'a> {
    /// Creates a new ReportContext with the given statistics and duration.
    pub fn new(stats: &'a Statistics, duration: Duration) -> Self {
        Self {
            stats,
            duration,
            summary: None,
            history: None,
            similar: &[],
            boundaries: None,
            repeats: None,
        }
    }

    /// Attach an opt-in codebase summary.
    pub fn with_summary(mut self, summary: Option<&'a Summary>) -> Self {
        self.summary = summary;
        self
    }

    /// Attach an opt-in history series.
    pub fn with_history(mut self, history: Option<&'a History>) -> Self {
        self.history = history;
        self
    }

    /// Attach every pair `--similarity` found.
    pub fn with_similar(mut self, similar: &'a [CpdClone]) -> Self {
        self.similar = similar;
        self
    }

    /// Attach what the boundary rules found.
    pub fn with_boundaries(mut self, boundaries: Option<&'a BoundaryReport>) -> Self {
        self.boundaries = boundaries;
        self
    }

    /// Attach the repeated responses of a recording.
    pub fn with_repeats(mut self, repeats: Option<&'a [RepeatedResponse]>) -> Self {
        self.repeats = repeats;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpd_core::models::{StatRow, Statistics};
    use std::collections::HashMap;
    use std::time::Duration;

    #[test]
    fn test_report_context_new() {
        let stats = Statistics {
            total: StatRow {
                lines: 1000,
                tokens: 5000,
                sources: 10,
                clones: 5,
                duplicated_lines: 100,
                duplicated_tokens: 500,
                percentage: 15.5,
                percentage_tokens: 12.3,
                ..StatRow::default()
            },
            formats: HashMap::new(),
            detection_date: "2024-01-01".to_string(),
        };

        let duration = Duration::from_millis(1500);

        let context = ReportContext::new(&stats, duration);

        assert_eq!(context.duration, duration);
        // Statistics reference should point to the same data
        assert_eq!(context.stats.total.sources, 10);
        assert_eq!(context.stats.total.clones, 5);
    }

    #[test]
    fn test_report_context_fields_accessible() {
        let stats = Statistics {
            total: StatRow {
                lines: 100,
                tokens: 500,
                sources: 1,
                ..StatRow::default()
            },
            formats: HashMap::new(),
            detection_date: "2024-01-01".to_string(),
        };

        let duration = Duration::from_secs(2);
        let context = ReportContext::new(&stats, duration);

        // Verify we can access both fields
        let _stats_ref = context.stats;
        let _dur = context.duration;

        assert_eq!(context.duration.as_secs(), 2);
    }
}
