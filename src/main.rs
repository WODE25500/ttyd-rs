use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::net::TcpListener;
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
    let listener = TcpListener::bind((config.listen_ip, config.port))
        .await
        .context("failed to bind the HTTP listener")?;
    let address = listener
        .local_addr()
        .context("failed to read listener address")?;

    println!(
        "Listening on {} (writable: {}, auth: {})",
        config.listen_url(address.port()),
        if config.writable {
            "enabled"
        } else {
            "read-only"
        },
        if config.credential.is_some() {
            "enabled"
        } else {
            "disabled"
        }
    );

    server::serve(listener, config, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}
