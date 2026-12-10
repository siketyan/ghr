//! Terminal UI shared by log events and tasks.
//!
//! Every line starts with a label column (` INFO`, ` WAIT`, ...), followed by the body. Running
//! tasks are drawn in a live region at the bottom of the terminal, each with the tail of its log
//! nested below. Log events and finished tasks are printed above the live region, so they stay in
//! the scrollback.
//!
//! When stderr is not a terminal, everything is appended line by line instead (the plain mode).

mod layer;
mod style;

pub use layer::Layer;
pub use style::Label;

use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use clap::ValueEnum;
use console::{Term, truncate_str};
use tracing::Span;

use crate::ui::style::{INDENT, dim, labelled, nested};

/// Name of the span that associates log events with a task.
const TASK_SPAN: &str = "ghr_task";

/// Lines of the log to show under each running task.
const TAIL_LINES: usize = 5;

/// Interval to redraw the live region, to animate the spinners and the elapsed time.
const TICK: Duration = Duration::from_millis(100);

const SPINNER: [&str; 8] = ["⠁", "⠂", "⠄", "⡀", "⢀", "⠠", "⠐", "⠈"];

// https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036
const BEGIN_SYNC: &str = "\x1b[?2026h";
const END_SYNC: &str = "\x1b[?2026l";

/// How to report the progress of tasks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum Progress {
    /// Uses `tty` if stderr is an interactive terminal, otherwise `plain`.
    #[default]
    Auto,
    /// Draws running tasks with the tail of their logs, updating them in place.
    Tty,
    /// Appends every line of the logs, prefixed with the task name.
    Plain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Tty,
    Plain,
    /// Reports only failed tasks with their logs.
    Quiet,
}

static UI: OnceLock<Mutex<State>> = OnceLock::new();

/// Initialises the UI. Call this once, before any output.
pub fn init(progress: Progress, quiet: bool) {
    let term = Term::stderr();
    let mode = match (quiet, progress) {
        (true, _) => Mode::Quiet,
        (_, Progress::Tty) => Mode::Tty,
        (_, Progress::Plain) => Mode::Plain,
        (_, Progress::Auto) => match term.is_term() && !is_dumb() && !is_ci() {
            true => Mode::Tty,
            _ => Mode::Plain,
        },
    };

    if UI.set(Mutex::new(State::new(mode, term))).is_ok() && mode == Mode::Tty {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(TICK);

                let mut state = lock();
                if !state.tasks.is_empty() {
                    state.frame = state.frame.wrapping_add(1);
                    state.flush(None);
                }
            }
        });
    }
}

fn is_dumb() -> bool {
    std::env::var("TERM").is_ok_and(|t| t == "dumb")
}

fn is_ci() -> bool {
    std::env::var_os("CI").is_some()
}

fn lock() -> MutexGuard<'static, State> {
    UI.get_or_init(|| Mutex::new(State::new(Mode::Plain, Term::stderr())))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Prints the text above the running tasks.
pub fn print(text: &str) {
    lock().flush(Some(text));
}

/// Adds a line to the log of the task, instead of printing it above the running tasks.
///
/// An important line, such as a warning, is kept even after the task has finished successfully.
fn print_in_task(id: u64, line: &str, important: bool) {
    lock().line(id, line, important);
}

/// A unit of work that is reported with its log, such as cloning a repository.
///
/// The task fails when dropped without calling [`Task::done`], e.g. on an early return by `?`.
pub struct Task {
    id: u64,
    span: Span,
    finished: bool,
}

impl Task {
    pub fn new(name: impl Into<String>) -> Self {
        let id = lock().start(name.into());
        let span = tracing::error_span!(TASK_SPAN, task_id = id);

        Self {
            id,
            span,
            finished: false,
        }
    }

    /// The span to enter while running the task. Log events in it are nested under the task.
    pub fn span(&self) -> Span {
        self.span.clone()
    }

    /// Adds a finished line to the log.
    pub fn line(&self, line: &str) {
        lock().line(self.id, line, false);
    }

    /// Shows a line that will be overwritten by the next one, such as a progress percentage.
    pub fn progress(&self, line: &str) {
        lock().progress(self.id, line);
    }

    /// Marks the task as finished successfully.
    pub fn done(mut self) {
        self.finished = true;
        lock().finish(self.id, true);
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        if !self.finished {
            lock().finish(self.id, false);
        }
    }
}

struct TaskState {
    id: u64,
    name: String,
    started: Instant,
    lines: Vec<String>,
    /// Indices of the lines to keep after the task has finished successfully.
    important: Vec<usize>,
    progress: Option<String>,
}

impl TaskState {
    fn elapsed(&self) -> String {
        format!("{:.1}s", self.started.elapsed().as_secs_f64())
    }

    fn render(&self, frame: usize, lines: &mut Vec<String>) {
        lines.push(format!(
            "{} {} {}  {}",
            Label::Wait,
            SPINNER[frame % SPINNER.len()],
            self.name,
            dim(self.elapsed()),
        ));

        let log = self.lines.iter().chain(self.progress.iter());
        let skip = (self.lines.len() + self.progress.iter().len()).saturating_sub(TAIL_LINES);
        lines.extend(log.skip(skip).map(|l| nested(&dim(l).to_string())));
    }
}

struct State {
    mode: Mode,
    term: Term,
    tasks: Vec<TaskState>,
    next_id: u64,
    frame: usize,
    /// Number of lines in the live region currently drawn.
    drawn: usize,
}

impl State {
    fn new(mode: Mode, term: Term) -> Self {
        Self {
            mode,
            term,
            tasks: Vec::new(),
            next_id: 0,
            frame: 0,
            drawn: 0,
        }
    }

    fn task(&mut self, id: u64) -> Option<&mut TaskState> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    fn start(&mut self, name: String) -> u64 {
        let id = self.next_id;
        self.next_id += 1;

        let header = (self.mode == Mode::Plain).then(|| labelled(Label::Wait, &name));
        self.tasks.push(TaskState {
            id,
            name,
            started: Instant::now(),
            lines: Vec::new(),
            important: Vec::new(),
            progress: None,
        });
        self.flush(header.as_deref());

        id
    }

    fn line(&mut self, id: u64, line: &str, important: bool) {
        let mode = self.mode;
        let Some(task) = self.task(id) else {
            return self.flush(Some(line));
        };

        if important {
            task.important.push(task.lines.len());
        }
        task.lines.push(line.to_string());
        task.progress = None;

        if mode == Mode::Plain {
            let line = format!("{INDENT}{} {} {line}", task.name, dim("│"));
            self.flush(Some(&line));
        }
    }

    fn progress(&mut self, id: u64, line: &str) {
        // Progress is redrawn at the next tick. In plain mode, it is too noisy to append.
        if let Some(task) = self.task(id) {
            task.progress = Some(line.to_string());
        }
    }

    fn finish(&mut self, id: u64, success: bool) {
        let Some(index) = self.tasks.iter().position(|t| t.id == id) else {
            return;
        };

        let task = self.tasks.remove(index);
        if success && self.mode == Mode::Quiet && task.important.is_empty() {
            return self.flush(None);
        }

        let label = if success { Label::Done } else { Label::Fail };
        let mut text = format!("{label} {}  {}", task.name, dim(task.elapsed()));

        // The log is already printed in plain mode. Otherwise, keep the full log of a failed task,
        // and the important lines of a successful one.
        if self.mode != Mode::Plain {
            let lines: Vec<&String> = match success {
                true => task.important.iter().map(|&i| &task.lines[i]).collect(),
                _ => task.lines.iter().chain(task.progress.iter()).collect(),
            };
            for line in lines {
                text.push('\n');
                text.push_str(&nested(line));
            }
        }

        self.flush(Some(&text));
    }

    /// Prints the text if any, and redraws the live region below it.
    fn flush(&mut self, text: Option<&str>) {
        if self.mode != Mode::Tty {
            if let Some(text) = text {
                let _ = self.term.write_line(text);
            }
            return;
        }

        let mut out = String::from(BEGIN_SYNC);
        if self.drawn > 0 {
            // Move to the head of the live region, and erase it to the end of the screen.
            let _ = write!(out, "\r\x1b[{}A\x1b[J", self.drawn);
        }
        if let Some(text) = text {
            out.push_str(text);
            out.push('\n');
        }

        let lines = self.render();
        for line in &lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str(END_SYNC);

        self.drawn = lines.len();
        let _ = self.term.write_str(&out);
    }

    /// Renders the running tasks within the terminal size, so that no line wraps or scrolls out.
    fn render(&self) -> Vec<String> {
        let (height, width) = self.term.size();
        let (height, width) = (usize::from(height), usize::from(width));
        let budget = height.saturating_sub(1).max(1);

        let mut lines = Vec::new();
        for (i, task) in self.tasks.iter().enumerate() {
            let mut block = Vec::new();
            task.render(self.frame, &mut block);

            let rest = self.tasks.len() - i - 1;
            if lines.len() + block.len() + usize::from(rest > 0) > budget {
                if lines.len() < budget {
                    lines.push(format!(
                        "{INDENT}{}",
                        dim(format!("… {} more running", rest + 1)),
                    ));
                }
                break;
            }

            lines.extend(block);
        }

        lines
            .into_iter()
            .map(|l| truncate_str(&l, width.saturating_sub(1), "…").into_owned())
            .collect()
    }
}
