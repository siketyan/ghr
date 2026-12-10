use std::fmt::{Display, Formatter};

use console::{StyledObject, style};
use tracing::Level;

/// Width of the label column, such as ` INFO` or `ERROR`.
const LABEL_WIDTH: usize = 5;

/// Indent that aligns a line with the body after the label column.
pub const INDENT: &str = "      ";

/// The label put at the head of every line, shared by log events and tasks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Label {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    /// A task is running.
    Wait,
    /// A task has finished successfully.
    Done,
    /// A task has failed.
    Fail,
}

impl From<Level> for Label {
    fn from(level: Level) -> Self {
        match level {
            Level::TRACE => Self::Trace,
            Level::DEBUG => Self::Debug,
            Level::INFO => Self::Info,
            Level::WARN => Self::Warn,
            Level::ERROR => Self::Error,
        }
    }
}

impl Display for Label {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Wait => "WAIT",
            Self::Done => "DONE",
            Self::Fail => "FAIL",
        };

        let text = style(format!("{text:>LABEL_WIDTH$}")).for_stderr();
        let text = match self {
            Self::Trace => text.magenta(),
            Self::Debug => text.blue(),
            Self::Info | Self::Done => text.green(),
            Self::Warn => text.yellow(),
            Self::Error | Self::Fail => text.red(),
            Self::Wait => text.dim(),
        };

        write!(f, "{text}")
    }
}

/// Dims the text on stderr.
pub fn dim<D>(value: D) -> StyledObject<D> {
    style(value).for_stderr().dim()
}

/// Formats a labelled line, aligning the continuation lines with the body.
pub fn labelled(label: Label, body: &str) -> String {
    let mut lines = body.lines();
    let mut out = format!("{label} {}", lines.next().unwrap_or_default());
    for line in lines {
        out.push('\n');
        out.push_str(INDENT);
        out.push_str(line);
    }

    out
}

/// Formats a line of the log nested under a task.
pub fn nested(line: &str) -> String {
    format!("{INDENT}{} {}", dim("│"), line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_labelled() {
        console::set_colors_enabled_stderr(false);

        assert_eq!(" INFO hello", labelled(Label::Info, "hello"));
        assert_eq!(
            "ERROR failed:\n      fatal: oops",
            labelled(Label::Error, "failed:\nfatal: oops"),
        );
        assert_eq!("      │ line", nested("line"));
    }
}
