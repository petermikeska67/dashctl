use crate::cli::{ConfigAction, ConfigArgs};
use crate::config::AppConfig;
use crate::error::{DashError, Result};
use std::path::Path;

pub fn run(
    mut cfg: AppConfig,
    cfg_path: &Path,
    args: ConfigArgs,
    json: bool,
    quiet: bool,
) -> Result<()> {
    match args.action {
        ConfigAction::Show => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "config_path": cfg_path,
                        "config": cfg
                    }))
                    .unwrap()
                );
            } else {
                println!("Config file: {}", cfg_path.display());
                println!(
                    "{}",
                    toml::to_string_pretty(&cfg).map_err(|e| DashError::Config(e.to_string()))?
                );
            }
        }
        ConfigAction::Init => {
            if !cfg_path.exists() {
                cfg.save(cfg_path)?;
            }
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "initialized": true, "path": cfg_path })
                );
            } else if !quiet {
                println!("Configuration initialized at {}", cfg_path.display());
            }
        }
        ConfigAction::SetAddress { address_id } => {
            cfg.location.default_address_id = address_id.clone();
            cfg.save(cfg_path)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "default_address_id": address_id })
                );
            } else if !quiet {
                println!("Saved default_address_id = `{address_id}`.");
            }
        }
        ConfigAction::SetBackend { backend } => {
            cfg.general.backend = backend.into();
            cfg.save(cfg_path)?;
            if json {
                println!("{}", serde_json::json!({ "backend": cfg.general.backend }));
            } else if !quiet {
                println!("Saved backend = `{}`.", cfg.general.backend);
            }
        }
        ConfigAction::SetPollInterval { seconds } => {
            cfg.tracking.poll_interval_seconds = seconds;
            cfg.save(cfg_path)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "poll_interval_seconds": seconds })
                );
            } else if !quiet {
                println!("Saved tracking.poll_interval_seconds = {seconds}s.");
            }
        }
    }
    Ok(())
}
