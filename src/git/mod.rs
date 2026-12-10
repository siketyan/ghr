mod config;
mod strategy;

pub mod exclude;

pub use config::Config;

use std::path::Path;

use anyhow::Result;

#[derive(Debug, Default)]
pub struct CloneOptions {
    pub recursive: Option<Option<String>>,
    pub single_branch: bool,
    pub origin: Option<String>,
    pub branch: Option<String>,
    pub no_checkout: bool,
    pub bare: bool,
    pub mirror: bool,
    pub sparse: bool,
    pub depth: Option<u32>,
    pub no_tags: bool,
    pub jobs: Option<u32>,
}

/// A line of the output from Git, passed to a callback as it arrives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output<'a> {
    /// A finished line.
    Line(&'a str),
    /// A line that will be overwritten by the next one, such as `Receiving objects:  42% ...`.
    Progress(&'a str),
}

pub trait CloneRepository {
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
        F: FnMut(Output<'_>);
}

pub trait ProbeRepository {
    /// Checks whether the repository exists and is accessible, without any interactive prompt.
    fn exists<U>(&self, url: U) -> bool
    where
        U: ToString;
}

pub trait Fetch {
    fn fetch<P, F>(&self, path: P, remote: impl Into<String>, output: F) -> Result<()>
    where
        P: AsRef<Path>,
        F: FnMut(Output<'_>);
}

pub trait CheckoutBranch {
    fn checkout_branch<P>(
        &self,
        path: P,
        branch: impl Into<String>,
        track: impl Into<Option<String>>,
    ) -> Result<()>
    where
        P: AsRef<Path>;
}
