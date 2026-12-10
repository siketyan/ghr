use std::io::{read_to_string, stdin};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use git2::{BranchType, ErrorCode, Repository as GitRepository};
use tracing::info;

use crate::cmd::clone;
use crate::config::Config;
use crate::git::{CheckoutBranch, Fetch, Output};
use crate::path::Path;
use crate::root::Root;
use crate::sync::{File, Ref, Repository};
use crate::ui::Task;
use crate::url::Url;

#[derive(Debug, Parser)]
pub struct Cmd {}

impl Cmd {
    pub async fn run(self) -> Result<()> {
        let root = Root::find()?;
        let config = Config::load_from(&root)?;
        let file = toml::from_str::<File>(read_to_string(stdin())?.as_str())?;

        for Repository {
            host,
            owner,
            repo,
            r#ref,
            remotes,
        } in file.repositories
        {
            let origin = remotes.iter().find(|r| {
                Url::from_str(&r.url, &config.patterns)
                    .ok()
                    .map(|u| u.host.to_string() == host)
                    .unwrap_or_default()
            });

            clone::Cmd {
                repo: vec![
                    origin
                        .map(|r| r.url.to_string())
                        .unwrap_or_else(|| format!("{}:{}/{}", host, owner, repo)),
                ],
                origin: origin.map(|r| r.name.to_string()),
                ..Default::default()
            }
            .run()
            .await?;

            let path = PathBuf::from(Path::new(&root, host, owner, repo));
            let repo = GitRepository::open(&path)?;

            for remote in remotes {
                if let Err(e) = repo.remote(&remote.name, &remote.url).and_then(|_| {
                    match remote.push_url.as_deref() {
                        // Setting None deletes the key, which fails on a remote just created.
                        Some(url) => repo.remote_set_pushurl(&remote.name, Some(url)),
                        _ => Ok(()),
                    }
                }) {
                    match e.code() {
                        ErrorCode::Exists => (),
                        _ => return Err(e.into()),
                    }
                }

                let task = Task::new(format!("Fetching from remote: {}", remote.name));
                config
                    .git
                    .strategy
                    .fetch
                    .fetch(&path, &remote.name, |o| match o {
                        Output::Line(l) => task.line(l),
                        Output::Progress(l) => task.progress(l),
                    })
                    .with_context(|| format!("Could not fetch from {}", remote.name))?;
                task.done();
            }

            match r#ref {
                Some(Ref::Remote(r)) => {
                    repo.checkout_tree(&repo.revparse_single(&r.name)?, None)?;

                    info!("Successfully checked out a remote ref: {}", &r.name);
                }
                Some(Ref::Branch(b)) => match repo.find_branch(&b.name, BranchType::Local) {
                    // The branch exists already, such as the default branch created by cloning.
                    // Switch to it as is, not to lose any local commits on it.
                    Ok(mut branch) => {
                        // Track the recorded upstream, which can differ from what cloning set.
                        branch.set_upstream(Some(&b.upstream))?;

                        let reference = branch.into_reference();
                        if repo.head()?.name() != reference.name() {
                            repo.checkout_tree(&reference.peel_to_commit()?.into_object(), None)?;
                            repo.set_head(reference.name().unwrap_or_default())?;
                        }

                        info!("Successfully checked out an existing branch: {}", &b.name);
                    }
                    Err(e) if e.code() == ErrorCode::NotFound => {
                        config.git.strategy.checkout.checkout_branch(
                            &path,
                            &b.name,
                            Some(b.upstream.to_string()),
                        )?;

                        info!("Successfully checked out a branch: {}", &b.name);
                    }
                    Err(e) => return Err(e.into()),
                },
                _ => (),
            }
        }

        Ok(())
    }
}
