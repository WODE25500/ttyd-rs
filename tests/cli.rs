use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use ttyd_rs::cli::parse_from;
use ttyd_rs::config::ServerConfig;

#[test]
fn parses_the_supported_compatibility_subset_and_trailing_command() {
    let cli = parse_from([
        "ttyd-rs",
        "--port",
        "9080",
        "--interface",
        "0.0.0.0",
        "--credential",
        "alice:secret",
        "--writable",
        "--cwd",
        ".",
        "--base-path",
        "/console/",
        "--terminal-type",
        "xterm-test",
        "--check-origin",
        "sh",
        "-c",
        "printf '%s' '-not-an-option'",
    ])
    .expect("the compatibility CLI should parse");

    assert_eq!(cli.port, 9080);
    assert_eq!(cli.interface, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    assert_eq!(cli.credential.as_deref(), Some("alice:secret"));
    assert!(cli.writable);
    assert_eq!(cli.cwd, Some(PathBuf::from(".")));
    assert_eq!(cli.base_path, "/console/");
    assert_eq!(cli.terminal_type, "xterm-test");
    assert!(cli.check_origin);
    assert_eq!(
        cli.command,
        vec![
            OsString::from("sh"),
            OsString::from("-c"),
            OsString::from("printf '%s' '-not-an-option'"),
        ]
    );
}

#[test]
fn defaults_to_loopback_read_only_and_unauthenticated() {
    let cli = parse_from(["ttyd-rs", "sh"]).expect("minimal arguments should parse");

    assert_eq!(cli.port, 7681);
    assert_eq!(cli.interface, IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert!(cli.credential.is_none());
    assert!(!cli.writable);
    assert!(cli.base_path.is_empty());
    assert_eq!(cli.terminal_type, "xterm-256color");
}

#[test]
fn rejects_non_loopback_binding_without_credentials() {
    let cli = parse_from(["ttyd-rs", "--interface", "0.0.0.0", "sh"])
        .expect("Clap accepts the values; policy validation rejects them");
    let error = ServerConfig::try_from(cli).expect_err("public binds require authentication");
    assert!(error.to_string().contains("credentials"));
}

#[test]
fn rejects_unsafe_or_oversized_base_paths() {
    for path in [
        "relative",
        "/ok/../bad",
        "/ok?query=1",
        &format!("/{}", "a".repeat(128)),
    ] {
        let cli = parse_from(["ttyd-rs", "--base-path", path, "sh"])
            .expect("the invalid path is rejected by configuration validation");
        assert!(
            ServerConfig::try_from(cli).is_err(),
            "base path should be rejected: {path}"
        );
    }
}

#[test]
fn rejects_malformed_credentials_and_missing_command() {
    let cli = parse_from(["ttyd-rs", "--credential", "missing-colon", "sh"])
        .expect("Clap parses the raw credential value");
    assert!(ServerConfig::try_from(cli).is_err());

    assert!(parse_from(["ttyd-rs"]).is_err());
}
