use crate::drift::ChangeCounts;
use console::{Term, truncate_str};
use owo_colors::{OwoColorize, Style};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const TICK_INTERVAL: Duration = Duration::from_millis(100);
const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

pub enum Status {
    Passed,
    Changed(ChangeCounts),
    Failed,
}

struct Active {
    label: String,
    phase: &'static str,
    since: Instant,
}

pub struct CheckProgress {
    terminal: Option<Term>,
    active: BTreeMap<usize, Active>,
    completed: usize,
    next_frame: Instant,
    frame: usize,
    timings: BTreeMap<&'static str, Duration>,
    started: Instant,
}

impl CheckProgress {
    pub fn new() -> Self {
        let term = Term::buffered_stderr();
        let interactive = term.is_term() && std::env::var("TERM").is_ok_and(|t| t != "dumb");
        if interactive && restore_cursor_on_interrupt() {
            let _ = term.hide_cursor();
        }
        Self {
            terminal: interactive.then_some(term),
            active: BTreeMap::new(),
            completed: 0,
            next_frame: Instant::now(),
            frame: 0,
            timings: BTreeMap::new(),
            started: Instant::now(),
        }
    }

    pub fn start(&mut self, id: usize, label: String, phase: &'static str) {
        self.active.insert(
            id,
            Active {
                label,
                phase,
                since: Instant::now(),
            },
        );
    }

    pub fn phase(&mut self, id: usize, phase: &'static str) {
        let task = self.active.get_mut(&id).expect("active check");
        *self.timings.entry(task.phase).or_default() += task.since.elapsed();
        task.since = Instant::now();
        task.phase = phase;
    }

    pub fn finish(&mut self, id: usize) -> String {
        let task = self.active.remove(&id).expect("active check");
        *self.timings.entry(task.phase).or_default() += task.since.elapsed();
        task.label
    }

    pub fn result(&mut self, label: &str, status: Status) {
        self.completed += 1;
        let (symbol, text, style) = match status {
            Status::Passed => ("✓", "PASS", Style::new().green()),
            Status::Changed(_) => ("~", "CHANGED", Style::new().yellow()),
            Status::Failed => ("✗", "FAIL", Style::new().red()),
        };
        let suffix = match status {
            Status::Changed(counts) => format!(" ({counts:#})"),
            _ => String::new(),
        };
        if let Some(term) = &self.terminal {
            let style = if std::env::var_os("NO_COLOR").is_none() {
                style
            } else {
                Style::new()
            };
            // The cursor stays at the top of the transient block between frames.
            let _ = term.write_line(&format!(
                "{} Checking {label}{suffix}\x1b[K",
                symbol.style(style)
            ));
        } else {
            eprintln!("{text} Checking {label}{suffix}");
        }
    }

    pub fn draw(&mut self, queued: usize) -> Duration {
        let Some(term) = &self.terminal else {
            return TICK_INTERVAL;
        };
        let remaining = self.next_frame.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            return remaining;
        }
        self.next_frame = Instant::now() + TICK_INTERVAL;
        let (height, width) = term.size();
        let width = usize::from(width.saturating_sub(1));
        let visible = self.active.len().min(usize::from(height.saturating_sub(2)));
        let spinner = FRAMES[self.frame];
        self.frame = (self.frame + 1) % FRAMES.len();
        for task in self.active.values().take(visible) {
            let row = format!("{spinner} {:<15} {}", task.phase, task.label);
            let _ = term.write_line(&format!("{}\x1b[K", truncate_str(&row, width, "")));
        }
        let summary = format!(
            "{} completed · {} active · {queued} queued",
            self.completed,
            self.active.len()
        );
        let _ = term.write_line(&format!("{}\x1b[J", truncate_str(&summary, width, "")));
        let _ = term.move_cursor_up(visible + 1);
        let _ = term.flush();
        TICK_INTERVAL
    }

    pub fn close(mut self, verbose: bool) {
        self.clear();
        if verbose {
            eprintln!(
                "Elapsed: {:.2?}. Cumulative worker time:",
                self.started.elapsed()
            );
            for (phase, duration) in &self.timings {
                eprintln!("  {phase}: {duration:.2?}");
            }
        }
    }

    fn clear(&mut self) {
        if let Some(term) = self.terminal.take() {
            let _ = term.write_str("\x1b[J");
            let _ = term.show_cursor();
            let _ = term.flush();
        }
    }
}

impl Drop for CheckProgress {
    fn drop(&mut self) {
        self.clear();
    }
}

// A terminating signal skips Drop. Keep the default termination behavior.
fn restore_cursor_on_interrupt() -> bool {
    [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
        .into_iter()
        .all(|signal| {
            // SAFETY: write and emulate_default_handler are async-signal-safe.
            unsafe {
                signal_hook::low_level::register(signal, move || {
                    let show = b"\x1b[?25h";
                    libc::write(libc::STDERR_FILENO, show.as_ptr().cast(), show.len());
                    let _ = signal_hook::low_level::emulate_default_handler(signal);
                })
            }
            .is_ok()
        })
}
