use std::convert::Infallible;
use std::fmt::{Display, Formatter};
use std::str::FromStr;

use anyhow::{Error, Result, anyhow, bail};
use itertools::FoldWhile;
use itertools::Itertools;
use regex::Regex;
use serde::Deserialize;
use serde_with::DeserializeFromStr;

use crate::search_path::SearchPaths;

const GITHUB_COM: &str = "github.com";

const GIT_EXTENSION: &str = ".git";
const EXTENSIONS: &[&str] = &[GIT_EXTENSION];

macro_rules! lazy_static {
    ($(static ref $name:ident : $ty:ty = $value:expr ;)*) => {
        $(
            #[doc(hidden)]
            #[allow(dead_code, non_camel_case_types, clippy::upper_case_acronyms)]
            struct $name { __private: () }

            impl ::std::ops::Deref for $name {
                type Target = $ty;

                fn deref(&self) -> &Self::Target {
                    use std::sync::OnceLock;
                    static LAZY: OnceLock<$ty> = OnceLock::new();
                    LAZY.get_or_init(|| $value)
                }
            }

            #[allow(non_camel_case_types)]
            const $name: $name = $name { __private: () };
        )*
    };
}

lazy_static! {
    static ref SSH: Pattern = Pattern::from(
        Regex::new(r"^(?P<user>[0-9A-Za-z\-]+)@(?P<host>[0-9A-Za-z\.\-]+):(?P<owner>[0-9A-Za-z_\.\-]+)/(?P<repo>[0-9A-Za-z_\.\-]+)$")
            .unwrap(),
    )
        .with_scheme(Scheme::Ssh)
        .with_infer();

    static ref HOST_ORG_REPO: Pattern = Pattern::from(
        Regex::new(r"^(?P<host>[0-9A-Za-z\.\-]+)[:/](?P<owner>[0-9A-Za-z_\.\-]+)/(?P<repo>[0-9A-Za-z_\.\-]+)$")
            .unwrap(),
    )
        .with_infer();

    static ref ORG_REPO: Pattern = Pattern::from(
        Regex::new(r"^(?P<owner>[0-9A-Za-z_\.\-]+)/(?P<repo>[0-9A-Za-z_\.\-]+)$")
            .unwrap(),
    )
        .with_infer();

    static ref REPO: Pattern = Pattern::from(
        Regex::new(r"^(?P<repo>[0-9A-Za-z_\.\-]+)$")
            .unwrap(),
    )
        .with_infer();
}

#[derive(Debug)]
pub struct Match {
    pub vcs: Option<Vcs>,
    pub scheme: Option<Scheme>,
    pub user: Option<String>,
    pub host: Option<Host>,
    pub owner: Option<String>,
    pub repo: String,
    pub raw: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pattern {
    #[serde(with = "serde_regex")]
    regex: Regex,
    vcs: Option<Vcs>,
    scheme: Option<Scheme>,
    user: Option<String>,
    host: Option<Host>,
    owner: Option<String>,
    url: Option<String>,
    infer: Option<bool>,
}

impl Pattern {
    #[inline]
    pub fn with_scheme(mut self, s: Scheme) -> Self {
        self.scheme = Some(s);
        self
    }

    #[inline]
    pub fn with_infer(mut self) -> Self {
        self.infer = Some(true);
        self
    }

    pub fn matches(&self, s: &str) -> Option<Match> {
        self.regex.captures(s).and_then(|c| {
            let repo = match c.name("repo") {
                Some(v) => v.as_str().to_string(),
                _ => return None,
            };

            let mut m = Match {
                vcs: c
                    .name("vcs")
                    .and_then(|v| Vcs::from_str(v.as_str()).ok())
                    .or(self.vcs),
                scheme: c
                    .name("scheme")
                    .and_then(|v| Scheme::from_str(v.as_str()).ok())
                    .or(self.scheme),
                user: c
                    .name("user")
                    .map(|v| v.as_str().to_string())
                    .or(self.user.clone()),
                host: c
                    .name("host")
                    .and_then(|v| Host::from_str(v.as_str()).ok())
                    .or(self.host.clone()),
                owner: c
                    .name("owner")
                    .map(|v| v.as_str().to_string())
                    .or(self.owner.clone()),
                repo,
                raw: None,
            };

            m.raw = match self.infer.unwrap_or_default() {
                true => None,
                _ => self
                    .url
                    .as_ref()
                    .map(|u| {
                        u.replace("{{vcs}}", &m.vcs.map(|v| v.to_string()).unwrap_or_default())
                            .replace(
                                "{{scheme}}",
                                &m.scheme.map(|s| s.to_string()).unwrap_or_default(),
                            )
                            .replace("{{user}}", &m.user.clone().unwrap_or_default())
                            .replace(
                                "{{host}}",
                                &m.host.clone().map(|h| h.to_string()).unwrap_or_default(),
                            )
                            .replace("{{owner}}", &m.owner.clone().unwrap_or_default())
                            .replace("{{repo}}", &m.repo)
                    })
                    .or(Some(s.to_string())),
            };

            Some(m)
        })
    }
}

impl From<Regex> for Pattern {
    fn from(value: Regex) -> Self {
        Self {
            regex: value,
            vcs: None,
            scheme: None,
            user: None,
            host: None,
            owner: None,
            url: None,
            infer: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Patterns(Vec<Pattern>);

impl Patterns {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    #[inline]
    pub fn add(&mut self, p: Pattern) {
        self.0.push(p);
    }

    #[inline]
    pub fn with(mut self, p: Pattern) -> Self {
        self.add(p);
        self
    }

    pub fn with_defaults(self) -> Self {
        self.with(SSH.clone())
            .with(HOST_ORG_REPO.clone())
            .with(ORG_REPO.clone())
            .with(REPO.clone())
    }

    pub fn matches(&self, s: &str) -> Option<Match> {
        self.0.iter().find_map(|p| p.matches(s))
    }
}

impl Default for Patterns {
    fn default() -> Self {
        Self::new().with_defaults()
    }
}

#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, DeserializeFromStr)]
pub enum Vcs {
    #[default]
    Git,
}

impl Vcs {
    fn from_url(url: &url::Url) -> Self {
        let url = url.as_str();
        if url.ends_with(GIT_EXTENSION) {
            Self::Git
        } else {
            Default::default()
        }
    }

    fn extension(&self) -> &'static str {
        match self {
            Self::Git => GIT_EXTENSION,
        }
    }
}

impl FromStr for Vcs {
    type Err = Error;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "git" => Self::Git,
            _ => Err(anyhow!("Unknown VCS found: {}", s))?,
        })
    }
}

impl Display for Vcs {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Git => write!(f, "git"),
        }
    }
}

#[derive(Debug, Copy, Clone, Default, Eq, PartialEq, DeserializeFromStr)]
pub enum Scheme {
    #[default]
    Https,
    Ssh,
}

impl FromStr for Scheme {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "https" => Self::Https,
            "ssh" => Self::Ssh,
            _ => Err(anyhow!("Unknown URL scheme found: {}", s))?,
        })
    }
}

impl Display for Scheme {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Https => write!(f, "https"),
            Self::Ssh => write!(f, "ssh"),
        }
    }
}

#[derive(Debug, Clone, Default, Eq, PartialEq, Hash, DeserializeFromStr)]
pub enum Host {
    #[default]
    GitHub,
    Unknown(String),
}

impl FromStr for Host {
    type Err = Infallible;

    fn from_str(s: &str) -> std::result::Result<Self, Infallible> {
        Ok(match s.to_ascii_lowercase().as_str() {
            GITHUB_COM => Self::GitHub,
            _ => Self::Unknown(s.to_string()),
        })
    }
}

impl Display for Host {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GitHub => write!(f, "{}", GITHUB_COM),
            Self::Unknown(s) => write!(f, "{}", s),
        }
    }
}

#[derive(Debug, Default, Eq, PartialEq, Clone)]
pub struct Url {
    pub vcs: Vcs,
    pub scheme: Scheme,
    pub user: Option<String>,
    pub host: Host,
    pub owner: String,
    pub repo: String,
    pub raw: Option<String>,
}

impl Url {
    /// Parses a URL or a pattern that identifies a single repository.
    /// The host defaults to github.com when it is omitted, and the owner is required.
    pub fn from_str(s: &str, p: &Patterns) -> Result<Self> {
        Self::candidates(s, p, &SearchPaths::default()).map(|mut c| c.remove(0))
    }

    /// Parses a URL or a pattern into repositories it may refer to, in the order of precedence.
    ///
    /// When the input lacks its owner, each entry of `search_paths` with an owner gives a
    /// candidate. When the input has its owner but lacks its host, each entry without an owner
    /// gives a candidate, followed by github.com. Otherwise the input refers to exactly one
    /// repository. The returned list is never empty.
    pub fn candidates(s: &str, p: &Patterns, search_paths: &SearchPaths) -> Result<Vec<Self>> {
        Self::candidates_from_pattern(s, p, search_paths).or_else(|e| match s.contains("://") {
            true => Ok(vec![Self::from_url(&url::Url::from_str(s)?)?]),
            _ => Err(e),
        })
    }

    fn from_url(url: &url::Url) -> Result<Self> {
        let mut segments = url
            .path_segments()
            .ok_or_else(|| anyhow!("Could not parse path segments from the URL: {}", url))?;

        let scheme = Scheme::from_str(url.scheme())?;

        Ok(Self {
            vcs: Vcs::from_url(url),
            scheme,
            user: match url.username().is_empty() {
                true => None,
                _ => Some(url.username().to_string()),
            },
            host: Host::from_str(
                url.host_str()
                    .ok_or_else(|| anyhow!("Could not find hostname from the URL: {}", url))?,
            )?,
            owner: segments
                .next()
                .ok_or_else(|| anyhow!("Could not find owner from the URL: {}", url))?
                .to_string(),
            repo: Self::remove_extensions(
                segments.next().ok_or_else(|| {
                    anyhow!("Could not find repository name from the URL: {}", url)
                })?,
            ),
            raw: match scheme {
                // HTTPS URLs can be used directly on cloning, so we prefer it than inferred one.
                // SSH URLs are not; Git only accepts 'git@github.com:org/repo.git' style.
                Scheme::Https => Some(url.to_string()),
                _ => None,
            },
        })
    }

    fn candidates_from_pattern(
        s: &str,
        p: &Patterns,
        search_paths: &SearchPaths,
    ) -> Result<Vec<Self>> {
        let m = p
            .matches(s)
            .ok_or_else(|| anyhow!("The input did not match any pattern: {}", s))?;

        let targets: Vec<(Host, String)> = match (&m.host, &m.owner) {
            (Some(host), Some(owner)) => vec![(host.clone(), owner.clone())],
            (None, Some(owner)) => search_paths
                .iter()
                .filter(|sp| sp.owner.is_none())
                .map(|sp| sp.host.clone())
                .chain(std::iter::once(Host::GitHub))
                .unique()
                .map(|host| (host, owner.clone()))
                .collect(),
            (host, None) => search_paths
                .iter()
                .filter_map(|sp| sp.owner.as_ref().map(|o| (sp.host.clone(), o.clone())))
                .filter(|(h, _)| host.as_ref().is_none_or(|host| host == h))
                .unique()
                .collect(),
        };

        if targets.is_empty() {
            bail!(
                "Could not determine the owner of the repository: {} \
                 (specify the owner, or add '<host>/<owner>' to `search_paths` in ghr.toml)",
                s,
            );
        }

        // The raw URL is composed from the captured owner, so it is wrong for inferred owners.
        let raw = m.owner.as_ref().and(m.raw.clone());

        Ok(targets
            .into_iter()
            .map(|(host, owner)| Self {
                vcs: m.vcs.unwrap_or_default(),
                scheme: m.scheme.unwrap_or_default(),
                user: m.user.clone(),
                host,
                owner,
                repo: Self::remove_extensions(&m.repo),
                raw: raw.clone(),
            })
            .collect())
    }

    fn remove_extensions(s: &str) -> String {
        EXTENSIONS
            .iter()
            .fold_while(s.to_string(), |v, i| {
                let trimmed = v.trim_end_matches(i);
                match trimmed != v.as_str() {
                    true => FoldWhile::Done(trimmed.to_string()),
                    _ => FoldWhile::Continue(v),
                }
            })
            .into_inner()
    }
}

impl Display for Url {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(r) = &self.raw {
            return write!(f, "{}", r);
        }

        let authority = match &self.user {
            Some(u) => format!("{}@{}", u, self.host),
            _ => self.host.to_string(),
        };

        match self.scheme {
            Scheme::Https => {
                write!(
                    f,
                    "https://{}/{}/{}{}",
                    authority,
                    self.owner,
                    self.repo,
                    self.vcs.extension(),
                )
            }
            Scheme::Ssh => {
                write!(
                    f,
                    "{}:{}/{}{}",
                    authority,
                    self.owner,
                    self.repo,
                    self.vcs.extension(),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search_path::SearchPath;

    #[test]
    fn parse_from_url_https() {
        let url = url::Url::parse("https://github.com/siketyan/siketyan.github.io.git").unwrap();

        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                user: None,
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                raw: Some("https://github.com/siketyan/siketyan.github.io.git".to_string()),
            },
            Url::from_url(&url).unwrap(),
        )
    }

    #[test]
    fn parse_from_url_ssh() {
        let url = url::Url::parse("ssh://git@github.com/siketyan/siketyan.github.io.git").unwrap();

        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Ssh,
                user: Some("git".to_string()),
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            },
            Url::from_url(&url).unwrap(),
        )
    }

    #[test]
    fn parse_from_pattern_repo() {
        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                user: None,
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            },
            Url::candidates(
                "siketyan.github.io",
                &Patterns::default(),
                &search_paths(&["github.com/siketyan"]),
            )
            .unwrap()
            .remove(0),
        )
    }

    #[test]
    fn parse_from_pattern_org_repo() {
        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                user: None,
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            },
            Url::from_str("siketyan/siketyan.github.io", &Patterns::default()).unwrap(),
        )
    }

    #[test]
    fn parse_from_pattern_host_org_repo() {
        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                user: None,
                host: Host::Unknown("gitlab.com".to_string()),
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            },
            Url::from_str(
                "gitlab.com:siketyan/siketyan.github.io",
                &Patterns::default()
            )
            .unwrap(),
        )
    }

    #[test]
    fn parse_from_pattern_ssh() {
        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Ssh,
                user: Some("git".to_string()),
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            },
            Url::from_str(
                "git@github.com:siketyan/siketyan.github.io.git",
                &Patterns::default()
            )
            .unwrap(),
        )
    }

    #[test]
    fn parse_from_custom_pattern() {
        let patterns = Patterns::default().with(
            Pattern::from(
                Regex::new(r"^(?P<scheme>https)://(?P<host>git\.kernel\.org)/pub/scm/linux/kernel/git/(?P<owner>.+)/(?P<repo>.+)\.git").unwrap()
            )
                .with_scheme(Scheme::Https)
        );

        assert_eq!(
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                host: Host::Unknown("git.kernel.org".to_string()),
                owner: "torvalds".to_string(),
                repo: "linux".to_string(),
                raw: Some(
                    "https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git"
                        .to_string(),
                ),
                ..Default::default()
            },
            Url::from_str(
                "https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git",
                &patterns
            )
            .unwrap(),
        )
    }

    #[test]
    fn to_string_https() {
        assert_eq!(
            "https://github.com/siketyan/siketyan.github.io.git",
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Https,
                user: None,
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            }
            .to_string()
            .as_str(),
        )
    }

    #[test]
    fn to_string_ssh() {
        assert_eq!(
            "git@github.com:siketyan/siketyan.github.io.git",
            Url {
                vcs: Vcs::Git,
                scheme: Scheme::Ssh,
                user: Some("git".to_string()),
                host: Host::GitHub,
                owner: "siketyan".to_string(),
                repo: "siketyan.github.io".to_string(),
                ..Default::default()
            }
            .to_string()
            .as_str(),
        )
    }

    fn search_paths(entries: &[&str]) -> SearchPaths {
        entries
            .iter()
            .map(|e| SearchPath::from_str(e).unwrap())
            .collect::<Vec<_>>()
            .into()
    }

    fn names(urls: Vec<Url>) -> Vec<String> {
        urls.into_iter()
            .map(|u| format!("{}:{}/{}", u.host, u.owner, u.repo))
            .collect()
    }

    #[test]
    fn candidates_of_repo_follow_search_paths_with_owner() {
        let sp = search_paths(&[
            "github.com/siketyan",
            "ghe.example.com",
            "ghe.example.com/team",
        ]);

        assert_eq!(
            vec!["github.com:siketyan/ghr", "ghe.example.com:team/ghr"],
            names(Url::candidates("ghr", &Patterns::default(), &sp).unwrap()),
        );
    }

    #[test]
    fn candidates_of_owner_repo_follow_host_only_search_paths_then_github() {
        let sp = search_paths(&["github.com/siketyan", "ghe.example.com", "gitlab.com"]);

        assert_eq!(
            vec![
                "ghe.example.com:siketyan/ghr",
                "gitlab.com:siketyan/ghr",
                "github.com:siketyan/ghr",
            ],
            names(Url::candidates("siketyan/ghr", &Patterns::default(), &sp).unwrap()),
        );
    }

    #[test]
    fn candidates_of_owner_repo_respect_explicit_github_order() {
        let sp = search_paths(&["github.com", "ghe.example.com"]);

        assert_eq!(
            vec!["github.com:siketyan/ghr", "ghe.example.com:siketyan/ghr"],
            names(Url::candidates("siketyan/ghr", &Patterns::default(), &sp).unwrap()),
        );
    }

    #[test]
    fn candidates_of_full_name_ignore_search_paths() {
        let sp = search_paths(&["github.com/siketyan", "ghe.example.com"]);

        assert_eq!(
            vec!["gitlab.com:foo/bar"],
            names(Url::candidates("gitlab.com:foo/bar", &Patterns::default(), &sp).unwrap()),
        );
        assert_eq!(
            vec!["github.com:foo/bar"],
            names(
                Url::candidates("https://github.com/foo/bar.git", &Patterns::default(), &sp)
                    .unwrap()
            ),
        );
    }

    #[test]
    fn candidates_are_deduplicated() {
        let sp = search_paths(&["github.com/siketyan", "github.com:siketyan"]);

        assert_eq!(
            vec!["github.com:siketyan/ghr"],
            names(Url::candidates("ghr", &Patterns::default(), &sp).unwrap()),
        );
    }

    #[test]
    fn parse_repo_only_without_search_paths_fails() {
        assert!(Url::from_str("ghr", &Patterns::default()).is_err());
        assert!(
            Url::candidates(
                "ghr",
                &Patterns::default(),
                &search_paths(&["ghe.example.com"])
            )
            .is_err()
        );
    }

    #[test]
    fn parse_strips_git_extension() {
        let url = Url::from_str("siketyan/ghr.git", &Patterns::default()).unwrap();

        assert_eq!("siketyan", url.owner);
        assert_eq!("ghr", url.repo);
    }

    #[test]
    fn parse_from_url_with_user() {
        let url = Url::from_str(
            "https://user@example.com/siketyan/ghr.git",
            &Patterns::default(),
        )
        .unwrap();

        assert_eq!(Some("user".to_string()), url.user);
        assert_eq!(Host::Unknown("example.com".to_string()), url.host);
        assert_eq!("siketyan", url.owner);
        assert_eq!("ghr", url.repo);
        assert_eq!(
            Some("https://user@example.com/siketyan/ghr.git".to_string()),
            url.raw,
        );
    }

    #[test]
    fn parse_from_ssh_scheme_url_does_not_keep_raw() {
        let url = Url::from_str(
            "ssh://git@github.com/siketyan/ghr.git",
            &Patterns::default(),
        )
        .unwrap();

        assert_eq!(Scheme::Ssh, url.scheme);
        assert_eq!(Host::GitHub, url.host);
        assert_eq!(None, url.raw);
        assert_eq!("git@github.com:siketyan/ghr.git", url.to_string());
    }

    #[test]
    fn parse_from_url_with_unsupported_scheme_fails() {
        assert!(Url::from_str("ftp://github.com/siketyan/ghr", &Patterns::default()).is_err());
    }

    #[test]
    fn parse_from_url_without_repo_fails() {
        assert!(Url::from_str("https://github.com/siketyan", &Patterns::default()).is_err());
    }

    #[test]
    fn parse_from_custom_pattern_with_url_template() {
        let patterns = Patterns::new().with(Pattern {
            host: Some(Host::Unknown("git.example.com".to_string())),
            url: Some("https://{{host}}/scm/{{owner}}/{{repo}}.git".to_string()),
            ..Pattern::from(Regex::new(r"^ex:(?P<owner>[a-z]+)/(?P<repo>[a-z]+)$").unwrap())
        });

        let url = Url::from_str("ex:team/app", &patterns).unwrap();

        assert_eq!(Host::Unknown("git.example.com".to_string()), url.host);
        assert_eq!("team", url.owner);
        assert_eq!("app", url.repo);
        assert_eq!("https://git.example.com/scm/team/app.git", url.to_string(),);
    }

    #[test]
    fn parse_no_match() {
        assert!(Url::from_str("not a url", &Patterns::default()).is_err());
    }

    #[test]
    fn vcs_from_str() {
        assert_eq!(Vcs::Git, Vcs::from_str("git").unwrap());
        assert_eq!(Vcs::Git, Vcs::from_str("GIT").unwrap());
        assert!(Vcs::from_str("svn").is_err());
        assert_eq!("git", Vcs::Git.to_string());
    }

    #[test]
    fn scheme_from_str() {
        assert_eq!(Scheme::Https, Scheme::from_str("https").unwrap());
        assert_eq!(Scheme::Ssh, Scheme::from_str("SSH").unwrap());
        assert!(Scheme::from_str("http").is_err());
        assert_eq!("https", Scheme::Https.to_string());
        assert_eq!("ssh", Scheme::Ssh.to_string());
    }

    #[test]
    fn host_from_str() {
        assert_eq!(Host::GitHub, Host::from_str("github.com").unwrap());
        assert_eq!(Host::GitHub, Host::from_str("GitHub.com").unwrap());
        assert_eq!(
            Host::Unknown("example.com".to_string()),
            Host::from_str("example.com").unwrap(),
        );
        assert_eq!("github.com", Host::GitHub.to_string());
        assert_eq!(
            "example.com",
            Host::Unknown("example.com".to_string()).to_string(),
        );
    }

    #[test]
    fn remove_extensions() {
        assert_eq!("ghr", Url::remove_extensions("ghr.git"));
        assert_eq!("ghr", Url::remove_extensions("ghr"));
        assert_eq!("ghr.rs", Url::remove_extensions("ghr.rs"));
    }

    #[test]
    fn to_string_ssh_with_user() {
        assert_eq!(
            "git@example.com:siketyan/ghr.git",
            Url {
                scheme: Scheme::Ssh,
                user: Some("git".to_string()),
                host: Host::Unknown("example.com".to_string()),
                owner: "siketyan".to_string(),
                repo: "ghr".to_string(),
                ..Default::default()
            }
            .to_string(),
        );
    }
}
