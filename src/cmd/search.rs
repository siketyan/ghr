use anyhow::Result;
use clap::Parser;

use crate::config::Config;
use crate::repository::{Repositories, fuzzy_search};
use crate::resolve::ShortNames;
use crate::root::Root;

#[derive(Debug, Parser)]
pub struct Cmd {
    query: String,

    /// Prints repositories with their shortest names resolvable using `search_paths`.
    #[clap(short, long)]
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

        // Matches against the full names, so that any part of the name can be searched.
        for path in fuzzy_search(&self.query, &paths) {
            match self.short {
                true => println!("{}", short_names.get(path)),
                _ => println!("{}", path),
            }
        }

        Ok(())
    }
}
