use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use ttyd_rs::auth::{AuthMode, Credential};
use ttyd_rs::config::ServerConfig;
use ttyd_rs::rate_limit::RateLimitPolicy;
use ttyd_rs::server::bind;

pub struct TestServer {
    pub addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<anyhow::Result<()>>>,
}

impl TestServer {
    pub async fn start(config: ServerConfig) -> Self {
        Self::try_start(config).await.expect("bind test server")
    }

    pub async fn try_start(config: ServerConfig) -> anyhow::Result<Self> {
        let bound = bind(config).await?;
        let addr = bound.local_addr().expect("listener address");
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let task = tokio::spawn(bound.serve(async move {
            let _ = shutdown_rx.await;
        }));
        Ok(Self {
            addr,
            shutdown: Some(shutdown_tx),
            task: Some(task),
        })
    }

    pub async fn stop(mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            self.task.take().expect("server task present"),
        )
        .await
        .expect("server shutdown timeout")
        .expect("server task join")
        .expect("server result");
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub fn test_config(command: Vec<OsString>, writable: bool) -> ServerConfig {
    ServerConfig {
        listen_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
        port: 0,
        auth: AuthMode::Basic(Credential::parse("alice:s3cret").expect("valid test credential")),
        writable,
        cwd: None,
        terminal_type: "xterm-256color".to_string(),
        base_path: String::new(),
        command,
        tls: None,
        rate_limit: RateLimitPolicy::default(),
        allowed_hosts: Vec::new(),
        check_origin: true,
    }
}

#[cfg(windows)]
pub fn round_trip_command() -> Vec<OsString> {
    vec![
        OsString::from("powershell.exe"),
        OsString::from("-NoLogo"),
        OsString::from("-NoProfile"),
        OsString::from("-Command"),
        OsString::from(
            "[Console]::Out.WriteLine('READY'); $line=[Console]::In.ReadLine(); [Console]::Out.WriteLine('ECHO:' + $line); exit 23",
        ),
    ]
}

#[cfg(not(windows))]
pub fn round_trip_command() -> Vec<OsString> {
    vec![
        OsString::from("/bin/sh"),
        OsString::from("-c"),
        OsString::from(
            "printf 'READY\\n'; IFS= read -r line; printf 'ECHO:%s\\n' \"$line\"; exit 23",
        ),
    ]
}

#[cfg(windows)]
pub fn plain_round_trip_command() -> Vec<OsString> {
    vec![
        OsString::from("cmd.exe"),
        OsString::from("/V:ON"),
        OsString::from("/Q"),
        OsString::from("/D"),
        OsString::from("/C echo READY& set /p line=& echo ECHO:!line!& exit /b 23"),
    ]
}

#[cfg(not(windows))]
pub fn plain_round_trip_command() -> Vec<OsString> {
    round_trip_command()
}

#[cfg(windows)]
pub fn resize_command() -> Vec<OsString> {
    vec![
        OsString::from("powershell.exe"),
        OsString::from("-NoLogo"),
        OsString::from("-NoProfile"),
        OsString::from("-Command"),
        OsString::from(
            "[Console]::Out.WriteLine('READY'); $null=[Console]::In.ReadLine(); $s=$Host.UI.RawUI.WindowSize; [Console]::Out.WriteLine('SIZE:' + $s.Width + 'x' + $s.Height); exit 0",
        ),
    ]
}

#[cfg(not(windows))]
pub fn resize_command() -> Vec<OsString> {
    vec![
        OsString::from("/bin/sh"),
        OsString::from("-c"),
        OsString::from(
            "printf 'READY\\n'; IFS= read -r line; set -- $(stty size); printf 'SIZE:%sx%s\\n' \"$2\" \"$1\"; exit 0",
        ),
    ]
}

#[cfg(windows)]
pub fn exit_command(marker: &str) -> Vec<OsString> {
    vec![
        OsString::from("cmd.exe"),
        OsString::from("/Q"),
        OsString::from("/D"),
        OsString::from("/C"),
        OsString::from(format!("echo {marker}")),
    ]
}

#[cfg(windows)]
pub fn user_probe_command() -> Vec<OsString> {
    vec![
        OsString::from("cmd.exe"),
        OsString::from("/Q"),
        OsString::from("/D"),
        OsString::from("/V:ON"),
        OsString::from("/C"),
        OsString::from("echo USER:!TTYD_USER!"),
    ]
}

#[cfg(not(windows))]
pub fn user_probe_command() -> Vec<OsString> {
    vec![
        OsString::from("/bin/sh"),
        OsString::from("-c"),
        OsString::from("printf 'USER:%s\\n' \"$TTYD_USER\""),
    ]
}

#[cfg(windows)]
pub fn probe_command(directory: &Path) -> Vec<OsString> {
    let script_path = directory.join("terminal-probe.ps1");
    std::fs::write(
        &script_path,
        "param([string]$Value)\n\
         [Console]::Out.WriteLine('CWD:' + (Get-Location).Path)\n\
         [Console]::Out.WriteLine('ARG:' + $Value)\n\
         if ($env:SystemRoot) { [Console]::Out.WriteLine('ENV:present') } else { [Console]::Out.WriteLine('ENV:missing') }\n\
         [Console]::Out.WriteLine('PROBE_DONE')\n",
    )
    .expect("write PowerShell probe");
    vec![
        OsString::from("powershell.exe"),
        OsString::from("-NoLogo"),
        OsString::from("-NoProfile"),
        OsString::from("-ExecutionPolicy"),
        OsString::from("Bypass"),
        OsString::from("-File"),
        script_path.into_os_string(),
        OsString::from("-Value"),
        OsString::from("value with spaces"),
    ]
}

#[cfg(not(windows))]
pub fn probe_command(directory: &Path) -> Vec<OsString> {
    let script_path = directory.join("terminal-probe.sh");
    std::fs::write(
        &script_path,
        "printf 'CWD:%s\\n' \"$PWD\"\n\
         printf 'ARG:%s\\n' \"$1\"\n\
         if [ -n \"$PATH\" ]; then printf 'ENV:present\\n'; else printf 'ENV:missing\\n'; fi\n\
         printf 'PROBE_DONE\\n'\n",
    )
    .expect("write shell probe");
    vec![
        OsString::from("/bin/sh"),
        script_path.into_os_string(),
        OsString::from("value with spaces"),
    ]
}

#[cfg(not(windows))]
pub fn exit_command(marker: &str) -> Vec<OsString> {
    vec![
        OsString::from("/bin/sh"),
        OsString::from("-c"),
        OsString::from(format!("printf '{marker}\\n'")),
    ]
}
