use std::future::ready;
use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use clap_complete::ArgValueCompleter;
use console::style;
use dialoguer::Confirm;
use tracing::info;

use crate::complete;
use crate::config::Config;
use crate::console::Spinner;
use crate::path::Path;
use crate::resolve::Resolver;
use crate::root::Root;

#[derive(Debug, Parser)]
pub struct Cmd {
    /// URL or pattern of the repository to delete.
    #[clap(add = ArgValueCompleter::new(complete::repositories))]
    repo: Vec<String>,
}

impl Cmd {
    pub async fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = Config::load_from(&root)?;

        let resolver = Resolver::new(&root, &config);
        let urls = self
            .repo
            .iter()
            .map(|repo| resolver.resolve_local(repo))
            .collect::<Result<Vec<_>>>()?;

        for url in urls.iter() {
            info!(
                "This will delete: {}",
                PathBuf::from(Path::resolve(&root, url)).to_string_lossy(),
            );
        }

        if !Confirm::new()
            .with_prompt(format!(
                "{} Content of the repository will be deleted permanently. Are you sure want to continue?",
                style("CHECK").dim(),
            ))
            .interact()?
        {
            return Ok(());
        }

        for url in urls {
            let path = PathBuf::from(Path::resolve(&root, &url));

            Spinner::new("Deleting the repository...")
                .spin_while(|| ready(std::fs::remove_dir_all(&path).map_err(anyhow::Error::from)))
                .await?;

            info!(
                "Deleted the repository successfully: {}",
                path.to_string_lossy(),
            );
        }

        Ok(())
    }
}
