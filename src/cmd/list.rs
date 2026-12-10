use anyhow::Result;
use clap::Parser;
use itertools::Itertools;
use std::path::PathBuf;

use crate::config::Config;
use crate::repository::Repositories;
use crate::resolve::ShortNames;
use crate::root::Root;

#[derive(Debug, Parser)]
pub struct Cmd {
    /// Lists repositories without their hosts.
    #[clap(long)]
    no_host: bool,

    /// Lists repositories without their owners.
    #[clap(long)]
    no_owner: bool,

    /// Lists repositories as full paths instead of their names.
    #[clap(short, long)]
    path: bool,

    /// Lists repositories with their shortest names resolvable using `search_paths`.
    #[clap(short, long, conflicts_with_all = ["no_host", "no_owner", "path"])]
    short: bool,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = match self.short {
            true => Config::load_from(&root)?,
            _ => Config::default(),
        };

        let paths = Repositories::try_collect(&root)?
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>();
        let short_names = ShortNames::new(&root, &config, &paths);

        paths
            .iter()
            .map(|path| match (self.path, self.short) {
                (true, _) => PathBuf::from(path).to_string_lossy().to_string(),
                (_, true) => short_names.get(path),
                _ => path.to_string_with(!self.no_host, !self.no_owner),
            })
            .sorted()
            .for_each(|path| println!("{}", path));

        Ok(())
    }
}
