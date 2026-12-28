use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;
use twist_server::logs::Logs;
use twist_server::serve::{Options, serve};

/// Sir Twists-a-Lot, a machine that solves Rubik's cubes
#[derive(Parser)]
#[command(name = "sirtwist", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the machine and its web page
    Serve(Options),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Command::Serve(options) = Cli::parse().command;
    let logs = Logs::default();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(logs.clone())
        .init();
    serve(options, logs).await
}
