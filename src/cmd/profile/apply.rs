use anyhow::{Result, anyhow};
use clap::Parser;
use clap_complete::ArgValueCandidates;
use console::style;
use git2::Repository;
use tracing::info;

use crate::complete;
use crate::config::Config;

#[derive(Debug, Parser)]
pub struct Cmd {
    // Name of the profile to apply.
    #[clap(add = ArgValueCandidates::new(complete::profiles))]
    name: String,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        let config = Config::load()?;
        let profile = config
            .profiles
            .get(&self.name)
            .ok_or_else(|| anyhow!("Unknown profile: {}", self.name))?;

        let repo = Repository::open_from_env()?;
        profile.apply(&repo)?;

        info!(
            "Attached profile [{}] successfully.",
            style(self.name).bold()
        );

        Ok(())
    }
}
