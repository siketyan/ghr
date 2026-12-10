use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::anyhow;
use tracing::debug;

use crate::git::{CheckoutBranch, CloneOptions, CloneRepository, Fetch, ProbeRepository};

pub struct Cli;

impl CloneRepository for Cli {
    fn clone_repository<U, P, F>(
        &self,
        url: U,
        path: P,
        options: &CloneOptions,
        progress: F,
    ) -> anyhow::Result<()>
    where
        U: ToString,
        P: AsRef<Path>,
        F: FnMut(&str),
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

        let mut child = Command::new("git")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("Could not capture stderr of git"))?;
        let messages = read_progress(stderr, progress);
        let status = child.wait()?;

        match status.success() {
            true => Ok(()),
            _ => Err(anyhow!(
                "Error occurred while cloning the repository: {}",
                messages?.trim(),
            )),
        }
    }
}

/// Reads the stderr of git, passing every progress line to the callback as it arrives.
///
/// Git rewrites a progress line in place by ending it with `\r`, and ends a finished line with
/// `\n`. Only the finished lines are returned, so that an error message does not repeat every
/// intermediate percentage.
fn read_progress<R, F>(reader: R, mut progress: F) -> std::io::Result<String>
where
    R: Read,
    F: FnMut(&str),
{
    let mut messages = String::new();
    let mut line = Vec::new();

    let mut flush = |line: &mut Vec<u8>, finished: bool| {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        if !text.is_empty() {
            progress(text);
            if finished {
                messages.push_str(text);
                messages.push('\n');
            }
        }
        line.clear();
    };

    for byte in BufReader::new(reader).bytes() {
        match byte? {
            b'\r' => flush(&mut line, false),
            b'\n' => flush(&mut line, true),
            b => line.push(b),
        }
    }
    flush(&mut line, true);

    Ok(messages)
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
    fn fetch<P>(&self, path: P, remote: impl Into<String>) -> anyhow::Result<()>
    where
        P: AsRef<Path>,
    {
        let output = Command::new("git")
            .current_dir(path)
            .args(["fetch".to_string(), remote.into()])
            .output()?;

        match output.status.success() {
            true => Ok(()),
            _ => Err(anyhow!(
                "Error occurred while fetching the remote: {}",
                String::from_utf8_lossy(output.stderr.as_slice()).trim(),
            )),
        }
    }
}

impl CheckoutBranch for Cli {
    fn checkout_branch<P>(
        &self,
        path: P,
        branch: impl Into<String>,
        track: impl Into<Option<String>>,
    ) -> anyhow::Result<()>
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
    use super::read_progress;

    #[test]
    fn test_read_progress() {
        let input = b"Cloning into 'repo'...\n\
remote: Counting objects:  50% (1/2)\rremote: Counting objects: 100% (2/2), done.\n\
Receiving objects:  50% (1/2)\rReceiving objects: 100% (2/2), done.\n\
fatal: something went wrong";

        let mut lines = Vec::new();
        let messages = read_progress(&input[..], |l| lines.push(l.to_string())).unwrap();

        assert_eq!(
            vec![
                "Cloning into 'repo'...",
                "remote: Counting objects:  50% (1/2)",
                "remote: Counting objects: 100% (2/2), done.",
                "Receiving objects:  50% (1/2)",
                "Receiving objects: 100% (2/2), done.",
                "fatal: something went wrong",
            ],
            lines,
        );
        assert_eq!(
            "Cloning into 'repo'...\n\
remote: Counting objects: 100% (2/2), done.\n\
Receiving objects: 100% (2/2), done.\n\
fatal: something went wrong\n",
            messages,
        );
    }
}
