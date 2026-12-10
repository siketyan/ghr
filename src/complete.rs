//! Dynamic shell completion powered by `clap_complete`.
//!
//! The shell calls `ghr` with `COMPLETE=<shell>` on every completion request, so the candidates
//! below are computed from the current state of the root directory and the config.

use std::collections::BTreeSet;
use std::env::{split_paths, var_os};
use std::ffi::OsStr;
use std::path::PathBuf;

use clap_complete::CompletionCandidate;
use itertools::Itertools;

use crate::config::Config;
use crate::repository::{Repositories, fuzzy_search};
use crate::resolve::ShortNames;
use crate::root::Root;

/// Name of the environment variable that activates the completion.
pub const VAR: &str = "COMPLETE";

fn load() -> Option<(Root, Config)> {
    let root = Root::find().ok()?;
    let config = Config::load_from(&root).ok()?;
    Some((root, config))
}

/// Completes managed repositories with their shortest names resolvable using `search_paths`.
/// An empty input lists all repositories; otherwise they are fuzzy-searched by their full names.
pub fn repositories(current: &OsStr) -> Vec<CompletionCandidate> {
    match (current.to_str(), load()) {
        (Some(current), Some((root, config))) => repository_candidates(&root, &config, current),
        _ => Vec::new(),
    }
}

fn repository_candidates(root: &Root, config: &Config, current: &str) -> Vec<CompletionCandidate> {
    let Ok(repositories) = Repositories::try_collect(root) else {
        return Vec::new();
    };

    let paths = repositories
        .into_iter()
        .map(|(path, _)| path)
        .collect::<Vec<_>>();
    let short_names = ShortNames::new(root, config, &paths);

    let candidate = |path: &crate::path::Path| {
        let short = short_names.get(path);
        let full = path.to_string();
        let help = (short != full).then(|| full.into());
        (short, help)
    };

    let candidates = match current.is_empty() {
        true => paths.iter().map(candidate).sorted().collect_vec(),
        _ => fuzzy_search(current, &paths)
            .into_iter()
            .map(candidate)
            .collect_vec(),
    };

    candidates
        .into_iter()
        .map(|(value, help)| CompletionCandidate::new(value).help(help))
        .collect()
}

/// Completes names of the configured profiles.
pub fn profiles() -> Vec<CompletionCandidate> {
    let Some((_, config)) = load() else {
        return Vec::new();
    };

    config
        .profiles
        .keys()
        .sorted()
        .map(CompletionCandidate::new)
        .collect()
}

/// Completes names of the configured applications, followed by commands in `PATH`.
pub fn applications(current: &OsStr) -> Vec<CompletionCandidate> {
    let Some(current) = current.to_str() else {
        return Vec::new();
    };

    let configured = load()
        .map(|(_, config)| {
            config
                .applications
                .iter()
                .filter(|(name, _)| name.starts_with(current))
                .map(|(name, app)| (name.clone(), app.cmd().to_string()))
                .sorted()
                .collect_vec()
        })
        .unwrap_or_default();

    let commands = commands(current)
        .into_iter()
        .filter(|c| !configured.iter().any(|(name, _)| name == c));

    configured
        .iter()
        .map(|(name, cmd)| CompletionCandidate::new(name).help(Some(format!("runs {cmd}").into())))
        .chain(commands.map(CompletionCandidate::new))
        .collect()
}

fn commands(prefix: &str) -> BTreeSet<String> {
    let Some(path) = var_os("PATH") else {
        return BTreeSet::new();
    };

    split_paths(&path)
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_string();
            let name = match cfg!(windows) {
                true => name.strip_suffix(".exe")?.to_string(),
                _ => name,
            };

            (name.starts_with(prefix) && is_executable::is_executable(entry.path())).then_some(name)
        })
        .collect()
}

/// Path to this executable to be called by the shell on completions.
///
/// Prefers the path found in `PATH` over the canonical path of the running executable, so that
/// the registration keeps working after package managers replace the versioned directory.
pub fn completer() -> String {
    let argv0 = std::env::args_os().next().map(PathBuf::from);
    let from_path = argv0
        .as_ref()
        .and_then(|argv0| match argv0.components().count() {
            1 => var_os("PATH").and_then(|path| {
                split_paths(&path)
                    .map(|dir| dir.join(argv0))
                    .find(|p| is_executable::is_executable(p))
            }),
            _ => std::env::current_dir().ok().map(|dir| dir.join(argv0)),
        });

    from_path
        .or_else(|| std::env::current_exe().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ghr".to_string())
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    fn values(candidates: &[CompletionCandidate]) -> Vec<String> {
        candidates
            .iter()
            .map(|c| c.get_value().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn complete_repositories() {
        let dir = tempfile::tempdir().unwrap();
        for d in [
            "github.com/siketyan/ghr",
            "github.com/my-org/tool",
            "gitlab.com/foo/bar",
        ] {
            create_dir_all(dir.path().join(d)).unwrap();
        }
        write(
            dir.path().join("ghr.toml"),
            r#"search_paths = ["github.com/siketyan"]"#,
        )
        .unwrap();

        let root = Root::from_path(dir.path());
        let config = Config::load_from(&root).unwrap();

        let all = repository_candidates(&root, &config, "");
        assert_eq!(
            vec!["ghr", "gitlab.com:foo/bar", "my-org/tool"],
            values(&all)
        );

        // Full names are shown as the help only when the value is shortened.
        let helps = all
            .iter()
            .map(|c| c.get_help().map(|h| h.to_string()))
            .collect::<Vec<_>>();
        assert_eq!(
            vec![
                Some("github.com:siketyan/ghr".to_string()),
                None,
                Some("github.com:my-org/tool".to_string()),
            ],
            helps,
        );

        // Searches by the full names, including the parts omitted from the values.
        assert_eq!(
            vec!["ghr"],
            values(&repository_candidates(&root, &config, "siketyan"))
        );
        assert_eq!(
            vec!["gitlab.com:foo/bar"],
            values(&repository_candidates(&root, &config, "gitlab"))
        );
    }

    #[test]
    fn complete_repositories_without_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root::from_path(dir.path().join("missing"));

        assert!(repository_candidates(&root, &Config::default(), "").is_empty());
    }
}
