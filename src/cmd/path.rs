use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Result, anyhow};
use clap::Parser;
use clap_complete::ArgValueCompleter;

use crate::complete;
use crate::config::Config;
use crate::path::{PartialPath, Path};
use crate::resolve::Resolver;
use crate::root::Root;
use crate::search_path::{SearchPath, SearchPaths};
use crate::url::{Host, Url};

#[derive(Debug, Parser)]
pub struct Cmd {
    /// Shows the relative path from the root instead of absolute one.
    #[clap(short, long)]
    relative: bool,

    /// Remote host of the repository.
    /// Defaults to github.com.
    #[clap(long)]
    host: Option<String>,

    /// Owner name of the repository.
    /// When omitted, the repository is searched in `search_paths`.
    #[clap(short, long)]
    owner: Option<String>,

    /// Repository name.
    #[clap(add = ArgValueCompleter::new(complete::repositories))]
    repo: Option<String>,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = Config::load_from(&root)?;

        let path = if let Some(repo) = self.repo.as_deref() {
            let url = match self.owner.as_deref() {
                Some(owner) => {
                    let host = self
                        .host
                        .clone()
                        .unwrap_or_else(|| Host::GitHub.to_string());
                    let search_paths =
                        SearchPaths::from(vec![SearchPath::from_str(&format!("{host}/{owner}"))?]);

                    Url::candidates(repo, &config.patterns, &search_paths)?.remove(0)
                }
                _ => Resolver::new(&root, &config).resolve_local(repo)?,
            };

            PathBuf::from(Path::resolve(&root, &url))
        } else {
            PathBuf::from(PartialPath {
                root: &root,
                host: match self.owner.is_some() || self.repo.is_some() {
                    true => self.host.or_else(|| Some(Host::GitHub.to_string())),
                    _ => self.host,
                },
                owner: self.owner,
                repo: None,
            })
        };

        if !path.exists() || !path.is_dir() {
            return Err(anyhow!(
                "The path does not exist or is not a directory. Did you cloned the repository?"
            ));
        }

        println!(
            "{}",
            match self.relative {
                true => path.strip_prefix(root.path())?.to_string_lossy(),
                _ => path.to_string_lossy(),
            },
        );

        Ok(())
    }
}
