use anyhow::{Result, anyhow};
use clap::Parser;
use clap_complete::ArgValueCandidates;
use itertools::Itertools;

use crate::complete;
use crate::config::Config;

#[derive(Debug, Parser)]
pub struct Cmd {
    // Name of the profile to show.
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

        profile
            .configs
            .iter()
            .sorted_by_key(|(k, _)| k.to_string())
            .for_each(|(k, v)| {
                println!(r#"{} = "{}""#, k, v);
            });

        Ok(())
    }
}
