//! The program that has a camera to itself. `sirtwist` starts one for each camera.

mod buffers;
mod camera;
mod measure;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Works for the cameras of Sir Twists-a-Lot
#[derive(Parser)]
#[command(name = "sirtwist-camera", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run one camera for the program that has started this one
    #[command(hide = true)]
    Work {
        /// The part of the camera's name that tells its socket
        #[arg(long)]
        socket: String,
        #[arg(long)]
        upside_down: bool,
    },
    /// Show the cameras that there are, and what they can do
    List,
    /// Measure how long it takes from asking for a picture to having it. Stop sirtwist before
    Measure {
        /// How often to ask
        #[arg(long, default_value_t = 100)]
        count: usize,
        #[arg(long, default_value_t = 4000)]
        short_us: u32,
        #[arg(long, default_value_t = 32_000)]
        long_us: u32,
        /// Other cameras than those of the machine, by a part of their names
        #[arg(long, num_args = 2, value_names = ["TOP", "LOWER"])]
        sockets: Option<Vec<String>>,
        /// Where to keep files meanwhile
        #[arg(long, default_value = "/tmp")]
        folder: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Work { socket, upside_down } => camera::work(&socket, upside_down),
        Command::List => camera::list(),
        Command::Measure { count, short_us, long_us, sockets, folder } => {
            measure::measure(count, short_us, long_us, sockets, &folder)
        }
    }
}
