// threshold.rs — Threshold reporter for cpd-reporter

use crate::context::ReportContext;
use crate::reporter::{Reporter, ReporterError, ReporterOptions, ThresholdCheck};
use cpd_core::models::CpdClone;
use std::path::Path;

pub struct ThresholdReporter {
    threshold: ThresholdCheck,
}

impl ThresholdReporter {
    pub fn new(opts: &ReporterOptions) -> Self {
        Self {
            threshold: ThresholdCheck::new(opts),
        }
    }
}

impl Reporter for ThresholdReporter {
    fn name(&self) -> &str {
        "threshold"
    }

    fn report(
        &self,
        _clones: &[CpdClone],
        ctx: &ReportContext,
        _output_dir: &Path,
    ) -> Result<(), ReporterError> {
        match self.threshold.limit {
            Some(threshold) if self.threshold.exceeded(&ctx.stats.total) => {
                let actual = self.threshold.actual(&ctx.stats.total);
                Err(ReporterError::ThresholdExceeded { actual, threshold })
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::fixtures::report_result;
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::context::ReportContext;
    use crate::reporter::ReporterOptions;
    use crate::shared::fixtures::stats_with_pct;

    fn run_threshold(threshold: Option<f64>, pct: f64) -> Result<(), ReporterError> {
        let mut opts = ReporterOptions::new(PathBuf::from("/tmp"));
        opts.threshold = threshold;
        let reporter = ThresholdReporter::new(&opts);
        let stats = stats_with_pct(pct, pct as u64);
        let ctx = ReportContext::new(&stats, Duration::ZERO);
        reporter.report(&[], &ctx, &PathBuf::from("/tmp"))
    }

    #[test]
    fn threshold_ok_when_below() {
        assert!(
            run_threshold(Some(20.0), 10.0).is_ok(),
            "10% < 20% threshold must return Ok"
        );
    }

    #[test]
    fn threshold_err_when_exceeded() {
        let result = run_threshold(Some(20.0), 25.0);
        assert!(result.is_err(), "25% > 20% threshold must return Err");
        match result.unwrap_err() {
            ReporterError::ThresholdExceeded { actual, threshold } => {
                assert!((actual - 25.0).abs() < 0.01);
                assert!((threshold - 20.0).abs() < 0.01);
            }
            other => panic!("expected ThresholdExceeded, got {:?}", other),
        }
    }

    #[test]
    fn threshold_ok_when_equal() {
        assert!(
            run_threshold(Some(20.0), 20.0).is_ok(),
            "equal to threshold must return Ok"
        );
    }

    #[test]
    fn threshold_nan_fails_closed() {
        // `--threshold NaN` (or "NaN" coerced from a config string) parses
        // as f64::NAN, and every `actual > NaN` comparison is false, so the
        // gate used to pass no matter how much duplication there was.
        assert!(
            run_threshold(Some(f64::NAN), 0.0).is_err(),
            "a NaN threshold must not silently pass"
        );
        assert!(run_threshold(Some(f64::NAN), 99.9).is_err());
    }

    #[test]
    fn threshold_ok_with_no_threshold_set() {
        let result = report_result(&stats_with_pct(99.9, 99), |_| {}, ThresholdReporter::new);
        assert!(result.is_ok(), "no threshold must always return Ok");
    }

    #[test]
    fn threshold_by_tokens_reads_the_share_of_tokens() {
        // One-line bundles: 90% of the lines, 2% of the tokens.
        let mut stats = stats_with_pct(90.0, 90);
        stats.total.percentage_tokens = 2.0;
        let run = |by_tokens, limit| {
            report_result(
                &stats,
                |opts| {
                    opts.threshold = Some(limit);
                    opts.threshold_by_tokens = by_tokens;
                },
                ThresholdReporter::new,
            )
        };
        assert!(run(false, 10.0).is_err());
        assert!(run(true, 10.0).is_ok());
        match run(true, 1.0) {
            Err(ReporterError::ThresholdExceeded { actual, .. }) => {
                assert!((actual - 2.0).abs() < 0.01);
            }
            other => panic!("expected ThresholdExceeded, got {other:?}"),
        }
    }

    #[test]
    fn silent_always_ok() {
        use crate::silent::SilentReporter;
        let result = report_result(&stats_with_pct(100.0, 100), |_| {}, SilentReporter::new);
        assert!(result.is_ok(), "silent reporter must always return Ok");
    }
}
