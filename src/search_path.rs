use std::fmt::{Display, Formatter};
use std::str::FromStr;

use anyhow::{Error, Result, bail};
use serde::Deserialize;
use serde_with::DeserializeFromStr;

use crate::url::Host;

/// A location where repositories are searched when only a part of their name is given.
///
/// It is written as `<host>` or `<host>/<owner>` (`<host>:<owner>` is also accepted).
/// An entry with an owner resolves a bare repository name (`<repo>`), while an entry without
/// an owner resolves a name with its owner (`<owner>/<repo>`) on the host.
#[derive(Debug, Clone, Eq, PartialEq, DeserializeFromStr)]
pub struct SearchPath {
    pub host: Host,
    pub owner: Option<String>,
}

impl FromStr for SearchPath {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let trimmed = s.trim().trim_end_matches('/');
        let (host, owner) = match trimmed.split_once(['/', ':']) {
            Some((h, o)) => (h, Some(o)),
            _ => (trimmed, None),
        };

        let is_valid_segment = |v: &str| {
            !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };

        if !is_valid_segment(host) || owner.is_some_and(|o| !is_valid_segment(o)) {
            bail!(
                "Invalid search path: '{}' (expected '<host>' or '<host>/<owner>')",
                s,
            );
        }

        Ok(Self {
            host: Host::from_str(host)?,
            owner: owner.map(|o| o.to_string()),
        })
    }
}

impl Display for SearchPath {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match &self.owner {
            Some(o) => write!(f, "{}/{}", self.host, o),
            _ => write!(f, "{}", self.host),
        }
    }
}

/// Ordered list of [`SearchPath`]s. Entries listed earlier take precedence over later ones.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct SearchPaths(Vec<SearchPath>);

impl SearchPaths {
    pub fn iter(&self) -> impl Iterator<Item = &SearchPath> {
        self.0.iter()
    }
}

impl From<Vec<SearchPath>> for SearchPaths {
    fn from(value: Vec<SearchPath>) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_host_only() {
        let p = SearchPath::from_str("ghe.example.com").unwrap();
        assert_eq!(Host::Unknown("ghe.example.com".to_string()), p.host);
        assert_eq!(None, p.owner);
    }

    #[test]
    fn parse_host_and_owner() {
        for s in [
            "github.com/siketyan",
            "github.com:siketyan",
            "github.com/siketyan/",
        ] {
            let p = SearchPath::from_str(s).unwrap();
            assert_eq!(Host::GitHub, p.host);
            assert_eq!(Some("siketyan"), p.owner.as_deref());
            assert_eq!("github.com/siketyan", p.to_string());
        }
    }

    #[test]
    fn parse_invalid() {
        for s in ["", "/", "github.com/a/b", "github.com//a", "a b", ":owner"] {
            assert!(SearchPath::from_str(s).is_err(), "{s} should be invalid");
        }
    }

    #[test]
    fn deserialize_list() {
        #[derive(Deserialize)]
        struct T {
            search_paths: SearchPaths,
        }

        let t: T =
            toml::from_str(r#"search_paths = ["github.com/siketyan", "ghe.example.com"]"#).unwrap();
        let v = t
            .search_paths
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>();
        assert_eq!(vec!["github.com/siketyan", "ghe.example.com"], v);
    }
}
