use crate::api::authentication::LoginMethod;
use crate::api::client::DashApiClient;
use crate::cli::{AuthAction, AuthArgs, CliLoginMethod};
use crate::error::{DashError, Result};
use std::io::Read;

pub async fn run(client: &DashApiClient, args: AuthArgs, json: bool, quiet: bool) -> Result<()> {
    match args.action {
        AuthAction::Login {
            method,
            no_browser,
            cookie_stdin,
            callback_url,
        } => {
            let mapped = match method {
                CliLoginMethod::Auto => LoginMethod::Auto,
                CliLoginMethod::Browser => LoginMethod::Browser,
                CliLoginMethod::Oauth => LoginMethod::OAuthPkce,
                CliLoginMethod::Cookies => LoginMethod::Cookies,
                CliLoginMethod::PasteUrl => LoginMethod::PasteUrl,
            };
            let cookie_header = if cookie_stdin {
                let mut buf = String::new();
                std::io::stdin()
                    .read_to_string(&mut buf)
                    .map_err(|e| DashError::Validation(format!("Failed reading stdin: {e}")))?;
                Some(buf.trim().to_string())
            } else {
                None
            };

            let status = client
                .auth()
                .login(mapped, cookie_header, callback_url, no_browser)
                .await?;

            if json {
                println!("{}", serde_json::to_string_pretty(&status).unwrap());
            } else if !quiet {
                println!("Authentication successful.");
                println!("  Backend: {}", status.backend);
                println!("  Storage: {}", status.storage_kind);
                println!("  Detail:  {}", status.detail);
            }
        }
        AuthAction::Status => {
            let status = client.auth().status()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status).unwrap());
            } else {
                println!(
                    "Status:  {}",
                    if status.authenticated {
                        "Authenticated"
                    } else {
                        "Not authenticated"
                    }
                );
                println!("Backend: {}", status.backend);
                println!("Storage: {}", status.storage_kind);
                if let Some(hint) = status.account_hint {
                    println!("Account: {hint}");
                }
                if let Some(exp) = status.expires_at {
                    println!("Expires: {exp}");
                }
                println!("Detail:  {}", status.detail);
            }
        }
        AuthAction::Logout => {
            client.auth().logout()?;
            if json {
                println!("{}", serde_json::json!({ "logged_out": true }));
            } else if !quiet {
                println!("Logged out and cleared stored DoorDash session secrets.");
            }
        }
    }
    Ok(())
}
