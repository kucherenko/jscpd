use crate::context::ReportContext;
use crate::reporter::{Reporter, ReporterError, ReporterOptions};
use crate::shared::{Style, for_each_sorted_format, summary_line, write_report_file};
use cpd_core::models::CpdClone;
use std::path::Path;

pub struct MarkdownReporter {
    style: Style,
    /// `--report-name` with this report's extension.
    file_name: String,
}

fn stat_row(format: &str, row: &cpd_core::models::StatRow) -> String {
    format!(
        "| {} | {} | {} | {} | {} | {} ({:.2}%) | {} ({:.2}%) |",
        format,
        row.sources,
        row.lines,
        row.tokens,
        row.clones,
        row.duplicated_lines,
        row.percentage,
        row.duplicated_tokens,
        row.percentage_tokens,
    )
}

impl MarkdownReporter {
    pub fn new(opts: &ReporterOptions) -> Self {
        Self {
            style: Style::new(opts.no_colors),
            file_name: opts.report_file("md"),
        }
    }
}

impl Reporter for MarkdownReporter {
    fn name(&self) -> &str {
        "markdown"
    }

    fn report(
        &self,
        clones: &[CpdClone],
        ctx: &ReportContext,
        output_dir: &Path,
    ) -> Result<(), ReporterError> {
        let total = &ctx.stats.total;
        let format_count = ctx.stats.formats.len();

        let mut md = String::new();
        md.push_str("# Copy/paste detection report\n\n");
        md.push_str("> ");
        md.push_str(&summary_line(clones.len(), total, format_count));
        md.push_str("\n\n");
        if total.new_clones > 0 {
            md.push_str(&format!(
                "> New clones: {} with {} duplicated lines.\n\n",
                total.new_clones, total.new_duplicated_lines
            ));
        }

        let header = "| Format | Files analyzed | Total lines | Total tokens | Clones found | Duplicated lines | Duplicated tokens |";
        let sep = "|--------|---------------|-------------|--------------|--------------|------------------|-------------------|";
        md.push_str(&format!("{}\n{}\n", header, sep));

        // The last row is the total, in bold as in 4.x.
        for_each_sorted_format(ctx.stats, |fmt, row| {
            let fmt = if fmt == "Total:" { "**Total:**" } else { fmt };
            md.push_str(&format!("{}\n", stat_row(fmt, row)));
        });

        write_report_file(output_dir, &self.file_name, &md, &self.style, "Markdown")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ReportContext;
    use crate::shared::fixtures::{one_clone_stats, tmp_dir};
    use std::path::PathBuf;
    use std::time::Duration;

    fn run_markdown_report(clones: &[CpdClone]) -> (PathBuf, String) {
        let dir = tmp_dir("md");
        let opts = ReporterOptions::new(dir.clone());
        let reporter = MarkdownReporter::new(&opts);
        let stats = one_clone_stats();
        let ctx = ReportContext::new(&stats, Duration::from_millis(100));
        reporter.report(clones, &ctx, &dir).unwrap();
        let content = std::fs::read_to_string(dir.join("jscpd-report.md")).unwrap();
        (dir, content)
    }

    #[test]
    fn markdown_empty_clones_returns_ok() {
        let (dir, _content) = run_markdown_report(&[]);
        assert!(dir.join("jscpd-report.md").exists());
    }

    #[test]
    fn markdown_contains_detection_date() {
        let (_dir, content) = run_markdown_report(&[]);
        assert!(content.contains("Duplications detection"));
    }

    #[test]
    fn markdown_report_has_table_header() {
        let (_dir, content) = run_markdown_report(&[]);
        assert!(content.contains("Format"));
        assert!(content.contains("Files analyzed"));
        assert!(content.contains("Clones found"));
    }

    #[test]
    fn markdown_counts_the_new_clones_of_a_baseline_run() {
        let dir = tmp_dir("md-new");
        let reporter = MarkdownReporter::new(&ReporterOptions::new(dir.clone()));
        let mut stats = one_clone_stats();
        stats.total.new_clones = 1;
        stats.total.new_duplicated_lines = 12;
        let ctx = ReportContext::new(&stats, Duration::from_millis(100));
        reporter.report(&[], &ctx, &dir).unwrap();
        let content = std::fs::read_to_string(dir.join("jscpd-report.md")).unwrap();
        assert!(content.contains("> New clones: 1 with 12 duplicated lines."));

        let (_dir, content) = run_markdown_report(&[]);
        assert!(!content.contains("New clones"));
    }

    #[test]
    fn markdown_contains_format_row() {
        let (_dir, content) = run_markdown_report(&[]);
        assert!(content.contains("javascript"));
    }

    #[test]
    fn markdown_writes_the_total_row_once() {
        let (_dir, content) = run_markdown_report(&[]);
        let totals: Vec<&str> = content
            .lines()
            .filter(|line| line.contains("Total:"))
            .collect();
        assert_eq!(totals.len(), 1, "{content}");
        assert!(totals[0].starts_with("| **Total:** |"), "{content}");
        assert!(content.ends_with("|\n"), "{content:?}");
    }
}
