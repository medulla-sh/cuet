use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use owo_colors::{OwoColorize, Style};
use std::time::Duration;

const TICK_INTERVAL: Duration = Duration::from_millis(80);

pub struct CheckProgress {
    progress: MultiProgress,
    bars: Vec<ProgressBar>,
    labels: Vec<String>,
    statuses: Vec<Option<bool>>,
}

impl CheckProgress {
    pub fn new(labels: impl IntoIterator<Item = String>) -> Self {
        let labels: Vec<_> = labels.into_iter().collect();
        let progress = MultiProgress::with_draw_target(ProgressDrawTarget::stderr());
        let style = ProgressStyle::with_template("{spinner:.cyan} {msg}")
            .expect("check progress template should be valid")
            .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏");
        let bars = labels
            .iter()
            .map(|label| {
                let bar = progress.add(ProgressBar::new_spinner());
                bar.set_style(style.clone());
                bar.set_message(format!("Checking {label}"));
                bar.enable_steady_tick(TICK_INTERVAL);
                bar
            })
            .collect();
        // All rows are now present and remain in place when checks finish.
        // Overwrite them without clearing first to reduce terminal flicker.
        progress.set_move_cursor(true);
        let statuses = vec![None; labels.len()];

        Self {
            progress,
            bars,
            labels,
            statuses,
        }
    }

    pub fn succeed(&mut self, index: usize) {
        self.finish(index, true);
    }

    pub fn fail(&mut self, index: usize) {
        self.finish(index, false);
    }

    pub fn print_results(self, show_failures: bool) {
        // Spinner rows are transient and may leave the cursor on the last row.
        let _ = self.progress.clear();
        let interactive = !self.progress.is_hidden();
        let color = std::env::var_os("NO_COLOR").is_none()
            && std::env::var("TERM").is_ok_and(|term| term != "dumb");
        for (label, status) in self.labels.iter().zip(&self.statuses) {
            let succeeded = *status == Some(true);
            if !succeeded && !show_failures {
                continue;
            }
            if interactive {
                let (symbol, style) = if succeeded {
                    ("✓", Style::new().green())
                } else {
                    ("✗", Style::new().red())
                };
                let style = if color { style } else { Style::new() };
                eprintln!("{} Checking {label}", symbol.style(style));
            } else {
                let status = if succeeded { "PASS" } else { "FAIL" };
                eprintln!("{status} Checking {label}");
            }
        }
    }

    fn finish(&mut self, index: usize, succeeded: bool) {
        self.statuses[index] = Some(succeeded);
        let (symbol, color) = if succeeded {
            ("✓", "green")
        } else {
            ("✗", "red")
        };
        self.bars[index].set_style(
            ProgressStyle::with_template(&format!("{{prefix:.{color}}} {{msg}}"))
                .expect("check completion template should be valid"),
        );
        self.bars[index].set_prefix(symbol);
        self.bars[index].finish();
    }
}
