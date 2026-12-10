use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Result, anyhow};
use tracing::debug;

use crate::git::{CheckoutBranch, CloneOptions, CloneRepository, Fetch, Output, ProbeRepository};

pub struct Cli;

impl CloneRepository for Cli {
    fn clone_repository<U, P, F>(
        &self,
        url: U,
        path: P,
        options: &CloneOptions,
        output: F,
    ) -> Result<()>
    where
        U: ToString,
        P: AsRef<Path>,
        F: FnMut(Output<'_>),
    {
        debug!("Cloning the repository using CLI strategy");

        let mut args = vec![
            "clone".to_string(),
            // Git reports progress only when stderr is a terminal, unless forced.
            "--progress".to_string(),
            url.to_string(),
            path.as_ref().to_string_lossy().to_string(),
        ];

        if let Some(recursive) = options.recursive.as_ref() {
            args.push(match recursive.as_deref() {
                Some(path) => format!("--recurse-submodules={path}"),
                _ => "--recurse-submodules".to_string(),
            });
        }
        if options.single_branch {
            args.push("--single-branch".to_string());
        }
        if let Some(origin) = options.origin.as_deref() {
            args.push(format!("--origin={origin}"));
        }
        if let Some(branch) = options.branch.as_deref() {
            args.push(format!("--branch={branch}"));
        }
        if options.no_checkout {
            args.push("--no-checkout".to_string());
        }
        if options.bare {
            args.push("--bare".to_string());
        }
        if options.mirror {
            args.push("--mirror".to_string());
        }
        if options.sparse {
            args.push("--sparse".to_string());
        }
        if let Some(depth) = options.depth {
            args.push(format!("--depth={depth}"));
        }
        if options.no_tags {
            args.push("--no-tags".to_string());
        }
        if let Some(jobs) = options.jobs {
            args.push(format!("--jobs={jobs}"));
        }

        run(Command::new("git").args(args), output)
    }
}

/// Runs the Git command, passing its output to the callback as it arrives.
fn run<F>(command: &mut Command, output: F) -> Result<()>
where
    F: FnMut(Output<'_>),
{
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    // Git writes its messages and progress to stderr.
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow!("Could not capture stderr of git"))?;
    let read = read_output(stderr, output);
    let status = child.wait()?;
    read?;

    match status.success() {
        true => Ok(()),
        _ => Err(anyhow!(
            "git {} exited with {status}",
            command
                .get_args()
                .next()
                .unwrap_or_default()
                .to_string_lossy(),
        )),
    }
}

/// Splits the output of Git into lines, passing each of them to the callback.
///
/// Git rewrites a progress line in place by ending it with `\r`, and ends a finished line with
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

impl ProbeRepository for Cli {
    fn exists<U>(&self, url: U) -> bool
    where
        U: ToString,
    {
        let url = url.to_string();
        debug!("Probing the repository using CLI strategy: {}", url);

        Command::new("git")
            .args(["ls-remote", url.as_str(), "HEAD"])
            // Never ask for credentials: treat the repository as missing instead.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

impl Fetch for Cli {
    fn fetch<P, F>(&self, path: P, remote: impl Into<String>, output: F) -> Result<()>
    where
        P: AsRef<Path>,
        F: FnMut(Output<'_>),
    {
        run(
            Command::new("git").current_dir(path).args([
                "fetch".to_string(),
                "--progress".to_string(),
                remote.into(),
            ]),
            output,
        )
    }
}

impl CheckoutBranch for Cli {
    fn checkout_branch<P>(
        &self,
        path: P,
        branch: impl Into<String>,
        track: impl Into<Option<String>>,
    ) -> Result<()>
    where
        P: AsRef<Path>,
    {
        let mut args = Vec::from(["checkout".to_string(), "-b".to_string(), branch.into()]);
        if let Some(t) = track.into() {
            args.push("--track".to_string());
            args.push(t);
        }

        let output = Command::new("git").current_dir(path).args(args).output()?;
        match output.status.success() {
            true => Ok(()),
            _ => Err(anyhow!(
                "Error occurred while checking out the branch: {}",
                String::from_utf8_lossy(output.stderr.as_slice()).trim(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
