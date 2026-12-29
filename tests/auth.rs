use ttyd_rs::auth::{normalize_base_path, Credential};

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
