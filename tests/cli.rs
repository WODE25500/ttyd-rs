use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::Duration;

use ipnet::IpNet;
use ttyd_rs::auth::AuthMode;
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
fn configures_tls_only_when_enable_flag_and_both_paths_are_present() {
    let temp = tempfile::tempdir().expect("temp directory");
    let cert = temp.path().join("cert.pem");
    let key = temp.path().join("key.pem");
    std::fs::write(&cert, b"placeholder").expect("write cert placeholder");
    std::fs::write(&key, b"placeholder").expect("write key placeholder");

    let cli = parse_from([
        "ttyd-rs",
        "--ssl",
        "--ssl-cert",
        cert.to_str().expect("UTF-8 cert path"),
        "--ssl-key",
        key.to_str().expect("UTF-8 key path"),
        "sh",
    ])
    .expect("valid TLS CLI syntax");
    let config = ServerConfig::try_from(cli).expect("complete TLS configuration");
    let tls = config.tls.expect("TLS enabled");
    assert_eq!(tls.cert_path, cert);
    assert_eq!(tls.key_path, key);

    for args in [
        vec!["ttyd-rs", "--ssl", "sh"],
        vec!["ttyd-rs", "--ssl", "--ssl-cert", "cert.pem", "sh"],
        vec!["ttyd-rs", "--ssl", "--ssl-key", "key.pem", "sh"],
        vec![
            "ttyd-rs",
            "--ssl-cert",
            "cert.pem",
            "--ssl-key",
            "key.pem",
            "sh",
        ],
    ] {
        let cli = parse_from(args).expect("Clap accepts TLS option combinations");
        assert!(
            ServerConfig::try_from(cli).is_err(),
            "incomplete TLS configuration must be rejected"
        );
    }
}

#[test]
fn proxy_header_auth_requires_an_explicit_trusted_proxy_allowlist() {
    let without_allowlist = parse_from(["ttyd-rs", "--auth-header", "X-Forwarded-User", "sh"])
        .expect("Clap accepts the header");
    let error = ServerConfig::try_from(without_allowlist)
        .expect_err("ambient proxy headers must not be trusted by default");
    assert!(error.to_string().contains("trusted-proxy"));

    let cli = parse_from([
        "ttyd-rs",
        "--auth-header",
        "X-Forwarded-User",
        "--trusted-proxy",
        "127.0.0.1/32",
        "--trusted-proxy",
        "::1/128",
        "sh",
    ])
    .expect("trusted proxy configuration parses");
    let config = ServerConfig::try_from(cli).expect("trusted proxy configuration is valid");
    let AuthMode::TrustedProxy(proxy) = config.auth else {
        panic!("expected trusted proxy auth mode");
    };
    assert_eq!(proxy.header_name().as_str(), "x-forwarded-user");
    assert_eq!(
        proxy.trusted_proxies(),
        vec![
            "127.0.0.1/32".parse::<IpNet>().expect("IPv4 CIDR"),
            "::1/128".parse::<IpNet>().expect("IPv6 CIDR"),
        ]
    );
}

#[test]
fn rejects_conflicting_or_incomplete_proxy_auth_configuration() {
    for args in [
        vec![
            "ttyd-rs",
            "--auth-header",
            "X-Forwarded-User",
            "--trusted-proxy",
            "127.0.0.1/32",
            "--credential",
            "alice:secret",
            "sh",
        ],
        vec!["ttyd-rs", "--trusted-proxy", "127.0.0.1/32", "sh"],
        vec![
            "ttyd-rs",
            "--auth-header",
            "comma,value",
            "--trusted-proxy",
            "127.0.0.1/32",
            "sh",
        ],
    ] {
        let cli = parse_from(args).expect("Clap accepts raw proxy options");
        assert!(ServerConfig::try_from(cli).is_err());
    }
}

#[test]
fn rate_limit_defaults_and_explicit_policy_are_typed_and_bounded() {
    let default = ServerConfig::try_from(parse_from(["ttyd-rs", "sh"]).expect("defaults"))
        .expect("valid defaults");
    assert!(default.rate_limit.enabled);
    assert_eq!(default.rate_limit.max_failures, 10);
    assert_eq!(default.rate_limit.window, Duration::from_secs(60));
    assert_eq!(default.rate_limit.max_entries, 4096);

    let configured = ServerConfig::try_from(
        parse_from([
            "ttyd-rs",
            "--auth-failure-limit",
            "3",
            "--auth-failure-window-seconds",
            "15",
            "--auth-rate-limit-max-entries",
            "128",
            "sh",
        ])
        .expect("configured rate limit"),
    )
    .expect("valid rate limit");
    assert_eq!(configured.rate_limit.max_failures, 3);
    assert_eq!(configured.rate_limit.window, Duration::from_secs(15));
    assert_eq!(configured.rate_limit.max_entries, 128);

    for args in [
        vec!["ttyd-rs", "--auth-failure-limit", "0", "sh"],
        vec!["ttyd-rs", "--auth-failure-window-seconds", "0", "sh"],
        vec!["ttyd-rs", "--auth-rate-limit-max-entries", "1", "sh"],
    ] {
        let cli = parse_from(args).expect("Clap accepts numeric values");
        assert!(ServerConfig::try_from(cli).is_err());
    }
}

#[test]
fn disabling_rate_limit_is_explicit_and_rejected_on_public_binds() {
    let loopback = ServerConfig::try_from(
        parse_from([
            "ttyd-rs",
            "--credential",
            "alice:secret",
            "--disable-auth-rate-limit",
            "sh",
        ])
        .expect("loopback disable syntax"),
    )
    .expect("loopback explicit disablement is allowed");
    assert!(!loopback.rate_limit.enabled);

    let public = parse_from([
        "ttyd-rs",
        "--interface",
        "0.0.0.0",
        "--credential",
        "alice:secret",
        "--disable-auth-rate-limit",
        "sh",
    ])
    .expect("public disable syntax");
    let error = ServerConfig::try_from(public)
        .expect_err("rate limit cannot be disabled on a non-loopback listener");
    assert!(error.to_string().contains("rate limit"));
}

#[test]
fn allowed_hosts_are_normalized_and_strictly_validated() {
    let cli = parse_from([
        "ttyd-rs",
        "--credential",
        "alice:secret",
        "--allowed-host",
        "Terminal.Example.Test",
        "--allowed-host",
        "192.0.2.10",
        "sh",
    ])
    .expect("allowed hosts parse");
    let config = ServerConfig::try_from(cli).expect("valid allowed hosts");
    assert_eq!(
        config.allowed_hosts,
        vec!["terminal.example.test", "192.0.2.10"]
    );

    for value in [
        "*.example.test",
        "bad,host",
        "https://example.test",
        "bad host",
    ] {
        let cli = parse_from(["ttyd-rs", "--allowed-host", value, "sh"])
            .expect("Clap accepts raw host values");
        assert!(
            ServerConfig::try_from(cli).is_err(),
            "invalid allowed host must fail: {value}"
        );
    }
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
