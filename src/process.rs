//! Runs external commands, such as Git and scripts, streaming their output.

use std::io::{BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use anyhow::{Result, anyhow};

/// A line of the output from a command, passed to a callback as it arrives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output<'a> {
    /// A finished line.
    Line(&'a str),
    /// A line that will be overwritten by the next one, such as `Receiving objects:  42% ...`.
    Progress(&'a str),
}

/// Runs the command, passing its output on both stdout and stderr to the callback as it arrives.
pub fn run<F>(command: &mut Command, output: F) -> Result<()>
where
    F: FnMut(Output<'_>) + Send,
{
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| anyhow!("Could not run {}: {e}", describe(command)))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Read both streams at once, so that neither of them fills its pipe and blocks the command.
    let output = Mutex::new(output);
    let emit = |o: Output<'_>| (output.lock().unwrap_or_else(|e| e.into_inner()))(o);
    let (out, err) = std::thread::scope(|s| {
        let out = s.spawn(|| stdout.map(|r| read_output(r, emit)).transpose());
        let err = stderr.map(|r| read_output(r, emit)).transpose();

        (out.join(), err)
    });

    let status = child.wait()?;
    out.map_err(|_| anyhow!("Could not read stdout of {}", describe(command)))??;
    err?;

    match status.success() {
        true => Ok(()),
        _ => Err(anyhow!("{} exited with {status}", describe(command))),
    }
}

/// Describes the command by its program and the first argument, such as `git clone`.
fn describe(command: &Command) -> String {
    let program = command.get_program().to_string_lossy();
    match command.get_args().next() {
        Some(arg) => format!("{program} {}", arg.to_string_lossy()),
        _ => program.to_string(),
    }
}

/// Splits the output of a command into lines, passing each of them to the callback.
///
/// Git (and many other tools) rewrites a progress line in place by ending it with `\r`, and ends a finished line with
/// `\n`. A line ending with `\r\n` (e.g. from SSH or a credential helper), or with `\r` at the end
/// of the output, is shown as progress first, then passed again as a finished line.
fn read_output<R, F>(reader: R, mut output: F) -> std::io::Result<()>
where
    R: Read,
    F: FnMut(Output<'_>),
{
    let mut line = Vec::new();
    // The last progress line, while nothing but `\r` has followed it.
    let mut progress: Option<String> = None;

    for byte in BufReader::new(reader).bytes() {
        match byte? {
            b'\r' if line.is_empty() => (),
            b'\r' => {
                let text = String::from_utf8_lossy(&line).trim().to_string();
                line.clear();
                if !text.is_empty() {
                    output(Output::Progress(&text));
                    progress = Some(text);
                }
            }
            b'\n' => {
                let text = String::from_utf8_lossy(&line).trim().to_string();
                line.clear();
                match text.is_empty() {
                    true => progress.take().iter().for_each(|p| output(Output::Line(p))),
                    _ => {
                        progress = None;
                        output(Output::Line(&text));
                    }
                }
            }
            b => {
                progress = None;
                line.push(b);
            }
        }
    }

    let text = String::from_utf8_lossy(&line).trim().to_string();
    match text.is_empty() {
        true => progress.iter().for_each(|p| output(Output::Line(p))),
        _ => output(Output::Line(&text)),
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn test_read_output() {
        let input = b"Cloning into 'repo'...\n\
remote: Counting objects:  50% (1/2)\rremote: Counting objects: 100% (2/2), done.\n\
Receiving objects:  50% (1/2)\rReceiving objects: 100% (2/2), done.\n\
fatal: something went wrong";

        let mut lines = Vec::new();
        read_output(&input[..], |o| {
            lines.push(match o {
                Output::Line(l) => format!("L {l}"),
                Output::Progress(l) => format!("P {l}"),
            })
        })
        .unwrap();

        assert_eq!(
            vec![
                "L Cloning into 'repo'...",
                "P remote: Counting objects:  50% (1/2)",
                "L remote: Counting objects: 100% (2/2), done.",
                "P Receiving objects:  50% (1/2)",
                "L Receiving objects: 100% (2/2), done.",
                "L fatal: something went wrong",
            ],
            lines,
        );
    }

    #[test]
    fn test_read_output_crlf() {
        let input =
            b"Receiving objects:  50% (1/2)\r\r\nERROR: Repository not found.\r\nfatal: done\r";

        let mut lines = Vec::new();
        read_output(&input[..], |o| {
            lines.push(match o {
                Output::Line(l) => format!("L {l}"),
                Output::Progress(l) => format!("P {l}"),
            })
        })
        .unwrap();

        assert_eq!(
            vec![
                "P Receiving objects:  50% (1/2)",
                "L Receiving objects:  50% (1/2)",
                "P ERROR: Repository not found.",
                "L ERROR: Repository not found.",
                "P fatal: done",
                "L fatal: done",
            ],
            lines,
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_run() {
        let mut lines = Vec::new();
        run(
            Command::new("sh").args(["-c", "echo out; echo err >&2"]),
            |o| {
                if let Output::Line(l) = o {
                    lines.push(l.to_string());
                }
            },
        )
        .unwrap();

        lines.sort();
        assert_eq!(vec!["err", "out"], lines);
    }

    #[cfg(unix)]
    #[test]
    fn test_run_failure() {
        let err = run(Command::new("sh").args(["-c", "exit 3"]), |_| ()).unwrap_err();
        assert_eq!("sh -c exited with exit status: 3", err.to_string());

        let err = run(&mut Command::new("ghr-command-not-found"), |_| ()).unwrap_err();
        assert!(
            err.to_string()
                .starts_with("Could not run ghr-command-not-found: ")
        );
    }
}
