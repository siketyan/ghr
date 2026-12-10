use std::collections::HashSet;
use std::path::PathBuf;
use std::thread;

use anyhow::{Error, Result, anyhow};
use itertools::Itertools;
use tracing::info;

use crate::config::Config;
use crate::git::ProbeRepository;
use crate::path::Path;
use crate::root::Root;
use crate::url::Url;

/// Resolves user inputs into repositories, following `search_paths` in the config.
pub struct Resolver<'a> {
    root: &'a Root,
    config: &'a Config,
}

impl<'a> Resolver<'a> {
    pub fn new(root: &'a Root, config: &'a Config) -> Self {
        Self { root, config }
    }

    /// Returns all repositories the input may refer to, in the order of precedence.
    pub fn candidates(&self, s: &str) -> Result<Vec<Url>> {
        Url::candidates(s, &self.config.patterns, &self.config.search_paths)
    }

    /// Resolves the input into a repository that exists in local.
    pub fn resolve_local(&self, s: &str) -> Result<Url> {
        let candidates = self.candidates(s)?;
        self.find_local(&candidates).ok_or_else(|| {
            self.not_found(
                s,
                "Could not find the repository in local. Did you clone it?",
                &candidates,
            )
        })
    }

    /// Resolves the input into a repository in local if it exists,
    /// otherwise into the most preferred candidate.
    pub fn resolve_local_or_first(&self, s: &str) -> Result<Url> {
        let mut candidates = self.candidates(s)?;
        Ok(match self.find_local(&candidates) {
            Some(url) => url,
            _ => candidates.remove(0),
        })
    }

    /// Resolves the input into a repository in local if it exists,
    /// otherwise into the most preferred candidate that exists on its remote.
    pub fn resolve_remote(&self, s: &str) -> Result<Url> {
        let mut candidates = self.candidates(s)?;
        if let Some(url) = self.find_local(&candidates) {
            return Ok(url);
        }

        if candidates.len() == 1 {
            return Ok(candidates.remove(0));
        }

        info!("Searching for '{}' in {} remote(s)...", s, candidates.len(),);

        // Probes all candidates in parallel, then picks the first one in the order of precedence.
        let strategy = &self.config.git.strategy.clone;
        let found = thread::scope(|scope| {
            candidates
                .iter()
                .map(|url| scope.spawn(move || strategy.exists(url)))
                .collect_vec()
                .into_iter()
                .map(|handle| handle.join().unwrap_or_default())
                .collect_vec()
        });

        match found.iter().position(|f| *f) {
            Some(i) => Ok(candidates.remove(i)),
            _ => Err(self.not_found(
                s,
                "Could not find the repository on any remote.",
                &candidates,
            )),
        }
    }

    fn find_local(&self, candidates: &[Url]) -> Option<Url> {
        candidates
            .iter()
            .find(|url| PathBuf::from(Path::resolve(self.root, url)).is_dir())
            .cloned()
    }

    fn not_found(&self, s: &str, message: &str, candidates: &[Url]) -> Error {
        anyhow!(
            "{} (input: {}, tried: {})",
            message,
            s,
            candidates
                .iter()
                .map(|url| Path::resolve(self.root, url).to_string())
                .join(", "),
        )
    }
}

/// Computes the shortest names of local repositories that resolve back to themselves.
pub struct ShortNames<'a> {
    resolver: Resolver<'a>,
    existing: HashSet<(String, String, String)>,
}

impl<'a> ShortNames<'a> {
    pub fn new<'p>(
        root: &'a Root,
        config: &'a Config,
        paths: impl IntoIterator<Item = &'p Path<'p>>,
    ) -> Self {
        Self {
            resolver: Resolver::new(root, config),
            existing: paths
                .into_iter()
                .map(|p| (p.host.clone(), p.owner.clone(), p.repo.clone()))
                .collect(),
        }
    }

    pub fn get(&self, path: &Path) -> String {
        let key = (path.host.clone(), path.owner.clone(), path.repo.clone());

        [path.repo.clone(), format!("{}/{}", path.owner, path.repo)]
            .into_iter()
            .find(|name| {
                self.resolver
                    .candidates(name)
                    .ok()
                    .and_then(|candidates| {
                        candidates
                            .into_iter()
                            .map(|u| (u.host.to_string(), u.owner, u.repo))
                            .find(|k| self.existing.contains(k))
                    })
                    .is_some_and(|k| k == key)
            })
            .unwrap_or_else(|| path.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::fs::create_dir_all;

    use super::*;
    use crate::repository::Repositories;

    fn setup(dirs: &[&str], config: &str) -> (tempfile::TempDir, Root, Config) {
        let dir = tempfile::tempdir().unwrap();
        for d in dirs {
            create_dir_all(dir.path().join(d)).unwrap();
        }
        std::fs::write(dir.path().join("ghr.toml"), config).unwrap();

        let root = Root::from_path(dir.path());
        let config = Config::load_from(&root).unwrap();
        (dir, root, config)
    }

    fn name(url: &Url) -> String {
        format!("{}:{}/{}", url.host, url.owner, url.repo)
    }

    #[test]
    fn resolve_local_follows_search_paths_in_order() {
        let (_dir, root, config) = setup(
            &[
                "github.com/my-org/app",
                "github.com/my-org/tool",
                "github.com/siketyan/tool",
            ],
            r#"search_paths = ["github.com/siketyan", "github.com/my-org"]"#,
        );
        let resolver = Resolver::new(&root, &config);

        assert_eq!(
            "github.com:my-org/app",
            name(&resolver.resolve_local("app").unwrap())
        );
        assert_eq!(
            "github.com:siketyan/tool",
            name(&resolver.resolve_local("tool").unwrap())
        );
        assert_eq!(
            "github.com:my-org/tool",
            name(&resolver.resolve_local("my-org/tool").unwrap()),
        );
        assert!(resolver.resolve_local("missing").is_err());
    }

    #[test]
    fn resolve_local_or_first_falls_back_to_first_candidate() {
        let (_dir, root, config) = setup(
            &["github.com/my-org/app"],
            r#"search_paths = ["github.com/siketyan", "github.com/my-org"]"#,
        );
        let resolver = Resolver::new(&root, &config);

        assert_eq!(
            "github.com:my-org/app",
            name(&resolver.resolve_local_or_first("app").unwrap()),
        );
        assert_eq!(
            "github.com:siketyan/new",
            name(&resolver.resolve_local_or_first("new").unwrap()),
        );
    }

    #[test]
    fn resolve_remote_prefers_local_and_skips_probing_single_candidate() {
        let (_dir, root, config) = setup(
            &["github.com/my-org/app"],
            r#"search_paths = ["github.com/siketyan", "github.com/my-org"]"#,
        );
        let resolver = Resolver::new(&root, &config);

        assert_eq!(
            "github.com:my-org/app",
            name(&resolver.resolve_remote("app").unwrap())
        );
        assert_eq!(
            "example.invalid:foo/bar",
            name(&resolver.resolve_remote("example.invalid:foo/bar").unwrap()),
        );
    }

    #[test]
    fn short_names_resolve_back_to_themselves() {
        let (_dir, root, config) = setup(
            &[
                "github.com/siketyan/ghr",
                "github.com/siketyan/tool",
                "github.com/my-org/tool",
                "github.com/my-org/app",
                "github.com/other/lib",
                "ghe.example.com/team/svc",
                "gitlab.com/foo/bar",
            ],
            r#"search_paths = ["github.com/siketyan", "github.com/my-org", "ghe.example.com"]"#,
        );

        let repositories = Repositories::try_collect(&root).unwrap();
        let paths = repositories.into_iter().map(|(p, _)| p).collect_vec();
        let short = ShortNames::new(&root, &config, &paths);
        let resolver = Resolver::new(&root, &config);

        let get = |host: &str, owner: &str, repo: &str| {
            let path = paths
                .iter()
                .find(|p| p.host == host && p.owner == owner && p.repo == repo)
                .unwrap();
            short.get(path)
        };

        assert_eq!("ghr", get("github.com", "siketyan", "ghr"));
        assert_eq!("tool", get("github.com", "siketyan", "tool"));
        assert_eq!("my-org/tool", get("github.com", "my-org", "tool"));
        assert_eq!("app", get("github.com", "my-org", "app"));
        assert_eq!("other/lib", get("github.com", "other", "lib"));
        assert_eq!("team/svc", get("ghe.example.com", "team", "svc"));
        assert_eq!("gitlab.com:foo/bar", get("gitlab.com", "foo", "bar"));

        for path in &paths {
            let url = resolver.resolve_local(&short.get(path)).unwrap();
            assert_eq!(path.to_string(), Path::resolve(&root, &url).to_string());
        }
    }
}
