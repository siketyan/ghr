mod application;
mod cmd;
mod complete;
mod config;
mod console;
mod git;
mod path;
mod platform;
mod profile;
mod repository;
mod resolve;
mod root;
mod rule;
mod search_path;
mod sync;
mod url;

use std::process::exit;

use clap::{CommandFactory, Parser};
use clap_complete::CompleteEnv;
use tracing::error;

use crate::cmd::Cli;

const BUILD_INFO: &str = build_info::format!(
    "{} v{} built with {} at {}",
    $.crate_info.name,
    $.crate_info.version,
    $.compiler,
    $.timestamp,
);

const VERSION: &str = build_info::format!("{}", $.crate_info.version);

#[tokio::main]
async fn main() {
    CompleteEnv::with_factory(Cli::command)
        .var(complete::VAR)
        .completer(complete::completer())
        .complete();

    if let Err(e) = Cli::parse().run().await {
        error!("{}", e);
        exit(1);
    }
}
