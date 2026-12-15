use std::fmt::{Display, Formatter};
use std::io::{Write, stdout};

use anyhow::{Result, anyhow, bail};
use clap::{Parser, ValueEnum};
use clap_complete::env::Shells;

use crate::complete;

const BIN: &str = "ghr";

#[derive(Clone, Debug, Default, ValueEnum)]
pub enum Kind {
    #[default]
    Bash,
    Zsh,
    Fish,
    Powershell,
    Elvish,
}

impl Display for Kind {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Kind::Bash => "bash",
                Kind::Zsh => "zsh",
                Kind::Fish => "fish",
                Kind::Powershell => "powershell",
                Kind::Elvish => "elvish",
            },
        )
    }
}

#[derive(Debug, Parser)]
pub struct Cmd {
    /// Kind of the shell.
    #[clap(default_value_t)]
    kind: Kind,

    /// Writes the shell completion instead of the shell extension.
    #[clap(long)]
    completion: bool,
}

impl Cmd {
    pub fn run(self) -> Result<()> {
        match self.completion {
            true => self.write_completion(&mut stdout()),
            _ => self.write_extension(&mut stdout()),
        }
    }

    fn write_extension(&self, buf: &mut dyn Write) -> Result<()> {
        let script = match self.kind {
            // The extension for Bash is compatible with Zsh.
            Kind::Bash | Kind::Zsh => include_str!("../../resources/shell/bash/ghr.bash"),
            Kind::Fish => include_str!("../../resources/shell/fish/ghr.fish"),
            _ => bail!(
                "The shell extension is not available for {}. Use `--completion` for completions.",
                self.kind,
            ),
        };

        write!(buf, "{}", script)?;
        Ok(())
    }

    fn write_completion(&self, buf: &mut dyn Write) -> Result<()> {
        let completer = complete::completer();
        match self.kind {
            // Keeps `ghr shell bash --completion` working on Zsh, as it used to via bashcompinit.
            Kind::Bash => {
                writeln!(buf, "if [[ -n ${{ZSH_VERSION-}} ]]; then")?;
                writeln!(
                    buf,
                    "  (( $+functions[compdef] )) || {{ autoload -U +X compinit && compinit; }}"
                )?;
                write_registration(&Kind::Zsh, &completer, buf)?;
                writeln!(buf, "else")?;
                write_registration(&Kind::Bash, &completer, buf)?;
                writeln!(buf, "fi")?;
            }
            // Works both when sourced, and when autoloaded as `_ghr` from fpath (as Homebrew installs it).
            Kind::Zsh => {
                writeln!(buf, "#compdef {BIN}")?;
                writeln!(
                    buf,
                    "(( $+functions[compdef] )) || {{ autoload -U +X compinit && compinit; }}"
                )?;
                write_registration(&self.kind, &completer, buf)?;
                // When autoloaded, this file is the body of `_ghr` called for the first completion.
                writeln!(
                    buf,
                    "if [[ ${{funcstack[1]}} == _{BIN} ]]; then _clap_dynamic_completer_{BIN} \"$@\"; fi"
                )?;
            }
            _ => write_registration(&self.kind, &completer, buf)?,
        }

        Ok(())
    }
}

fn write_registration(kind: &Kind, completer: &str, buf: &mut dyn Write) -> Result<()> {
    let shells = Shells::builtins();
    let shell = shells
        .completer(&kind.to_string())
        .ok_or_else(|| anyhow!("Unsupported shell for completions: {}", kind))?;

    shell.write_registration(complete::VAR, BIN, BIN, completer, buf)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zsh_completion_can_be_autoloaded() {
        let mut buf = Vec::new();
        let cmd = Cmd {
            kind: Kind::Zsh,
            completion: true,
        };
        cmd.write_completion(&mut buf).unwrap();
        let script = String::from_utf8(buf).unwrap();

        // compinit registers a file in fpath only if its first line is `#compdef`.
        assert!(script.starts_with("#compdef ghr\n"));
        // The function called on the first completion must be the one defined by clap.
        assert!(script.contains("function _clap_dynamic_completer_ghr()"));
    }
}
