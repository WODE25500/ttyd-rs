use std::fmt;

use anyhow::{bail, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ipnet::IpNet;
use subtle::ConstantTimeEq;

use axum::http::HeaderName;

const MAX_CREDENTIAL_BYTES: usize = 512;
const MAX_BASE_PATH_BYTES: usize = 128;

/// A validated `USER:PASSWORD` credential kept only as its Basic token.
///
/// The original plaintext argument is not retained, and `Debug` is redacted so
/// configuration types cannot accidentally disclose it in diagnostics.
#[derive(Clone)]
pub struct Credential {
    token: String,
}

impl Credential {
    pub fn parse(value: &str) -> Result<Self> {
        if value.len() > MAX_CREDENTIAL_BYTES {
            bail!("credential exceeds the supported length");
        }
        let Some((username, _password)) = value.split_once(':') else {
            bail!("credential must use USER:PASSWORD format");
        };
        if username.is_empty() {
            bail!("credential username must not be empty");
        }
        if username.chars().any(char::is_control) || value.chars().any(char::is_control) {
            bail!("credential must not contain control characters");
        }

        Ok(Self {
            token: STANDARD.encode(value.as_bytes()),
        })
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn authenticates(&self, authorization: &str) -> bool {
        basic_token(authorization).is_some_and(|token| self.token_matches(token))
    }

    pub fn token_matches(&self, candidate: &str) -> bool {
        constant_time_eq(candidate.as_bytes(), self.token.as_bytes())
    }
}

#[derive(Clone)]
pub struct TrustedProxyConfig {
    header_name: HeaderName,
    trusted_proxies: Vec<IpNet>,
}

impl TrustedProxyConfig {
    pub fn new(header_name: HeaderName, trusted_proxies: Vec<IpNet>) -> Result<Self> {
        if trusted_proxies.is_empty() {
            bail!("trusted proxy authentication requires at least one proxy CIDR");
        }
        if header_name.as_str().len() > 64 {
            bail!("proxy identity header name exceeds 64 bytes");
        }
        if is_reserved_proxy_identity_header(&header_name) {
            bail!("proxy identity header name is reserved for transport or proxy routing");
        }
        Ok(Self {
            header_name,
            trusted_proxies,
        })
    }

    pub fn header_name(&self) -> &HeaderName {
        &self.header_name
    }

    pub fn trusted_proxies(&self) -> &[IpNet] {
        &self.trusted_proxies
    }
}

impl fmt::Debug for TrustedProxyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TrustedProxyConfig")
            .field("header_name", &self.header_name)
            .field("trusted_proxies", &self.trusted_proxies)
            .finish()
    }
}

fn is_reserved_proxy_identity_header(header: &HeaderName) -> bool {
    matches!(
        header.as_str(),
        "authorization"
            | "connection"
            | "content-length"
            | "cookie"
            | "forwarded"
            | "host"
            | "origin"
            | "set-cookie"
            | "transfer-encoding"
            | "upgrade"
            | "x-forwarded-for"
            | "x-forwarded-host"
            | "x-forwarded-proto"
            | "x-real-ip"
    )
}

#[derive(Clone)]
pub enum AuthMode {
    None,
    Basic(Credential),
    TrustedProxy(TrustedProxyConfig),
}

impl AuthMode {
    pub fn is_configured(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn basic_credential(&self) -> Option<&Credential> {
        match self {
            Self::Basic(credential) => Some(credential),
            Self::None | Self::TrustedProxy(_) => None,
        }
    }
}

impl fmt::Debug for AuthMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("None"),
            Self::Basic(credential) => formatter.debug_tuple("Basic").field(credential).finish(),
            Self::TrustedProxy(config) => {
                formatter.debug_tuple("TrustedProxy").field(config).finish()
            }
        }
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credential([redacted])")
    }
}

fn basic_token(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("Basic") {
        return None;
    }
    if token.is_empty() || token.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    Some(token)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let iterations = left.len().max(right.len());
    let mut equal = (left.len() as u64).ct_eq(&(right.len() as u64));
    for index in 0..iterations {
        let left_byte = left.get(index).copied().unwrap_or_default();
        let right_byte = right.get(index).copied().unwrap_or_default();
        equal &= left_byte.ct_eq(&right_byte);
    }
    bool::from(equal)
}

pub fn normalize_base_path(raw: &str) -> Result<String> {
    if raw.len() > MAX_BASE_PATH_BYTES {
        bail!("base path exceeds 128 bytes");
    }

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if !trimmed.starts_with('/') {
        bail!("base path must start with '/'");
    }

    for segment in trimmed[1..].split('/') {
        if segment.is_empty() || matches!(segment, "." | "..") {
            bail!("base path contains an invalid segment");
        }
        if !segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'~'))
        {
            bail!("base path contains unsupported characters");
        }
    }

    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::constant_time_eq;

    #[test]
    fn constant_time_comparison_handles_lengths_and_content() {
        assert!(constant_time_eq(b"same", b"same"));
        assert!(!constant_time_eq(b"same", b"different"));
        assert!(!constant_time_eq(b"prefix", b"prefix-longer"));
        assert!(constant_time_eq(b"", b""));
    }
}
