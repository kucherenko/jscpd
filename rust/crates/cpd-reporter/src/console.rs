// console.rs — clone reporter matching jscpd console output format.

use crate::context::ReportContext;
use crate::reporter::{Reporter, ReporterError, ReporterOptions};
use crate::shared::{BoxChars, Style, format_location, print_clone_header, report_console_style};
use cpd_core::models::{CpdClone, SimilarityMethod};
use std::path::Path;

pub struct ConsoleReporter {
    style: Style,
}

impl ConsoleReporter {
    pub fn new(options: &ReporterOptions) -> Self {
        Self {
            style: Style::new(options.no_colors),
        }
    }
}

impl Reporter for ConsoleReporter {
    fn name(&self) -> &str {
        "console"
    }

    fn report(
        &self,
        clones: &[CpdClone],
        ctx: &ReportContext,
        _output_dir: &Path,
    ) -> Result<(), ReporterError> {
        report_console_style(clones, ctx.stats, &self.style, BoxChars::ascii(), |clone| {
            let fa = &clone.fragment_a;
            // What the statistics count, so the header and the table agree.
            // For an embedded block that is the code itself, not the host
            // text the span happens to reach across (issue #1090). A
            // `--similarity` pair leaves out of that the lines other clones
            // hold, so a line counts once; its header shows the whole pair,
            // as the json report does (#1357).
            let lines = match clone.similarity_method {
                Some(SimilarityMethod::Ast) => fa.end.line.saturating_sub(fa.start.line) as u64 + 1,
                _ => clone.matched_lines(),
            };
            print_clone_header(&self.style, clone);
            println!(
                " - {} [{}:{} - {}:{}] ({} lines, {} tokens)",
                self.style.bold_green(&fa.source_id),
                fa.start.line,
                fa.start.column + 1,
                fa.end.line,
                fa.end.column + 1,
                lines,
                clone.token_count,
            );
            let fb = &clone.fragment_b;
            println!(
                "   {}",
                format_location(
                    &fb.source_id,
                    fb.start.line,
                    fb.start.column,
                    fb.end.line,
                    fb.end.column
                )
            );
        });
        crate::shared::print_appendices(ctx, &self.style);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assert_empty_report_ok;
    use std::path::PathBuf;

    // What the console reporter prints is checked on real stdout in
    // tests/console_output.rs.

    assert_empty_report_ok!(empty_clones_does_not_panic, ConsoleReporter);

    #[test]
    fn name_returns_console() {
        let opts = ReporterOptions::new(PathBuf::from("/tmp"));
        assert_eq!(ConsoleReporter::new(&opts).name(), "console");
    }
}
