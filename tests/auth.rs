use axum::http::HeaderName;
use ipnet::IpNet;
use ttyd_rs::auth::{normalize_base_path, Credential, TrustedProxyConfig};

#[test]
fn credential_accepts_valid_basic_tokens_but_not_wrong_ones() {
    let credential = Credential::parse("alice:s3cret").expect("valid credential");
    let token = credential.token();

    assert_eq!(token, "YWxpY2U6czNjcmV0");
    assert!(credential.authenticates(&format!("Basic {token}")));
    assert!(credential.authenticates(&format!("basic {token}")));
    assert!(!credential.authenticates("Basic YWxpY2U6d3Jvbmc="));
    assert!(!credential.authenticates("Digest abc"));
    assert!(!credential.authenticates("Basic"));
}

#[test]
fn credential_rejects_empty_usernames_and_oversized_values() {
    assert!(Credential::parse(":secret").is_err());
    assert!(Credential::parse("alice").is_err());
    assert!(Credential::parse(&format!("alice:{}", "x".repeat(1024))).is_err());
}

#[test]
fn base_path_normalization_matches_upstream_route_layout() {
    assert_eq!(normalize_base_path("").expect("empty path"), "");
    assert_eq!(normalize_base_path("/").expect("root path"), "");
    assert_eq!(
        normalize_base_path("/mounted/here/").expect("valid base path"),
        "/mounted/here"
    );
}

#[test]
fn trusted_proxy_configuration_rejects_missing_proxies_and_transport_headers() {
    let proxy: IpNet = "127.0.0.1/32".parse().expect("IPv4 CIDR");
    assert!(TrustedProxyConfig::new(HeaderName::from_static("x-auth-user"), Vec::new()).is_err());
    for reserved in [
        "authorization",
        "host",
        "origin",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-forwarded-proto",
    ] {
        assert!(
            TrustedProxyConfig::new(HeaderName::from_static(reserved), vec![proxy]).is_err(),
            "reserved proxy identity header must be rejected: {reserved}"
        );
    }
    let oversized = HeaderName::from_bytes(&[b'a'; 65]).expect("valid long header name");
    assert!(TrustedProxyConfig::new(oversized, vec![proxy]).is_err());
    assert!(TrustedProxyConfig::new(HeaderName::from_static("x-auth-user"), vec![proxy]).is_ok());
}
