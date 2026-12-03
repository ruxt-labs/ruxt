mod files;
mod migration;
mod project;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "ruxt", version, about = "Create and maintain Ruxt projects")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a Ruxt application in a new directory.
    New {
        path: PathBuf,
        /// Cargo package name. Defaults to the destination directory name.
        #[arg(long)]
        name: Option<String>,
        /// Path to a local Ruxt source checkout.
        #[arg(long, value_name = "WORKSPACE")]
        framework_path: Option<PathBuf>,
    },
    /// Generate files for an existing project.
    Make {
        #[command(subcommand)]
        command: MakeCommand,
    },
}

#[derive(Subcommand)]
enum MakeCommand {
    /// Create matching up and down SQL migration files.
    Migration {
        name: String,
        /// Project directory containing Cargo.toml.
        #[arg(long, default_value = ".", value_name = "PATH")]
        project: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<()> {
    match command {
        Command::New {
            path,
            name,
            framework_path,
        } => {
            project::create(&path, name.as_deref(), framework_path.as_deref())?;
            println!("Created Ruxt project at {}", path.display());
        }
        Command::Make {
            command: MakeCommand::Migration { name, project },
        } => {
            let [up, down] = migration::create(&project, &name)?;
            println!("Created {}\nCreated {}", up.display(), down.display());
        }
    }

    Ok(())
}
