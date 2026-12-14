use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Result, anyhow};
use tracing::debug;

use crate::git::{CheckoutBranch, CloneOptions, CloneRepository, Fetch, Output, ProbeRepository};
use crate::process;

pub struct Cli;

/// Git that fails instead of asking for credentials on the terminal.
/// The prompt would be hidden behind the progress of tasks, and parallel clones would ask at once.
/// Credential helpers still work.
fn git_without_prompt() -> Command {
    let mut command = Command::new("git");
    command.env("GIT_TERMINAL_PROMPT", "0");
    command
}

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
        F: FnMut(Output<'_>) + Send,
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

        process::run(git_without_prompt().args(args), output)
    }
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
        F: FnMut(Output<'_>) + Send,
    {
        process::run(
            git_without_prompt().current_dir(path).args([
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
