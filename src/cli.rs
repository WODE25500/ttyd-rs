use std::ffi::OsString;
use std::net::IpAddr;
use std::path::PathBuf;

use clap::Parser;
use ipnet::IpNet;

/// Command-line compatibility subset for upstream ttyd.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "ttyd-rs",
    version,
    about = "Share a terminal over the web (Rust compatibility prototype)",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Port to listen on (use 0 for an ephemeral port).
    #[arg(short = 'p', long = "port", default_value_t = 7681)]
    pub port: u16,

    /// Network interface/IP address to bind.
    #[arg(
        short = 'i',
        long = "interface",
        default_value = "127.0.0.1",
        value_parser = clap::value_parser!(IpAddr)
    )]
    pub interface: IpAddr,

    /// Basic authentication credential in USER:PASSWORD format.
    #[arg(short = 'c', long = "credential", value_name = "USER:PASSWORD")]
    pub credential: Option<String>,

    /// Trust one identity header only from explicitly allowlisted proxy CIDRs.
    #[arg(short = 'H', long = "auth-header", value_name = "HEADER")]
    pub auth_header: Option<String>,

    /// Direct proxy peer CIDR allowed to supply --auth-header (repeatable).
    #[arg(long = "trusted-proxy", value_name = "CIDR")]
    pub trusted_proxy: Vec<IpNet>,

    /// Additional public or loopback Host name allowed by Host/Origin validation.
    #[arg(long = "allowed-host", value_name = "HOST")]
    pub allowed_host: Vec<String>,

    /// Maximum failed authentication attempts per source and window.
    #[arg(long = "auth-failure-limit", default_value_t = 10)]
    pub auth_failure_limit: u32,

    /// Authentication-failure accounting window in seconds.
    #[arg(long = "auth-failure-window-seconds", default_value_t = 60)]
    pub auth_failure_window_seconds: u64,

    /// Maximum bounded authentication source entries retained in memory.
    #[arg(long = "auth-rate-limit-max-entries", default_value_t = 4096)]
    pub auth_rate_limit_max_entries: usize,

    /// Explicitly disable authentication-failure rate limiting on loopback.
    #[arg(long = "disable-auth-rate-limit")]
    pub disable_auth_rate_limit: bool,

    /// Allow browser clients to write to the terminal PTY.
    #[arg(short = 'W', long = "writable")]
    pub writable: bool,

    /// Working directory for the child command.
    #[arg(short = 'w', long = "cwd")]
    pub cwd: Option<PathBuf>,

    /// Base path used behind a reverse proxy.
    #[arg(short = 'b', long = "base-path", default_value = "")]
    pub base_path: String,

    /// Value of the TERM environment variable for the child.
    #[arg(short = 'T', long = "terminal-type", default_value = "xterm-256color")]
    pub terminal_type: String,

    /// Enable native TLS for HTTPS and WSS.
    #[arg(short = 'S', long = "ssl")]
    pub ssl: bool,

    /// PEM certificate chain for TLS.
    #[arg(short = 'C', long = "ssl-cert", value_name = "PATH")]
    pub ssl_cert: Option<PathBuf>,

    /// PEM private key for TLS.
    #[arg(short = 'K', long = "ssl-key", value_name = "PATH")]
    pub ssl_key: Option<PathBuf>,

    /// Accepted for upstream CLI compatibility; same-origin checks are always enforced.
    #[arg(short = 'O', long = "check-origin")]
    pub check_origin: bool,

    /// Command and arguments to run in a PTY/ConPTY.
    #[arg(
        value_name = "COMMAND",
        required = true,
        num_args = 1..,
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    pub command: Vec<OsString>,
}

pub fn parse_from<I, T>(arguments: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    Cli::try_parse_from(arguments)
}
