use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    dashctl::run_cli().await
}
