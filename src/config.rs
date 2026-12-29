use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use crate::auth::{normalize_base_path, Credential};
use crate::cli::Cli;

const MAX_COMMAND_ARGS: usize = 128;
const MAX_COMMAND_BYTES: usize = 128 * 1024;

#[derive(Clone)]
pub struct ServerConfig {
    pub listen_ip: IpAddr,
    pub port: u16,
    pub credential: Option<Credential>,
    pub writable: bool,
    pub cwd: Option<PathBuf>,
    pub terminal_type: String,
    pub base_path: String,
    pub command: Vec<std::ffi::OsString>,
    /// Retained for CLI compatibility; origin validation is always enforced.
    pub check_origin: bool,
}

impl ServerConfig {
    pub fn index_path(&self) -> String {
        if self.base_path.is_empty() {
            "/".to_string()
        } else {
            format!("{}/", self.base_path)
        }
    }

    pub fn websocket_path(&self) -> String {
        format!("{}/ws", self.base_path)
    }

    pub fn token_path(&self) -> String {
        format!("{}/token", self.base_path)
    }

    pub fn listen_url(&self, actual_port: u16) -> String {
        let host = match self.listen_ip {
            IpAddr::V4(address) => address.to_string(),
            IpAddr::V6(address) => format!("[{address}]"),
        };
        format!("http://{host}:{actual_port}{}", self.index_path())
    }
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerConfig")
            .field("listen_ip", &self.listen_ip)
            .field("port", &self.port)
            .field("credential", &self.credential)
            .field("writable", &self.writable)
            .field("cwd", &self.cwd)
            .field("terminal_type", &self.terminal_type)
            .field("base_path", &self.base_path)
            .field("command_arg_count", &self.command.len())
            .field("check_origin", &self.check_origin)
            .finish()
    }
}

impl TryFrom<Cli> for ServerConfig {
    type Error = anyhow::Error;

    fn try_from(cli: Cli) -> Result<Self> {
        let credential = cli
            .credential
            .as_deref()
            .map(Credential::parse)
            .transpose()
            .context("invalid --credential; expected USER:PASSWORD")?;

        if !cli.interface.is_loopback() && credential.is_none() {
            bail!("non-loopback binds require credentials");
        }

        let base_path = normalize_base_path(&cli.base_path).context("invalid --base-path value")?;

        if cli.terminal_type.is_empty()
            || cli.terminal_type.len() > 64
            || !cli.terminal_type.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+')
            })
        {
            bail!("terminal type must be 1-64 safe ASCII characters");
        }

        if let Some(cwd) = &cli.cwd {
            let metadata = std::fs::metadata(cwd)
                .with_context(|| format!("working directory does not exist: {}", cwd.display()))?;
            if !metadata.is_dir() {
                bail!("working directory is not a directory: {}", cwd.display());
            }
        }

        validate_command(&cli.command)?;

        Ok(Self {
            listen_ip: cli.interface,
            port: cli.port,
            credential,
            writable: cli.writable,
            cwd: cli.cwd,
            terminal_type: cli.terminal_type,
            base_path,
            command: cli.command,
            check_origin: cli.check_origin,
        })
    }
}

fn validate_command(command: &[std::ffi::OsString]) -> Result<()> {
    if command.is_empty() {
        bail!("a command is required");
    }
    if command.len() > MAX_COMMAND_ARGS {
        bail!("command has too many arguments");
    }

    let mut total_bytes = 0usize;
    for argument in command {
        total_bytes = total_bytes
            .checked_add(argument.len())
            .context("command length overflow")?;
        if total_bytes > MAX_COMMAND_BYTES {
            bail!("command is too large");
        }
    }
    Ok(())
}
