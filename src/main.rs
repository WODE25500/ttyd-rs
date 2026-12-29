use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use ttyd_rs::auth::AuthMode;
use ttyd_rs::cli::Cli;
use ttyd_rs::config::ServerConfig;
use ttyd_rs::server;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ttyd-rs: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let config = ServerConfig::try_from(cli).context("configuration is invalid")?;
    let bound = server::bind(config).await?;
    let address = bound.local_addr()?;
    let config = bound.config();
    let auth = match &config.auth {
        AuthMode::None => "disabled",
        AuthMode::Basic(_) => "basic",
        AuthMode::TrustedProxy(_) => "trusted-proxy",
    };

    println!(
        "Listening on {} (transport: {}, writable: {}, auth: {})",
        config.listen_url(address.port()),
        if config.tls.is_some() {
            "tls"
        } else {
            "cleartext"
        },
        if config.writable {
            "enabled"
        } else {
            "read-only"
        },
        auth
    );

    bound
        .serve(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
