pub mod api;
pub mod cli;
pub mod commands;
pub mod config;
pub mod error;
pub mod logging;
pub mod storage;
pub mod tui;
pub mod utils;

use crate::api::client::DashApiClient;
use crate::cli::{Cli, Commands};
use crate::config::{AppConfig, BackendKind, OutputFormat};
use crate::error::DashExitCode;
use crate::storage::database::Database;
use crate::storage::secure_storage::SecureStorage;
use clap::{CommandFactory, Parser};
use std::io::IsTerminal;
use std::process::ExitCode;

pub async fn run_cli() -> ExitCode {
    let cli = Cli::parse();
    logging::init_logging(cli.verbose, cli.quiet);

    match run_app(cli).await {
        Ok(()) => ExitCode::from(DashExitCode::Success),
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(e.exit_code())
        }
    }
}

async fn run_app(cli: Cli) -> error::Result<()> {
    let command = match cli.command {
        Some(cmd) => cmd,
        None => {
            if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && !cli.json {
                Commands::Ui
            } else {
                let _ = Cli::command().print_help();
                println!();
                return Ok(());
            }
        }
    };

    let (mut cfg, cfg_path) = AppConfig::load(cli.config.as_deref())?;
    if cli.mock {
        cfg.general.backend = BackendKind::Mock;
    }

    let json = cli.json || cfg.general.default_output == OutputFormat::Json;

    if let Commands::Config(args) = command {
        return commands::config::run(cfg, &cfg_path, args, json, cli.quiet);
    }

    let db = if cfg.general.backend == BackendKind::Mock {
        Database::open_in_memory()?
    } else {
        Database::open_default()?
    };
    let storage = if cfg.general.backend == BackendKind::Mock {
        SecureStorage::in_memory()
    } else {
        SecureStorage::open_default()?
    };

    let client = DashApiClient::new(cfg, db, storage)?;

    match command {
        Commands::Auth(args) => commands::auth::run(&client, args, json, cli.quiet).await,
        Commands::Restaurants(args) => {
            commands::restaurant::run(&client, args, json, cli.quiet).await
        }
        Commands::Search { query, limit } => {
            commands::search::run(&client, query, limit, json, cli.quiet).await
        }
        Commands::Menu(args) => commands::menu::run(&client, args, json, cli.quiet).await,
        Commands::Cart(args) => commands::cart::run(&client, args, json, cli.quiet).await,
        Commands::Checkout(args) => commands::checkout::run(&client, args, json, cli.quiet).await,
        Commands::Orders(args) => {
            commands::orders::run_orders(&client, args, json, cli.quiet).await
        }
        Commands::Reorder { order_id, replace } => {
            commands::orders::run_reorder(&client, order_id, replace, json, cli.quiet).await
        }
        Commands::Ui => tui::run_tui(&client).await,
        Commands::Config(_) => unreachable!(),
    }
}
