use anyhow::Result;
use clap::Parser;
use itertools::Itertools;
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};

use crate::config::Config as GhrConfig;
use crate::path::Path;
use crate::repository::Repositories;
use crate::resolve::ShortNames;
use crate::root::Root;

const MIN_SCORE: u32 = 50;

/// A repository with its full name, which is matched against the query.
struct Candidate<'a, 'p> {
    name: String,
    path: &'a Path<'p>,
}

impl AsRef<str> for Candidate<'_, '_> {
    fn as_ref(&self) -> &str {
        &self.name
    }
}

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
            true => GhrConfig::load_from(&root)?,
            _ => GhrConfig::default(),
        };

        let paths = Repositories::try_collect(&root)?
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>();
        let short_names = ShortNames::new(&root, &config, &paths);

        let mut matcher = Matcher::new(Config::DEFAULT);
        let pattern = Pattern::new(
            &self.query,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );

        // Matches against the full names, so that any part of the name can be searched.
        let matches = pattern.match_list(
            paths.iter().map(|path| Candidate {
                name: path.to_string(),
                path,
            }),
            &mut matcher,
        );

        matches
            .into_iter()
            .filter(|(_, score)| *score > MIN_SCORE)
            .sorted_by_key(|(_, score)| -i64::from(*score))
            .for_each(|(c, _)| match self.short {
                true => println!("{}", short_names.get(c.path)),
                _ => println!("{}", c.name),
            });

        Ok(())
    }
}
