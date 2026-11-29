use tracing_subscriber::EnvFilter;

/// Initialize structured logging on stderr so stdout remains clean for CLI tables and `--json`.
/// Secrets (cookies, bearer tokens, CSRF tokens, authorization headers) MUST never be passed to
/// `tracing::*!` macros.
pub fn init_logging(verbose: bool, quiet: bool) {
    let default_level = if quiet {
        "error"
    } else if verbose {
        "dashctl=debug,warn"
    } else {
        "dashctl=warn"
    };

    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .try_init();
}

/// Redact sensitive strings before logging or displaying diagnostics.
pub fn redact_token(value: &str) -> String {
    if value.is_empty() {
        return "<empty>".to_string();
    }
    if value.len() <= 8 {
        return "[REDACTED]".to_string();
    }
    format!("{}...[REDACTED]", &value[..4])
}
