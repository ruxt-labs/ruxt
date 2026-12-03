use std::{io::Write, net::SocketAddr, path::PathBuf};

use anyhow::Context;
use clap::{CommandFactory, Parser, Subcommand, error::ErrorKind};
use ruxt::axum;
use tracing_subscriber::EnvFilter;

use {{crate_name}}::{MIGRATOR, app, application};

#[derive(Parser)]
#[command(version, about = "A Ruxt application")]
struct Args {
    #[arg(long, env = "DATABASE_URL", default_value = ruxt_db::DEFAULT_DATABASE_URL, global = true)]
    database_url: String,

    #[arg(
        long,
        env = "BIND_ADDR",
        default_value = "127.0.0.1:3000",
        global = true
    )]
    bind: String,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Apply pending migrations and start the HTTP server.
    Serve,
    /// Apply pending database migrations.
    Migrate,
    /// Revert migrations newer than the given version. 0 reverts all migrations.
    Rollback {
        #[arg(allow_negative_numbers = true, value_parser = clap::value_parser!(i64).range(0..))]
        version: i64,
    },
    /// Export the OpenAPI contract without starting the server.
    Openapi {
        /// Write to this file instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let connect = || async {
        ruxt_db::connect(&args.database_url)
            .await
            .context("opening SQLite database")
    };
    match args.command.unwrap_or(Command::Serve) {
        Command::Serve => {
            let address = args.bind.parse::<SocketAddr>().unwrap_or_else(|error| {
                Args::command()
                    .error(
                        ErrorKind::ValueValidation,
                        format!("invalid HTTP bind address {:?}: {error}", args.bind),
                    )
                    .exit()
            });
            let listener = tokio::net::TcpListener::bind(address)
                .await
                .with_context(|| format!("binding HTTP server to {address}"))?;
            let database = connect().await?;
            ruxt_db::migrate(&database, &MIGRATOR).await?;
            tracing::info!(address = %listener.local_addr()?, "listening");
            axum::serve(listener, app(database))
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Command::Migrate => {
            ruxt_db::migrate(&connect().await?, &MIGRATOR).await?;
            tracing::info!("database is up to date");
        }
        Command::Rollback { version } => {
            let database = ruxt_db::connect_existing(&args.database_url)
                .await
                .context("opening existing SQLite database")?;
            ruxt_db::rollback(&database, &MIGRATOR, version).await?;
            tracing::info!(version, "database rolled back");
        }
        Command::Openapi { output } => {
            let database = ruxt_db::SqlitePool::connect_lazy("sqlite::memory:")?;
            let (_, document) = application(database).into_parts();
            let mut json = serde_json::to_vec_pretty(&document)?;
            json.push(b'\n');
            if let Some(path) = output {
                std::fs::write(&path, json)
                    .with_context(|| format!("writing OpenAPI to {}", path.display()))?;
            } else {
                std::io::stdout().lock().write_all(&json)?;
            }
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let interrupt = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!(%error, "could not listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    () = interrupt => {},
                    _ = terminate.recv() => {},
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not listen for SIGTERM");
                interrupt.await;
            }
        }
    }

    #[cfg(not(unix))]
    interrupt.await;
}
