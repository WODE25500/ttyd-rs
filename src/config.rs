use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::http::HeaderName;

use crate::access::normalize_allowed_host;
use crate::auth::{normalize_base_path, AuthMode, Credential, TrustedProxyConfig};
use crate::cli::Cli;
use crate::rate_limit::RateLimitPolicy;

const MAX_COMMAND_ARGS: usize = 128;
const MAX_COMMAND_BYTES: usize = 128 * 1024;
const MAX_AUTH_HEADER_BYTES: usize = 64;
const MAX_RATE_LIMIT_ENTRIES: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsConfig {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
}

#[derive(Clone)]
pub struct ServerConfig {
    pub listen_ip: IpAddr,
    pub port: u16,
    pub auth: AuthMode,
    pub writable: bool,
    pub cwd: Option<PathBuf>,
    pub terminal_type: String,
    pub base_path: String,
    pub command: Vec<std::ffi::OsString>,
    pub tls: Option<TlsConfig>,
    pub rate_limit: RateLimitPolicy,
    pub allowed_hosts: Vec<String>,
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
        let scheme = if self.tls.is_some() { "https" } else { "http" };
        format!("{scheme}://{host}:{actual_port}{}", self.index_path())
    }

    pub fn validate(&self) -> Result<()> {
        if !self.listen_ip.is_loopback() && !self.auth.is_configured() {
            bail!("non-loopback binds require credentials or trusted-proxy authentication");
        }
        if !self.rate_limit.enabled && !self.listen_ip.is_loopback() {
            bail!("authentication rate limit can only be disabled on a loopback listener");
        }
        if self.rate_limit.max_failures == 0
            || self.rate_limit.max_failures > 1000
            || self.rate_limit.window.is_zero()
            || self.rate_limit.window > Duration::from_secs(3600)
            || !(64..=MAX_RATE_LIMIT_ENTRIES).contains(&self.rate_limit.max_entries)
        {
            bail!("authentication rate-limit policy is outside safe bounds");
        }
        if normalize_base_path(&self.base_path)? != self.base_path {
            bail!("base path must be normalized");
        }
        if self.terminal_type.is_empty()
            || self.terminal_type.len() > 64
            || !self.terminal_type.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+')
            })
        {
            bail!("terminal type must be 1-64 safe ASCII characters");
        }
        if let Some(cwd) = &self.cwd {
            if !cwd.is_dir() {
                bail!("working directory is not a directory: {}", cwd.display());
            }
        }
        validate_command(&self.command)?;
        if let Some(tls) = &self.tls {
            validate_regular_file("TLS certificate", &tls.cert_path)?;
            validate_regular_file("TLS private key", &tls.key_path)?;
        }
        for host in &self.allowed_hosts {
            if normalize_allowed_host(host)? != *host {
                bail!("allowed host must be normalized");
            }
        }
        Ok(())
    }
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerConfig")
            .field("listen_ip", &self.listen_ip)
            .field("port", &self.port)
            .field("auth", &self.auth)
            .field("writable", &self.writable)
            .field("cwd", &self.cwd)
            .field("terminal_type", &self.terminal_type)
            .field("base_path", &self.base_path)
            .field("command_arg_count", &self.command.len())
            .field("tls", &self.tls)
            .field("rate_limit", &self.rate_limit)
            .field("allowed_hosts", &self.allowed_hosts)
            .field("check_origin", &self.check_origin)
            .finish()
    }
}

impl TryFrom<Cli> for ServerConfig {
    type Error = anyhow::Error;

    fn try_from(cli: Cli) -> Result<Self> {
        let auth = build_auth_mode(
            cli.credential.as_deref(),
            cli.auth_header.as_deref(),
            cli.trusted_proxy,
        )?;
        if !cli.interface.is_loopback() && !auth.is_configured() {
            bail!("non-loopback binds require credentials or trusted-proxy authentication");
        }

        let base_path = normalize_base_path(&cli.base_path).context("invalid --base-path value")?;
        let tls = build_tls_config(cli.ssl, cli.ssl_cert, cli.ssl_key)?;
        let rate_limit = build_rate_limit(
            cli.disable_auth_rate_limit,
            cli.auth_failure_limit,
            cli.auth_failure_window_seconds,
            cli.auth_rate_limit_max_entries,
            cli.interface,
        )?;
        let allowed_hosts = cli
            .allowed_host
            .iter()
            .map(|host| normalize_allowed_host(host).with_context(|| "invalid --allowed-host"))
            .collect::<Result<Vec<_>>>()?;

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

        let config = Self {
            listen_ip: cli.interface,
            port: cli.port,
            auth,
            writable: cli.writable,
            cwd: cli.cwd,
            terminal_type: cli.terminal_type,
            base_path,
            command: cli.command,
            tls,
            rate_limit,
            allowed_hosts,
            check_origin: cli.check_origin,
        };
        config.validate()?;
        Ok(config)
    }
}

fn build_auth_mode(
    credential: Option<&str>,
    auth_header: Option<&str>,
    trusted_proxies: Vec<ipnet::IpNet>,
) -> Result<AuthMode> {
    match (credential, auth_header) {
        (Some(_), Some(_)) => {
            bail!("--credential and --auth-header are mutually exclusive")
        }
        (Some(value), None) => {
            if !trusted_proxies.is_empty() {
                bail!("--trusted-proxy requires --auth-header");
            }
            Ok(AuthMode::Basic(
                Credential::parse(value).context("invalid --credential; expected USER:PASSWORD")?,
            ))
        }
        (None, Some(value)) => {
            if trusted_proxies.is_empty() {
                bail!("--auth-header requires at least one --trusted-proxy CIDR");
            }
            let header_name = parse_proxy_header_name(value)?;
            Ok(AuthMode::TrustedProxy(
                TrustedProxyConfig::new(header_name, trusted_proxies)
                    .context("invalid --auth-header configuration")?,
            ))
        }
        (None, None) => {
            if !trusted_proxies.is_empty() {
                bail!("--trusted-proxy requires --auth-header");
            }
            Ok(AuthMode::None)
        }
    }
}

fn parse_proxy_header_name(raw: &str) -> Result<HeaderName> {
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES || raw != raw.trim() || !raw.is_ascii() {
        bail!("proxy identity header name is invalid");
    }
    let header =
        HeaderName::from_bytes(raw.as_bytes()).context("proxy identity header name is invalid")?;
    Ok(header)
}

fn build_tls_config(
    ssl: bool,
    cert_path: Option<PathBuf>,
    key_path: Option<PathBuf>,
) -> Result<Option<TlsConfig>> {
    match (ssl, cert_path, key_path) {
        (false, None, None) => Ok(None),
        (false, _, _) => bail!("TLS certificate and key require --ssl"),
        (true, Some(cert_path), Some(key_path)) => {
            validate_regular_file("TLS certificate", &cert_path)?;
            validate_regular_file("TLS private key", &key_path)?;
            Ok(Some(TlsConfig {
                cert_path,
                key_path,
            }))
        }
        (true, _, _) => bail!("--ssl requires both --ssl-cert and --ssl-key"),
    }
}

fn validate_regular_file(description: &str, path: &std::path::Path) -> Result<()> {
    let metadata = std::fs::metadata(path)
        .with_context(|| format!("{description} does not exist: {}", path.display()))?;
    if !metadata.is_file() {
        bail!("{description} is not a regular file: {}", path.display());
    }
    Ok(())
}

fn build_rate_limit(
    disabled: bool,
    max_failures: u32,
    window_seconds: u64,
    max_entries: usize,
    listen_ip: IpAddr,
) -> Result<RateLimitPolicy> {
    if !(1..=1000).contains(&max_failures) {
        bail!("--auth-failure-limit must be between 1 and 1000");
    }
    if !(1..=3600).contains(&window_seconds) {
        bail!("--auth-failure-window-seconds must be between 1 and 3600");
    }
    if !(64..=MAX_RATE_LIMIT_ENTRIES).contains(&max_entries) {
        bail!("--auth-rate-limit-max-entries must be between 64 and 1000000");
    }
    if disabled && !listen_ip.is_loopback() {
        bail!("authentication rate limit can only be disabled on a loopback listener");
    }
    Ok(RateLimitPolicy {
        enabled: !disabled,
        max_failures: max_failures as usize,
        window: Duration::from_secs(window_seconds),
        max_entries,
    })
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
