use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use clap_complete::ArgValueCompleter;

use crate::complete;
use crate::config::Config;
use crate::path::Path;
use crate::resolve::Resolver;
use crate::root::Root;

#[derive(Debug, Parser)]
pub struct Cmd {
    /// URL or pattern of the repository to open application in.
    #[clap(add = ArgValueCompleter::new(complete::repositories))]
    repo: String,

    /// Name of the application entry.
    #[clap(add = ArgValueCompleter::new(complete::applications))]
    application: Option<String>,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = Config::load_from(&root)?;

        let url = Resolver::new(&root, &config).resolve_local(&self.repo)?;
        let path = PathBuf::from(Path::resolve(&root, &url));

        config
            .applications
            .open_or_intermediate_or_default(self.application.as_deref(), path)?;

        Ok(())
    }
}
