use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use anyhow::Result;
use serde::Deserialize;

use crate::process::{self, Output};

/// A command to run in a repository, such as installing its dependencies after cloning.
#[derive(Debug, Deserialize)]
pub struct Script {
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
}

impl Script {
    /// Runs the script in the repository, passing its output to the callback as it arrives.
    /// `%p` in the arguments is replaced with the path to the repository.
    pub fn run<P, F>(&self, path: P, output: F) -> Result<()>
    where
        P: AsRef<Path>,
        F: FnMut(Output<'_>) + Send,
    {
        let path = path.as_ref();
        let args = self.args.iter().map(|arg| match arg.as_str() {
            "%p" => path.to_string_lossy().to_string(),
            _ => arg.to_string(),
        });

        process::run(Command::new(&self.cmd).args(args).current_dir(path), output)
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct Scripts {
    #[serde(flatten)]
    map: HashMap<String, Script>,
}

impl Scripts {
    pub fn get(&self, name: &str) -> Option<&Script> {
        self.map.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_scripts() {
        let scripts = toml::from_str::<Scripts>(
            r#"
            [npm]
            cmd = "npm"
            args = ["ci"]

            [direnv]
            cmd = "direnv"
            "#,
        )
        .unwrap();

        let npm = scripts.get("npm").unwrap();
        assert_eq!("npm", npm.cmd);
        assert_eq!(vec!["ci"], npm.args);
        assert!(scripts.get("direnv").unwrap().args.is_empty());
        assert!(scripts.get("unknown").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn run_script_in_repository() {
        let dir = tempfile::tempdir().unwrap();
        let script = toml::from_str::<Script>(
            r#"
            cmd = "sh"
            args = ["-c", "pwd; echo \"$0\"", "%p"]
            "#,
        )
        .unwrap();

        let mut lines = Vec::new();
        script
            .run(dir.path(), |o| {
                if let Output::Line(l) = o {
                    lines.push(l.to_string());
                }
            })
            .unwrap();

        let path = dir.path().canonicalize().unwrap();
        assert_eq!(
            vec![path.to_string_lossy(), dir.path().to_string_lossy()],
            lines,
        );
    }
}
