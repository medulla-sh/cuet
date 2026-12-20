use crate::drift::{ChangeCounts, PlannedChange};
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use owo_colors::{OwoColorize, Style};
use std::time::Duration;

const TICK_INTERVAL: Duration = Duration::from_millis(80);

#[derive(Clone, Copy)]
enum Status {
    Passed,
    Changed,
    Failed,
}

impl Status {
    fn marker(self, interactive: bool, color: bool) -> String {
        let (symbol, text, style) = match self {
            Self::Passed => ("✓", "PASS", Style::new().green()),
            Self::Changed => ("~", "CHANGED", Style::new().yellow()),
            Self::Failed => ("✗", "FAIL", Style::new().red()),
        };
        if !interactive {
            text.to_owned()
        } else if color {
            symbol.style(style).to_string()
        } else {
            symbol.to_owned()
        }
    }
}

pub struct CheckProgress {
    progress: MultiProgress,
    bars: Vec<ProgressBar>,
    color: bool,
}

impl CheckProgress {
    pub fn new(labels: impl IntoIterator<Item = String>) -> Self {
        let progress = MultiProgress::with_draw_target(ProgressDrawTarget::stderr());
        let style = ProgressStyle::with_template("{spinner:.cyan} {msg}")
            .expect("check progress template should be valid")
            .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏");
        let bars = labels
            .into_iter()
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
        let color = std::env::var_os("NO_COLOR").is_none()
            && std::env::var("TERM").is_ok_and(|term| term != "dumb");

        Self {
            progress,
            bars,
            color,
        }
    }

    pub fn succeed(&mut self, index: usize) {
        self.finish(index, Status::Passed);
    }

    pub fn changed(&mut self, index: usize, changes: &[PlannedChange]) {
        let bar = &self.bars[index];
        let counts = ChangeCounts::from_plan(changes);
        bar.set_message(format!("{} ({counts:#})", bar.message()));
        self.finish(index, Status::Changed);
    }

    pub fn fail(&mut self, index: usize) {
        self.finish(index, Status::Failed);
    }

    pub fn print_results(self) {
        // Spinner rows are transient and may leave the cursor on the last row.
        let _ = self.progress.clear();
        for bar in self.bars {
            eprintln!("{}", bar.message());
        }
    }

    fn finish(&mut self, index: usize, status: Status) {
        let bar = &self.bars[index];
        let marker = status.marker(!self.progress.is_hidden(), self.color);
        let result = format!("{marker} {}", bar.message());
        bar.set_style(
            ProgressStyle::with_template("{msg}")
                .expect("check completion template should be valid"),
        );
        bar.finish_with_message(result);
    }
}
