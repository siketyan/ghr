use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_hofs::iter::AsyncMapExt;
use clap::Parser;
use console::style;
use git2::Repository;
use tokio::task::block_in_place;
use tokio::time::sleep;
use tokio_stream::StreamExt;
use tracing::{Instrument, info, warn};

use crate::config::Config;
use crate::git::{CloneOptions, CloneRepository, Output};
use crate::path::Path;
use crate::resolve::Resolver;
use crate::root::Root;
use crate::ui::Task;
use crate::url::Url;

// Constant values taken from implementation of GitHub Cli (gh)
// ref: https://github.com/cli/cli/blob/350011/pkg/cmd/repo/fork/fork.go#L328-L344
const CLONE_RETRY_COUNT: u32 = 3;
const CLONE_RETRY_DURATION: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Parser)]
pub struct Cmd {
    /// URL or pattern of the repository to clone.
    pub(crate) repo: Vec<String>,

    /// Forks the repository in the specified owner (organisation) and clones the forked repo.
    #[clap(long)]
    pub(crate) fork: Option<Option<String>>,

    /// Clones multiple repositories in parallel.
    #[clap(short, long)]
    pub(crate) parallel: bool,

    /// Clones their submodules recursively.
    #[clap(short, long, alias = "recurse-submodules")]
    pub(crate) recursive: Option<Option<String>>,

    /// Clones only the default branch.
    #[clap(long)]
    pub(crate) single_branch: bool,

    /// Uses this name instead of `origin` for the upstream remote.
    #[clap(short, long)]
    pub(crate) origin: Option<String>,

    /// Points the specified branch instead of the default branch after cloned the repository.
    #[clap(short, long)]
    pub(crate) branch: Option<String>,

    /// Does not check out HEAD after cloning the repository.
    #[clap(short, long)]
    pub(crate) no_checkout: bool,

    /// Makes a bare repository in `<repo>.git`, which has no working tree.
    #[clap(long, conflicts_with_all = ["cd", "open"])]
    pub(crate) bare: bool,

    /// Sets up a mirror of the repository in `<repo>.git`. This implies `--bare`.
    #[clap(long, conflicts_with_all = ["cd", "open"])]
    pub(crate) mirror: bool,

    /// Initialises the sparse-checkout file to check out only the files in the top directory.
    #[clap(long)]
    pub(crate) sparse: bool,

    /// Creates a shallow clone with the history truncated to the specified number of commits.
    #[clap(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) depth: Option<u32>,

    /// Does not clone any tags.
    #[clap(long)]
    pub(crate) no_tags: bool,

    /// Number of submodules fetched at the same time.
    #[clap(short, long, value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) jobs: Option<u32>,

    /// Runs the script defined as `[scripts.<SCRIPT>]` in ghr.toml, in the repository after cloning.
    /// Specify this multiple times to run scripts in order.
    #[clap(long = "run", value_name = "SCRIPT")]
    pub(crate) scripts: Vec<String>,

    /// Change directory after cloning the repository (Shell extension required).
    /// Prints the path to the repository to stdout, which is the last one if cloning many.
    #[clap(long)]
    pub(crate) cd: bool,

    /// Opens the directory after cloning the repository.
    #[clap(long)]
    pub(crate) open: Option<Option<String>>,
}

impl Cmd {
    pub async fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = Config::load_from(&root)?;

        // Check the scripts before cloning anything, not to stop halfway.
        for script in &self.scripts {
            if config.scripts.get(script).is_none() {
                bail!("Script not found: {script}. Define it as `[scripts.{script}]` in ghr.toml.",);
            }
        }

        let urls = self
            .repo
            .iter()
            .async_map(|repo| self.url(&root, &config, repo))
            .collect::<Result<Vec<_>>>()
            .await?;

        let cd = self.cd;
        let results = match self.parallel {
            true => self.clone_parallel(root, config, urls).await?,
            _ => self.clone_serial(&root, &config, urls).await?,
        };

        // The shell extension changes directory to the path printed here.
        let last = results.last().map(|r| r.path.clone());

        results.into_iter().for_each(
            |CloneResult {
                 path,
                 profile,
                 scripts,
                 open,
             }| {
                info!(
                    "Cloned a repository successfully to: {}",
                    path.to_string_lossy(),
                );

                if let Some(name) = profile {
                    info!(
                        "\t-> Attached profile [{}] successfully.",
                        style(name).for_stderr().bold()
                    );
                }

                for script in scripts {
                    info!("\t-> Ran script [{}] successfully.", style(script).bold());
                }

                if let Some(app) = open {
                    info!(
                        "\t-> Opened the repository in [{}] successfully.",
                        style(&app).for_stderr().bold(),
                    );
                }
            },
        );

        if let (true, Some(path)) = (cd, last) {
            println!("{}", path.to_string_lossy());
        }

        Ok(())
    }

    async fn url(&self, root: &Root, config: &Config, repo: &str) -> Result<Url> {
        let mut url = Resolver::new(root, config).resolve_remote(repo)?;

        if let Some(owner) = &self.fork {
            info!("Forking from '{}'", url.to_string());

            let platform = config
                .platforms
                .find(&url)
                .ok_or_else(|| anyhow!("Could not find a platform to fork on."))?
                .try_into_platform()?;

            url = Url::from_str(&platform.fork(&url, owner.clone()).await?, &config.patterns)?;
        }

        Ok(url)
    }

    async fn clone_serial(
        self,
        root: &Root,
        config: &Config,
        urls: Vec<Url>,
    ) -> Result<Vec<CloneResult>> {
        urls.into_iter()
            .async_map(|url| self.clone(root, config, url))
            .collect::<Result<Vec<_>>>()
            .await
    }

    async fn clone_parallel(
        self,
        root: Root,
        config: Config,
        urls: Vec<Url>,
    ) -> Result<Vec<CloneResult>> {
        let this = Arc::new(self);
        let root = Arc::new(root);
        let config = Arc::new(config);

        let handles = urls
            .into_iter()
            .map(|url| {
                let this = Arc::clone(&this);
                let root = Arc::clone(&root);
                let config = Arc::clone(&config);

                tokio::spawn(async move { this.as_ref().clone(&root, &config, url).await })
            })
            .collect::<Vec<_>>();

        // Wait for all the tasks to finish, even if some of them have failed.
        let mut results = Vec::with_capacity(handles.len());
        for handle in handles {
            results.push(handle.await?);
        }

        results.into_iter().collect()
    }

    async fn clone(&self, root: &Root, config: &Config, url: Url) -> Result<CloneResult> {
        let name = format!("{}/{}/{}", url.host, url.owner, url.repo);
        let task = Task::new(name.clone());
        let span = task.span();

        let mut result = match self
            .clone_in_task(root, config, url, &task)
            .instrument(span)
            .await
        {
            Ok(result) => {
                task.done();
                result
            }
            Err(e) => return Err(e.context(format!("Could not clone {name}"))),
        };

        // Run the scripts before opening the repository, so that it opens ready to work on.
        for script in &self.scripts {
            self.run_script(config, &name, script, &result.path)?;
            result.scripts.push(script.to_string());
        }

        if let Some(app) = &self.open {
            config
                .applications
                .open_or_intermediate_or_default(app.as_deref(), &result.path)?;

            result.open = Some(app.as_deref().unwrap_or("<default>").to_string());
        }

        Ok(result)
    }

    fn run_script(
        &self,
        config: &Config,
        name: &str,
        script: &str,
        path: &std::path::Path,
    ) -> Result<()> {
        let task = Task::new(format!("{name}: {script}"));
        let Some(s) = config.scripts.get(script) else {
            bail!("Script not found: {script}");
        };

        // The script blocks the thread, so let the runtime move other tasks to another thread.
        block_in_place(|| {
            s.run(path, |o| match o {
                Output::Line(l) => task.line(l),
                Output::Progress(l) => task.progress(l),
            })
        })
        .with_context(|| format!("Could not run the script {script} in {name}"))?;

        task.done();
        Ok(())
    }

    async fn clone_in_task(
        &self,
        root: &Root,
        config: &Config,
        url: Url,
        task: &Task,
    ) -> Result<CloneResult> {
        let mut path = Path::resolve(root, &url);
        if self.bare || self.mirror {
            // Like `git clone --bare`, distinguish a bare repository from one with a working tree.
            path.repo = format!("{}.git", path.repo);
        }

        let path = PathBuf::from(path);
        let profile = config
            .rules
            .resolve(&url)
            .and_then(|r| config.profiles.resolve(&r.profile));

        if path.exists() {
            warn!("Directory already exists. Skipping cloning the repository...");
        } else {
            let options = CloneOptions {
                recursive: self.recursive.clone(),
                single_branch: self.single_branch,
                origin: self.origin.clone(),
                branch: self.branch.clone(),
                no_checkout: self.no_checkout,
                bare: self.bare,
                mirror: self.mirror,
                sparse: self.sparse,
                depth: self.depth,
                no_tags: self.no_tags,
                jobs: self.jobs,
            };

            let mut retries = 0;
            // Git blocks the thread, so let the runtime move other tasks to another thread.
            while let Err(e) = block_in_place(|| {
                config.git.strategy.clone.clone_repository(
                    url.clone(),
                    &path,
                    &options,
                    |o| match o {
                        Output::Line(l) => task.line(l),
                        Output::Progress(l) => task.progress(l),
                    },
                )
            }) {
                retries += 1;
                if self.fork.is_none() || retries > CLONE_RETRY_COUNT {
                    return Err(e);
                } else {
                    warn!(
                        "Cloning failed. Retrying in {} seconds",
                        CLONE_RETRY_DURATION.as_secs(),
                    );
                    sleep(CLONE_RETRY_DURATION).await;
                }
            }
        }

        let repo = Repository::open(&path)?;
        let profile = if let Some((name, p)) = profile {
            p.apply(&repo)?;
            Some(name.to_string())
        } else {
            None
        };

        Ok(CloneResult {
            path: repo.workdir().unwrap_or(repo.path()).to_path_buf(),
            profile,
            scripts: Vec::new(),
            open: None,
        })
    }
}

struct CloneResult {
    path: PathBuf,
    profile: Option<String>,
    scripts: Vec<String>,
    open: Option<String>,
}
