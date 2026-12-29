use std::net::{IpAddr, Ipv4Addr};

use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, Uri, Version};
use ttyd_rs::access::{validate_proxy_identity, HostPolicy};

fn headers(entries: &[(HeaderName, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in entries {
        headers.append(
            name.clone(),
            HeaderValue::from_str(value).expect("header value"),
        );
    }
    headers
}

#[test]
fn loopback_policy_accepts_loopback_names_and_rejects_dns_rebinding_hosts() {
    let policy =
        HostPolicy::new(IpAddr::V4(Ipv4Addr::LOCALHOST), Vec::new()).expect("loopback host policy");

    for host in ["127.0.0.1:7681", "localhost:7681", "[::1]:7681"] {
        let host_headers = headers(&[(header::HOST, host)]);
        policy
            .validate_host(&host_headers)
            .unwrap_or_else(|error| panic!("host {host} should be allowed: {error}"));
    }

    let rebound = headers(&[(header::HOST, "attacker.example:7681")]);
    assert!(policy.validate_host(&rebound).is_err());
}

#[test]
fn explicit_and_unspecified_interfaces_allow_direct_ip_hosts_without_opening_dns_names() {
    let explicit = HostPolicy::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)), Vec::new())
        .expect("explicit interface policy");
    assert!(explicit
        .validate_host(&headers(&[(header::HOST, "192.0.2.10:7681")]))
        .is_ok());
    assert!(explicit
        .validate_host(&headers(&[(header::HOST, "192.0.2.11:7681")]))
        .is_err());
    assert!(explicit
        .validate_host(&headers(&[(header::HOST, "terminal.example")]))
        .is_err());

    let unspecified = HostPolicy::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), Vec::new())
        .expect("unspecified interface policy");
    assert!(unspecified
        .validate_host(&headers(&[(header::HOST, "203.0.113.5:7681")]))
        .is_ok());
    assert!(unspecified
        .validate_host(&headers(&[(header::HOST, "terminal.example")]))
        .is_err());
}

#[test]
fn explicit_host_policy_keeps_reverse_proxy_preserved_host_deployments_working() {
    let policy = HostPolicy::new(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        vec!["terminal.example.test".to_string()],
    )
    .expect("reverse proxy host policy");
    let host_headers = headers(&[(header::HOST, "terminal.example.test")]);
    let validated = policy
        .validate_host(&host_headers)
        .expect("explicit public host");

    let origin_headers = headers(&[
        (header::HOST, "terminal.example.test"),
        (header::ORIGIN, "https://terminal.example.test"),
    ]);
    policy
        .validate_origin(&origin_headers, &validated)
        .expect("proxy TLS can terminate in front of plaintext backend");

    let https_host = headers(&[(header::HOST, "terminal.example.test:8443")]);
    let validated = policy
        .validate_host(&https_host)
        .expect("explicit public host with non-default port");
    let origin_headers = headers(&[
        (header::HOST, "terminal.example.test:8443"),
        (header::ORIGIN, "https://terminal.example.test:8443"),
    ]);
    policy
        .validate_origin(&origin_headers, &validated)
        .expect("matching non-default ports");
}

#[test]
fn hostile_ambiguous_and_mismatched_origins_are_rejected() {
    let policy =
        HostPolicy::new(IpAddr::V4(Ipv4Addr::LOCALHOST), Vec::new()).expect("loopback policy");
    let host_headers = headers(&[(header::HOST, "127.0.0.1:7681")]);
    let validated = policy.validate_host(&host_headers).expect("valid host");

    for origin in [
        Some("null"),
        Some("http://evil.example"),
        Some("http://127.0.0.1:7681/path"),
        Some("http://127.0.0.1:7681, http://evil.example"),
        None,
    ] {
        let mut origin_headers = host_headers.clone();
        if let Some(origin) = origin {
            origin_headers.insert(
                header::ORIGIN,
                HeaderValue::from_str(origin).expect("origin"),
            );
        }
        assert!(
            policy.validate_origin(&origin_headers, &validated).is_err(),
            "origin should be rejected: {origin:?}"
        );
    }

    let duplicate_origin = headers(&[
        (header::HOST, "127.0.0.1:7681"),
        (header::ORIGIN, "http://127.0.0.1:7681"),
        (header::ORIGIN, "http://127.0.0.1:7681"),
    ]);
    assert!(policy
        .validate_origin(&duplicate_origin, &validated)
        .is_err());
}

#[test]
fn canonical_ipv6_host_and_origin_representations_match() {
    let policy = HostPolicy::new(
        IpAddr::V6("::1".parse().expect("IPv6 loopback")),
        Vec::new(),
    )
    .expect("IPv6 loopback policy");
    let host_headers = headers(&[(header::HOST, "[0:0:0:0:0:0:0:1]:7681")]);
    let validated = policy.validate_host(&host_headers).expect("IPv6 host");
    let origin_headers = headers(&[
        (header::HOST, "[0:0:0:0:0:0:0:1]:7681"),
        (header::ORIGIN, "http://[::1]:7681"),
    ]);
    policy
        .validate_origin(&origin_headers, &validated)
        .expect("equivalent IPv6 spellings");
}

#[test]
fn http2_authority_is_supported_when_host_header_is_absent() {
    let policy =
        HostPolicy::new(IpAddr::V4(Ipv4Addr::LOCALHOST), Vec::new()).expect("loopback policy");
    let uri: Uri = "https://localhost:7681/ws".parse().expect("absolute URI");
    policy
        .validate_request(&HeaderMap::new(), &uri, Version::HTTP_2)
        .expect("HTTP/2 :authority");
    let mismatched = headers(&[(header::HOST, "localhost:9999")]);
    assert!(policy
        .validate_request(&mismatched, &uri, Version::HTTP_2)
        .is_err());
    assert!(policy
        .validate_request(&HeaderMap::new(), &uri, Version::HTTP_11)
        .is_err());
}

#[test]
fn proxy_identity_requires_one_strict_single_value_header() {
    let name = HeaderName::from_static("x-forwarded-user");
    assert_eq!(
        validate_proxy_identity(&headers(&[(name.clone(), "Alice_123@example.test")]), &name)
            .expect("valid identity"),
        "Alice_123@example.test"
    );

    for entries in [
        vec![],
        vec![(name.clone(), "alice,admin")],
        vec![(name.clone(), "alice admin")],
        vec![(name.clone(), "alice\tadmin")],
        vec![(name.clone(), "alice/admin")],
        vec![(name.clone(), "alice"), (name.clone(), "admin")],
        vec![(name.clone(), "")],
    ] {
        assert!(
            validate_proxy_identity(&headers(&entries), &name).is_err(),
            "identity must be rejected: {entries:?}"
        );
    }

    let oversized = "a".repeat(129);
    assert!(validate_proxy_identity(&headers(&[(name.clone(), &oversized)]), &name).is_err());
}
