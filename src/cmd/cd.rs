use anyhow::{Result, bail};
use clap::Parser;
use clap_complete::ArgValueCompleter;

use crate::complete;

#[derive(Debug, Parser)]
pub struct Cmd {
    /// URL or pattern of the repository where to change directory to.
    #[clap(add = ArgValueCompleter::new(complete::repositories))]
    repo: String,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        bail!("Shell extension is not configured correctly.")
    }
}
