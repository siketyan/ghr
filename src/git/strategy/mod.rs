mod cli;

pub use cli::Cli;

use std::path::Path;

use serde::Deserialize;

use crate::git::{CheckoutBranch, CloneOptions, CloneRepository, Fetch, Output, ProbeRepository};

#[derive(Debug, Default, Deserialize)]
pub enum Strategy {
    #[default]
    Cli,
}

impl CloneRepository for Strategy {
    fn clone_repository<U, P, F>(
        &self,
        url: U,
        path: P,
        options: &CloneOptions,
        output: F,
    ) -> anyhow::Result<()>
    where
        U: ToString,
        P: AsRef<Path>,
        F: FnMut(Output<'_>) + Send,
    {
        match self {
            Self::Cli => Cli.clone_repository(url, path, options, output),
        }
    }
}

impl ProbeRepository for Strategy {
    fn exists<U>(&self, url: U) -> bool
    where
        U: ToString,
    {
        match self {
            Self::Cli => Cli.exists(url),
        }
    }
}

impl Fetch for Strategy {
    fn fetch<P, F>(&self, path: P, remote: impl Into<String>, output: F) -> anyhow::Result<()>
    where
        P: AsRef<Path>,
        F: FnMut(Output<'_>) + Send,
    {
        match self {
            Self::Cli => Cli.fetch(path, remote, output),
        }
    }
}

impl CheckoutBranch for Strategy {
    fn checkout_branch<P>(
        &self,
        path: P,
        branch: impl Into<String>,
        track: impl Into<Option<String>>,
    ) -> anyhow::Result<()>
    where
        P: AsRef<Path>,
    {
        match self {
            Self::Cli => Cli.checkout_branch(path, branch, track),
        }
    }
}
