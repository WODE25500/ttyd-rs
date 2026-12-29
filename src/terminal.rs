use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use tokio::sync::{mpsc, oneshot};

const OUTPUT_CHANNEL_CAPACITY: usize = 64;
const INPUT_CHANNEL_CAPACITY: usize = 16;
const READ_BUFFER_BYTES: usize = 8192;
const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct TerminalSpec {
    pub command: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub terminal_type: String,
    pub size: PtySize,
    pub user: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExitSummary {
    pub code: u32,
    pub signal: Option<String>,
}

impl ExitSummary {
    pub fn success(&self) -> bool {
        self.code == 0 && self.signal.is_none()
    }

    pub fn close_reason(&self) -> String {
        if let Some(signal) = &self.signal {
            let signal: String = signal
                .chars()
                .filter(|character| character.is_ascii_graphic() || *character == ' ')
                .take(80)
                .collect();
            format!("process terminated by {signal}")
        } else {
            format!("process exited with status {}", self.code)
        }
    }
}

pub struct TerminalSession {
    control: TerminalControl,
    output: mpsc::Receiver<Vec<u8>>,
    exit: oneshot::Receiver<ExitSummary>,
}

pub struct TerminalParts {
    pub control: TerminalControl,
    pub output: mpsc::Receiver<Vec<u8>>,
    pub exit: oneshot::Receiver<ExitSummary>,
}

pub struct TerminalControl {
    master: Option<Box<dyn MasterPty + Send>>,
    input: Option<mpsc::Sender<Vec<u8>>>,
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg(unix)]
    process_group: Option<i32>,
    reader_thread: Option<JoinHandle<()>>,
    writer_thread: Option<JoinHandle<()>>,
    wait_thread: Option<JoinHandle<()>>,
}

impl TerminalSession {
    pub fn start(spec: TerminalSpec) -> Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(spec.size)
            .context("failed to open a pseudo terminal")?;
        let portable_pty::PtyPair { slave, master } = pair;

        let mut command = CommandBuilder::from_argv(spec.command);
        if let Some(cwd) = spec.cwd {
            command.cwd(cwd);
        }
        command.env("TERM", spec.terminal_type);
        if let Some(user) = spec.user {
            command.env("TTYD_USER", user);
        }

        let mut child = slave
            .spawn_command(command)
            .context("failed to start the terminal command")?;
        drop(slave);

        let reader = master
            .try_clone_reader()
            .context("failed to clone the terminal reader")?;
        let writer = master
            .take_writer()
            .context("failed to take the terminal writer")?;
        let mut killer = child.clone_killer();
        #[cfg(unix)]
        let process_group = master.process_group_leader();

        let (output_tx, output) = mpsc::channel(OUTPUT_CHANNEL_CAPACITY);
        let reader_thread = match thread::Builder::new()
            .name("ttyd-pty-reader".to_string())
            .spawn(move || read_terminal(reader, output_tx))
        {
            Ok(handle) => handle,
            Err(error) => {
                let _ = child.kill();
                drop(master);
                return Err(error).context("failed to start the PTY reader thread");
            }
        };

        let (input, input_rx) = mpsc::channel(INPUT_CHANNEL_CAPACITY);
        let writer_thread = match thread::Builder::new()
            .name("ttyd-pty-writer".to_string())
            .spawn(move || write_terminal(writer, input_rx))
        {
            Ok(handle) => handle,
            Err(error) => {
                let _ = child.kill();
                drop(master);
                let _ = reader_thread.join();
                return Err(error).context("failed to start the PTY writer thread");
            }
        };

        let (exit_tx, exit) = oneshot::channel();
        let wait_thread = match thread::Builder::new()
            .name("ttyd-pty-wait".to_string())
            .spawn(move || {
                let summary = match child.wait() {
                    Ok(status) => ExitSummary {
                        code: status.exit_code(),
                        signal: status.signal().map(ToOwned::to_owned),
                    },
                    Err(error) => {
                        eprintln!("ttyd-rs: terminal process wait failed: {error}");
                        ExitSummary {
                            code: 1,
                            signal: None,
                        }
                    }
                };
                let _ = exit_tx.send(summary);
            }) {
            Ok(handle) => handle,
            Err(error) => {
                let _ = killer.kill();
                drop(input);
                drop(master);
                let _ = reader_thread.join();
                let _ = writer_thread.join();
                return Err(error).context("failed to start the PTY wait thread");
            }
        };

        Ok(Self {
            control: TerminalControl {
                master: Some(master),
                input: Some(input),
                killer: Some(killer),
                #[cfg(unix)]
                process_group,
                reader_thread: Some(reader_thread),
                writer_thread: Some(writer_thread),
                wait_thread: Some(wait_thread),
            },
            output,
            exit,
        })
    }

    pub fn split(self) -> TerminalParts {
        TerminalParts {
            control: self.control,
            output: self.output,
            exit: self.exit,
        }
    }
}

impl TerminalControl {
    pub fn resize(&self, size: PtySize) -> Result<()> {
        self.master
            .as_ref()
            .context("terminal control is closed")?
            .resize(size)
            .context("failed to resize the pseudo terminal")
    }

    pub fn input_sender(&self) -> Result<mpsc::Sender<Vec<u8>>> {
        self.input
            .as_ref()
            .cloned()
            .context("terminal input is closed")
    }

    pub async fn shutdown(mut self) {
        if let Some(mut killer) = self.killer.take() {
            let _ = killer.kill();
        }
        self.input.take();
        self.master.take();

        let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
        while !threads_finished(&self) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        #[cfg(unix)]
        if !self
            .wait_thread
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            if let Some(process_group) = self.process_group {
                use nix::sys::signal::{kill, Signal};
                use nix::unistd::Pid;

                if process_group > 0 {
                    let _ = kill(Pid::from_raw(-process_group), Signal::SIGKILL);
                }
            }
        }

        let wait_thread = self.wait_thread.take();
        let writer_thread = self.writer_thread.take();
        let reader_thread = self.reader_thread.take();
        let _ = tokio::task::spawn_blocking(move || {
            if let Some(handle) = wait_thread {
                let _ = handle.join();
            }
            if let Some(handle) = writer_thread {
                let _ = handle.join();
            }
            if let Some(handle) = reader_thread {
                let _ = handle.join();
            }
        })
        .await;
    }
}

fn threads_finished(control: &TerminalControl) -> bool {
    let finished =
        |thread: &Option<JoinHandle<()>>| thread.as_ref().is_none_or(JoinHandle::is_finished);
    finished(&control.wait_thread)
        && finished(&control.writer_thread)
        && finished(&control.reader_thread)
}

impl Drop for TerminalControl {
    fn drop(&mut self) {
        if let Some(mut killer) = self.killer.take() {
            let _ = killer.kill();
        }
    }
}

fn read_terminal(mut reader: Box<dyn Read + Send>, output: mpsc::Sender<Vec<u8>>) {
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => {
                if output.blocking_send(buffer[..length].to_vec()).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn write_terminal(mut writer: Box<dyn Write + Send>, mut input: mpsc::Receiver<Vec<u8>>) {
    while let Some(chunk) = input.blocking_recv() {
        if writer.write_all(&chunk).is_err() || writer.flush().is_err() {
            break;
        }
    }
}
