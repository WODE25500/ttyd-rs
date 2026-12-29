mod common;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{header, HeaderName, HeaderValue};
use futures_util::{SinkExt, StreamExt};
use ipnet::IpNet;
use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{
    connect_async, connect_async_tls_with_config, Connector, MaybeTlsStream, WebSocketStream,
};

use common::{
    exit_command, plain_round_trip_command, probe_command, resize_command, round_trip_command,
    test_config, user_probe_command, TestServer,
};
use ttyd_rs::auth::{AuthMode, TrustedProxyConfig};
use ttyd_rs::config::TlsConfig;
use ttyd_rs::rate_limit::RateLimitPolicy;

const TEST_TOKEN: &str = "YWxpY2U6czNjcmV0";
const MAX_WS_MESSAGE_BYTES: usize = 64 * 1024;

struct RawResponse {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

async fn raw_get(addr: SocketAddr, path: &str, authorization: Option<&str>) -> RawResponse {
    let mut headers = Vec::new();
    if let Some(value) = authorization {
        headers.push(("Authorization", value));
    }
    raw_get_custom(addr, path, Some(&addr.to_string()), &headers).await
}

async fn raw_get_custom(
    addr: SocketAddr,
    path: &str,
    host: Option<&str>,
    headers: &[(&str, &str)],
) -> RawResponse {
    let mut stream = TcpStream::connect(addr).await.expect("connect HTTP");
    let mut request = format!("GET {path} HTTP/1.1\r\nConnection: close\r\nAccept: */*\r\n");
    if let Some(host) = host {
        request.push_str(&format!("Host: {host}\r\n"));
    }
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write HTTP");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read HTTP");
    parse_raw_response(&bytes)
}

fn parse_raw_response(bytes: &[u8]) -> RawResponse {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("HTTP header terminator");
    let head = String::from_utf8_lossy(&bytes[..split]).to_string();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("HTTP status");
    RawResponse {
        status,
        headers: lines.collect::<Vec<_>>().join("\n"),
        body: bytes[split + 4..].to_vec(),
    }
}

async fn connect_ws(
    addr: SocketAddr,
    base_path: &str,
    authorization: Option<&str>,
    origin: Option<&str>,
    protocol: Option<&str>,
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, tokio_tungstenite::tungstenite::Error> {
    let mut request = format!("ws://{addr}{base_path}/ws")
        .into_client_request()
        .expect("valid WebSocket URI");
    if let Some(value) = authorization {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(value).expect("valid authorization header"),
        );
    }
    if let Some(value) = origin {
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_str(value).expect("valid origin header"),
        );
    }
    if let Some(value) = protocol {
        request.headers_mut().insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_str(value).expect("valid protocol header"),
        );
    }
    connect_async(request).await.map(|(socket, _)| socket)
}

async fn connect_ws_headers(
    uri: &str,
    host: Option<&str>,
    authorization: Option<&str>,
    origin: &str,
    extra_headers: &[(HeaderName, HeaderValue)],
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, String> {
    let mut request = uri
        .into_client_request()
        .map_err(|error| error.to_string())?;
    if let Some(host) = host {
        request.headers_mut().insert(
            header::HOST,
            HeaderValue::from_str(host).map_err(|error| error.to_string())?,
        );
    }
    if let Some(authorization) = authorization {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(authorization).map_err(|error| error.to_string())?,
        );
    }
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_str(origin).map_err(|error| error.to_string())?,
    );
    request.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static("tty"),
    );
    for (name, value) in extra_headers {
        request.headers_mut().append(name.clone(), value.clone());
    }
    connect_async(request)
        .await
        .map(|(socket, _)| socket)
        .map_err(|error| error.to_string())
}

struct TestTlsMaterial {
    cert_path: PathBuf,
    key_path: PathBuf,
    cert_der: CertificateDer<'static>,
}

fn generate_tls_material(directory: &std::path::Path) -> TestTlsMaterial {
    let CertifiedKey { cert, signing_key } =
        generate_simple_self_signed(vec!["localhost".to_string(), "127.0.0.1".to_string()])
            .expect("generate self-signed certificate");
    let cert_path = directory.join("cert.pem");
    let key_path = directory.join("key.pem");
    std::fs::write(&cert_path, cert.pem()).expect("write certificate");
    std::fs::write(&key_path, signing_key.serialize_pem()).expect("write private key");
    TestTlsMaterial {
        cert_path,
        key_path,
        cert_der: cert.der().clone(),
    }
}

fn tls_client_config(cert_der: CertificateDer<'static>) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(cert_der).expect("trust test certificate");
    Arc::new(
        ClientConfig::builder_with_provider(tls_crypto_provider())
            .with_safe_default_protocol_versions()
            .expect("safe TLS protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

#[allow(deprecated)] // The ring-only feature set avoids the larger aws-lc native build.
fn tls_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

async fn https_get(
    addr: SocketAddr,
    path: &str,
    host: &str,
    headers: &[(&str, &str)],
    client_config: Arc<ClientConfig>,
) -> RawResponse {
    let tcp = TcpStream::connect(addr).await.expect("connect HTTPS");
    let connector = TlsConnector::from(client_config);
    let server_name = ServerName::try_from("localhost")
        .expect("TLS server name")
        .to_owned();
    let mut stream = connector
        .connect(server_name, tcp)
        .await
        .expect("TLS handshake");
    let mut request =
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept: */*\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write HTTPS request");
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .await
        .expect("read HTTPS response");
    parse_raw_response(&bytes)
}

async fn start_session(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    include_token: bool,
    columns: u16,
    rows: u16,
) {
    let auth = if include_token {
        format!(",\"AuthToken\":\"{TEST_TOKEN}\"")
    } else {
        String::new()
    };
    socket
        .send(Message::Text(
            format!("{{\"columns\":{columns},\"rows\":{rows}{auth}}}").into(),
        ))
        .await
        .expect("send session start");
}

async fn recv_output_until(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    needle: &str,
) -> Vec<u8> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut output = Vec::new();
    let mut cursor_position_replied = false;
    loop {
        let message = match tokio::time::timeout_at(deadline, socket.next()).await {
            Ok(message) => message,
            Err(_) => panic!(
                "terminal output timeout before {needle:?}; received: {:?}",
                String::from_utf8_lossy(&output)
            ),
        }
        .expect("socket ended before output")
        .expect("WebSocket message");
        match message {
            Message::Binary(bytes) if bytes.first() == Some(&b'0') => {
                output.extend_from_slice(&bytes[1..]);
                if !cursor_position_replied && output.windows(4).any(|bytes| bytes == b"\x1b[6n") {
                    cursor_position_replied = true;
                    socket
                        .send(Message::binary(vec![
                            b'0', 0x1b, b'[', b'1', b';', b'1', b'R',
                        ]))
                        .await
                        .expect("reply to terminal cursor-position query");
                }
                if String::from_utf8_lossy(&output).contains(needle) {
                    return output;
                }
            }
            Message::Close(frame) => panic!("socket closed before {needle:?}: {frame:?}"),
            _ => {}
        }
    }
}

#[tokio::test]
async fn http_authentication_and_base_paths_are_enforced() {
    let server = TestServer::start(test_config(round_trip_command(), true)).await;
    let wrong = format!("Basic {}", "d3Jvbmc6d3Jvbmc=");
    let correct = format!("Basic {TEST_TOKEN}");

    let rejected = raw_get(server.addr, "/", None).await;
    assert_eq!(rejected.status, 401);
    assert!(rejected
        .headers
        .to_ascii_lowercase()
        .contains("www-authenticate: basic realm=\"ttyd\""));

    let wrong_response = raw_get(server.addr, "/", Some(&wrong)).await;
    assert_eq!(wrong_response.status, 401);

    let index = raw_get(server.addr, "/", Some(&correct)).await;
    assert_eq!(index.status, 200);
    assert!(String::from_utf8_lossy(&index.body).contains("<!DOCTYPE html>"));
    assert!(index
        .headers
        .to_ascii_lowercase()
        .contains("cache-control: no-store"));

    let token = raw_get(server.addr, "/token", Some(&correct)).await;
    assert_eq!(token.status, 200);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&token.body).expect("token JSON"),
        serde_json::json!({"token": TEST_TOKEN})
    );

    assert_eq!(
        raw_get(server.addr, "/missing", Some(&correct))
            .await
            .status,
        404
    );
    server.stop().await;
}

#[tokio::test]
async fn base_path_redirects_and_serves_the_upstream_route_layout() {
    let mut config = test_config(round_trip_command(), true);
    config.base_path = "/mounted/here".into();
    let server = TestServer::start(config).await;
    let auth = format!("Basic {TEST_TOKEN}");

    let redirect = raw_get(server.addr, "/mounted/here", Some(&auth)).await;
    assert_eq!(redirect.status, 302);
    assert!(redirect
        .headers
        .to_ascii_lowercase()
        .contains("location: /mounted/here/"));

    assert_eq!(raw_get(server.addr, "/", Some(&auth)).await.status, 404);
    assert_eq!(
        raw_get(server.addr, "/mounted/here/", Some(&auth))
            .await
            .status,
        200
    );
    server.stop().await;
}

#[tokio::test]
async fn host_and_origin_policy_keeps_loopback_and_reverse_proxy_deployments_working() {
    let mut config = test_config(round_trip_command(), true);
    config.allowed_hosts = vec!["terminal.example.test".to_string()];
    let server = TestServer::start(config).await;
    let auth = format!("Basic {TEST_TOKEN}");

    let rebound = raw_get_custom(
        server.addr,
        "/",
        Some("attacker.example"),
        &[("Authorization", &auth)],
    )
    .await;
    assert_eq!(rebound.status, 403);

    let proxy_host = raw_get_custom(
        server.addr,
        "/",
        Some("terminal.example.test"),
        &[("Authorization", &auth)],
    )
    .await;
    assert_eq!(proxy_host.status, 200);

    let mut socket = connect_ws_headers(
        &format!("ws://{}/ws", server.addr),
        Some("terminal.example.test"),
        Some(&auth),
        "https://terminal.example.test",
        &[
            (
                HeaderName::from_static("x-forwarded-host"),
                HeaderValue::from_static("ignored.example"),
            ),
            (
                HeaderName::from_static("x-forwarded-proto"),
                HeaderValue::from_static("http"),
            ),
        ],
    )
    .await
    .expect("preserved Host and Origin work behind a TLS reverse proxy");
    start_session(&mut socket, true, 80, 24).await;
    recv_output_until(&mut socket, "READY").await;
    socket
        .send(Message::Close(None))
        .await
        .expect("close socket");

    assert!(connect_ws_headers(
        &format!("ws://{}/ws", server.addr),
        Some("attacker.example"),
        Some(&auth),
        "http://attacker.example",
        &[],
    )
    .await
    .is_err());

    server.stop().await;
}

#[tokio::test]
async fn trusted_proxy_identity_is_strict_single_header_and_sets_ttyd_user() {
    let mut config = test_config(user_probe_command(), false);
    config.auth = AuthMode::TrustedProxy(
        TrustedProxyConfig::new(
            HeaderName::from_static("x-forwarded-user"),
            vec!["127.0.0.1/32".parse::<IpNet>().expect("IPv4 CIDR")],
        )
        .expect("trusted proxy config"),
    );
    let server = TestServer::start(config).await;
    let header_name = HeaderName::from_static("x-forwarded-user");

    let token = raw_get_custom(
        server.addr,
        "/token",
        Some(&server.addr.to_string()),
        &[("X-Forwarded-User", "alice@example.test")],
    )
    .await;
    assert_eq!(token.status, 200);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&token.body).expect("token JSON"),
        serde_json::json!({"token": ""})
    );

    let missing = raw_get_custom(server.addr, "/", Some(&server.addr.to_string()), &[]).await;
    assert_eq!(missing.status, 403);

    for value in ["alice,admin", "alice admin"] {
        let malformed = raw_get_custom(
            server.addr,
            "/",
            Some(&server.addr.to_string()),
            &[("X-Forwarded-User", value)],
        )
        .await;
        assert_eq!(malformed.status, 403);
    }

    let duplicate = raw_get_custom(
        server.addr,
        "/",
        Some(&server.addr.to_string()),
        &[("X-Forwarded-User", "alice"), ("X-Forwarded-User", "admin")],
    )
    .await;
    assert_eq!(duplicate.status, 403);

    let mut socket = connect_ws_headers(
        &format!("ws://{}/ws", server.addr),
        None,
        None,
        &format!("http://{}", server.addr),
        &[(header_name, HeaderValue::from_static("alice@example.test"))],
    )
    .await
    .expect("trusted proxy WebSocket");
    start_session(&mut socket, false, 100, 30).await;
    recv_output_until(&mut socket, "USER:alice@example.test").await;
    server.stop().await;
}

#[tokio::test]
async fn untrusted_and_spoofed_proxy_headers_do_not_authenticate() {
    let mut untrusted_config = test_config(user_probe_command(), false);
    untrusted_config.auth = AuthMode::TrustedProxy(
        TrustedProxyConfig::new(
            HeaderName::from_static("x-forwarded-user"),
            vec!["192.0.2.0/24".parse::<IpNet>().expect("IPv4 CIDR")],
        )
        .expect("untrusted proxy config"),
    );
    let untrusted = TestServer::start(untrusted_config).await;
    let response = raw_get_custom(
        untrusted.addr,
        "/",
        Some(&untrusted.addr.to_string()),
        &[("X-Forwarded-User", "alice")],
    )
    .await;
    assert_eq!(response.status, 403);
    untrusted.stop().await;

    let default_server = TestServer::start(test_config(user_probe_command(), false)).await;
    let spoofed = raw_get_custom(
        default_server.addr,
        "/",
        Some(&default_server.addr.to_string()),
        &[("X-Forwarded-User", "admin")],
    )
    .await;
    assert_eq!(
        spoofed.status, 401,
        "forwarded identities must be ignored in default Basic mode"
    );

    let correct = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws_headers(
        &format!("ws://{}/ws", default_server.addr),
        None,
        Some(&correct),
        &format!("http://{}", default_server.addr),
        &[(
            HeaderName::from_static("x-forwarded-user"),
            HeaderValue::from_static("admin"),
        )],
    )
    .await
    .expect("Basic auth remains authoritative");
    start_session(&mut socket, true, 80, 24).await;
    let output = recv_output_until(&mut socket, "USER:").await;
    let output = String::from_utf8_lossy(&output);
    assert!(!output.contains("USER:admin"));
    default_server.stop().await;
}

#[tokio::test]
async fn authentication_failures_return_bounded_retry_after_responses() {
    let mut config = test_config(round_trip_command(), true);
    config.rate_limit = RateLimitPolicy {
        enabled: true,
        max_failures: 2,
        window: Duration::from_secs(60),
        max_entries: 64,
    };
    let server = TestServer::start(config).await;

    for _ in 0..2 {
        let response = raw_get(server.addr, "/", Some("Basic d3Jvbmc6d3Jvbmc=")).await;
        assert_eq!(response.status, 401);
    }

    let throttled = raw_get(server.addr, "/", Some("Basic d3Jvbmc6d3Jvbmc=")).await;
    assert_eq!(throttled.status, 429);
    assert!(throttled
        .headers
        .to_ascii_lowercase()
        .contains("retry-after: 60"));

    let correct = format!("Basic {TEST_TOKEN}");
    assert_eq!(
        raw_get(server.addr, "/", Some(&correct)).await.status,
        429,
        "throttled clients cannot bypass the window with a new attempt"
    );
    server.stop().await;
}

#[tokio::test]
async fn native_tls_serves_https_and_secure_websocket_pty_sessions() {
    let temp = tempfile::tempdir().expect("TLS temp directory");
    let material = generate_tls_material(temp.path());
    let mut config = test_config(exit_command("TLS_PTY_OK"), false);
    config.base_path = "/secure".to_string();
    config.tls = Some(TlsConfig {
        cert_path: material.cert_path.clone(),
        key_path: material.key_path.clone(),
    });
    let server = TestServer::start(config).await;
    let client_config = tls_client_config(material.cert_der);
    let auth = format!("Basic {TEST_TOKEN}");

    let https = https_get(
        server.addr,
        "/secure/",
        &format!("localhost:{}", server.addr.port()),
        &[("Authorization", &auth)],
        client_config.clone(),
    )
    .await;
    assert_eq!(https.status, 200);
    assert!(String::from_utf8_lossy(&https.body).contains("<!DOCTYPE html>"));

    let mut request = format!("wss://localhost:{}/secure/ws", server.addr.port())
        .into_client_request()
        .expect("secure WebSocket request");
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&auth).expect("authorization header"),
    );
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_str(&format!("https://localhost:{}", server.addr.port()))
            .expect("origin header"),
    );
    request.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static("tty"),
    );
    let (mut socket, response) = tokio::time::timeout(
        Duration::from_secs(15),
        connect_async_tls_with_config(request, None, false, Some(Connector::Rustls(client_config))),
    )
    .await
    .expect("WSS connect timeout")
    .expect("WSS connect");
    assert_eq!(response.status().as_u16(), 101);
    start_session(&mut socket, true, 80, 24).await;
    recv_output_until(&mut socket, "TLS_PTY_OK").await;
    server.stop().await;
}

#[tokio::test]
async fn invalid_tls_material_fails_closed_before_serving() {
    let temp = tempfile::tempdir().expect("TLS temp directory");
    let cert_path = temp.path().join("invalid-cert.pem");
    let key_path = temp.path().join("invalid-key.pem");
    std::fs::write(&cert_path, b"not a certificate").expect("write invalid cert");
    std::fs::write(&key_path, b"not a key").expect("write invalid key");
    let mut config = test_config(exit_command("NEVER_STARTED"), false);
    config.tls = Some(TlsConfig {
        cert_path,
        key_path,
    });

    let error = TestServer::try_start(config)
        .await
        .err()
        .expect("invalid TLS material must fail closed");
    assert!(error.to_string().contains("TLS"));
}

#[tokio::test]
async fn websocket_requires_basic_auth_origin_and_tty_subprotocol() {
    let server = TestServer::start(test_config(round_trip_command(), true)).await;
    let auth = format!("Basic {TEST_TOKEN}");
    let origin = format!("http://{}", server.addr);

    assert!(
        connect_ws(server.addr, "", None, Some(&origin), Some("tty"))
            .await
            .is_err()
    );
    assert!(connect_ws(server.addr, "", Some(&auth), None, Some("tty"))
        .await
        .is_err());
    assert!(connect_ws(
        server.addr,
        "",
        Some(&auth),
        Some("http://evil.invalid"),
        Some("tty")
    )
    .await
    .is_err());
    assert!(
        connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("other"))
            .await
            .is_err()
    );
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("handshake authentication should succeed");
    socket
        .send(Message::Text(
            r#"{"AuthToken":"wrong","columns":80,"rows":24}"#.into(),
        ))
        .await
        .expect("send wrong session token");
    let close = loop {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
            .await
            .expect("auth rejection timeout")
            .expect("socket ended")
            .expect("close frame");
        if let Message::Close(frame) = message {
            break frame.expect("auth close frame");
        }
    };
    assert_eq!(u16::from(close.code), 1008);
    server.stop().await;
}

#[tokio::test]
async fn websocket_round_trip_and_nonzero_exit_code_work() {
    let server = TestServer::start(test_config(round_trip_command(), true)).await;
    let origin = format!("http://{}", server.addr);
    let auth = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("authenticated WebSocket");

    start_session(&mut socket, true, 90, 30).await;
    recv_output_until(&mut socket, "READY").await;
    socket
        .send(Message::binary(vec![
            b'0', b'h', b'e', b'l', b'l', b'o', b'\r',
        ]))
        .await
        .expect("send terminal input");
    recv_output_until(&mut socket, "ECHO:hello").await;

    let close = loop {
        let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .expect("close timeout")
            .expect("socket ended")
            .expect("close message");
        if let Message::Close(frame) = message {
            break frame.expect("close frame");
        }
    };
    assert_eq!(u16::from(close.code), 1011);
    assert!(close.reason.contains("23"));
    server.stop().await;
}

#[tokio::test]
async fn websocket_resize_is_forwarded_to_the_real_terminal() {
    let server = TestServer::start(test_config(resize_command(), true)).await;
    let origin = format!("http://{}", server.addr);
    let auth = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("authenticated WebSocket");

    start_session(&mut socket, true, 80, 24).await;
    recv_output_until(&mut socket, "READY").await;
    let resize = br#"{"columns":100,"rows":40}"#;
    let mut frame = vec![b'1'];
    frame.extend_from_slice(resize);
    socket
        .send(Message::binary(frame))
        .await
        .expect("resize frame");
    socket
        .send(Message::binary(vec![b'0', b'\r']))
        .await
        .expect("release size query");
    let output = recv_output_until(&mut socket, "SIZE:100x40").await;
    assert!(String::from_utf8_lossy(&output).contains("SIZE:100x40"));
    server.stop().await;
}

#[tokio::test]
async fn terminal_session_forwards_cwd_arguments_and_parent_environment() {
    let temp = tempfile::tempdir().expect("temporary probe directory");
    let command = probe_command(temp.path());
    let mut config = test_config(command, false);
    config.cwd = Some(temp.path().to_path_buf());
    let server = TestServer::start(config).await;
    let origin = format!("http://{}", server.addr);
    let auth = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("authenticated WebSocket");

    start_session(&mut socket, true, 160, 40).await;
    let output = recv_output_until(&mut socket, "PROBE_DONE").await;
    let output = String::from_utf8_lossy(&output);
    assert!(output.contains("ARG:value with spaces"));
    assert!(output.contains("ENV:present"));
    let reported_cwd = output
        .split("CWD:")
        .nth(1)
        .and_then(|rest| rest.split(['\r', '\n']).next())
        .expect("reported child cwd");
    assert_eq!(
        normalized_display_path(Path::new(reported_cwd)),
        normalized_display_path(temp.path()),
        "child cwd differs from configured directory: {output:?}"
    );
    server.stop().await;
}

fn normalized_display_path(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let display = canonical.to_string_lossy().into_owned();
    display
        .strip_prefix(r"\\?\")
        .unwrap_or(&display)
        .to_string()
}

#[tokio::test]
async fn read_only_sessions_ignore_terminal_input() {
    let server = TestServer::start(test_config(plain_round_trip_command(), false)).await;
    let origin = format!("http://{}", server.addr);
    let auth = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("authenticated WebSocket");

    start_session(&mut socket, true, 80, 24).await;
    recv_output_until(&mut socket, "READY").await;
    socket
        .send(Message::binary(vec![
            b'0', b's', b'h', b'o', b'u', b'l', b'd', b'\r',
        ]))
        .await
        .expect("read-only input frame");

    let unexpected = tokio::time::timeout(Duration::from_millis(700), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Binary(bytes))) if bytes.first() == Some(&b'0') => {
                    let output = String::from_utf8_lossy(&bytes[1..]);
                    if output.contains("ECHO:") {
                        return output.into_owned();
                    }
                }
                Some(Ok(Message::Close(frame))) => panic!("read-only command exited: {frame:?}"),
                Some(Ok(_)) => {}
                other => panic!("unexpected socket result: {other:?}"),
            }
        }
    })
    .await;
    assert!(unexpected.is_err(), "read-only input reached the PTY");
    server.stop().await;
}

#[tokio::test]
async fn malformed_and_oversized_websocket_messages_are_rejected() {
    for message in [
        Message::binary(Vec::new()),
        Message::binary(vec![b'1', b'{', b'}']),
        Message::Text("not-a-control-frame".into()),
    ] {
        let server = TestServer::start(test_config(round_trip_command(), true)).await;
        let origin = format!("http://{}", server.addr);
        let auth = format!("Basic {TEST_TOKEN}");
        let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
            .await
            .expect("authenticated WebSocket");
        start_session(&mut socket, true, 80, 24).await;
        socket.send(message).await.expect("send invalid frame");
        let close = loop {
            let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
                .await
                .expect("malformed frame timeout")
                .expect("socket ended")
                .expect("close frame");
            if let Message::Close(frame) = message {
                break frame.expect("close reason");
            }
        };
        assert_eq!(u16::from(close.code), 1002);
        server.stop().await;
    }

    let server = TestServer::start(test_config(round_trip_command(), true)).await;
    let origin = format!("http://{}", server.addr);
    let auth = format!("Basic {TEST_TOKEN}");
    let mut socket = connect_ws(server.addr, "", Some(&auth), Some(&origin), Some("tty"))
        .await
        .expect("authenticated WebSocket");
    start_session(&mut socket, true, 80, 24).await;
    let oversized = vec![b'0'; MAX_WS_MESSAGE_BYTES + 1];
    let _ = socket.send(Message::binary(oversized)).await;
    let rejected = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(frame)))
                    if frame
                        .as_ref()
                        .is_some_and(|frame| u16::from(frame.code) == 1009) =>
                {
                    return true;
                }
                Some(Err(_)) | None => return true,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .expect("oversized frame timeout");
    assert!(rejected);
    server.stop().await;
}

#[tokio::test]
async fn built_binary_smoke_test_serves_a_real_shell_process() {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ttyd-rs"));
    command
        .arg("--port")
        .arg("0")
        .arg("--interface")
        .arg("127.0.0.1")
        .arg("--credential")
        .arg("alice:s3cret")
        .arg("--writable")
        .arg("--base-path")
        .arg("/demo")
        .args(exit_command("PROCESS_OK"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn ttyd-rs binary");
    let stdout = child.stdout.take().expect("binary stdout");
    let mut lines = BufReader::new(stdout).lines();
    let ready = tokio::time::timeout(Duration::from_secs(15), lines.next_line())
        .await
        .expect("binary startup timeout")
        .expect("read binary stdout")
        .expect("binary wrote a startup line");
    let port_text = ready
        .split("127.0.0.1:")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .expect("listening URL in startup line");
    let addr: SocketAddr = format!("127.0.0.1:{port_text}")
        .parse()
        .expect("ready address");
    assert!(ready.contains("/demo/"));

    let auth = format!("Basic {TEST_TOKEN}");
    let origin = format!("http://{addr}");
    let mut request = format!("ws://{addr}/demo/ws")
        .into_client_request()
        .expect("WebSocket request");
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&auth).expect("auth header"),
    );
    request.headers_mut().insert(
        header::ORIGIN,
        HeaderValue::from_str(&origin).expect("origin header"),
    );
    request.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static("tty"),
    );
    let (mut socket, response) =
        tokio::time::timeout(Duration::from_secs(15), connect_async(request))
            .await
            .expect("binary WebSocket timeout")
            .expect("binary WebSocket connect");
    assert_eq!(response.status().as_u16(), 101);
    start_session(&mut socket, true, 80, 24).await;
    recv_output_until(&mut socket, "PROCESS_OK").await;

    let close = loop {
        let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .expect("binary close timeout")
            .expect("binary socket ended")
            .expect("binary close frame");
        if let Message::Close(frame) = message {
            break frame.expect("binary close");
        }
    };
    assert_eq!(u16::from(close.code), 1000);
    let _ = child.kill().await;
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
}
