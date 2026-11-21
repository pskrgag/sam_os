use clap::{Parser, Subcommand};
use config::BuildScript;
use simplelog::*;
use std::path::PathBuf;
use std::process::ExitCode;

mod board;
mod builder;
mod config;
mod utils;

#[macro_use]
extern crate log;
extern crate simplelog;

#[derive(Parser)]
#[command(version, about = "Build and run SAM OS")]
struct Arg {
    /// TOML app configuration
    config: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Clone)]
enum Commands {
    Build,
    Run {
        #[arg(short, long)]
        gdb: bool,
    },
    Clippy,
    Test,
    Fmt,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = Arg::parse();

    CombinedLogger::init(vec![TermLogger::new(
        LevelFilter::Info,
        Config::default(),
        TerminalMode::Mixed,
        ColorChoice::Auto,
    )])
    .map_err(|err| format!("Could not initialize logging: {err}"))?;

    let config = BuildScript::load(&args.config)?;

    match args.command {
        Commands::Build => builder::build(&config),
        Commands::Run { gdb } => builder::run(&config, gdb),
        Commands::Clippy => builder::clippy(&config),
        Commands::Test => builder::test(&config),
        Commands::Fmt => builder::fmt(),
    }
}
