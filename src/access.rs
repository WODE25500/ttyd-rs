use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use axum::http::header;
use axum::http::uri::{Authority, Uri};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Version};

#[derive(Debug, Clone, PartialEq, Eq)]
enum NormalizedHost {
    Ip(IpAddr),
    Dns(String),
}

impl fmt::Display for NormalizedHost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ip(address) => address.fmt(formatter),
            Self::Dns(name) => formatter.write_str(name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedHost {
    identity: NormalizedHost,
    port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedIdentity {
    pub user: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HostPolicy {
    listen_ip: IpAddr,
    allowed_hosts: Vec<NormalizedHost>,
}

impl HostPolicy {
    pub fn new(listen_ip: IpAddr, allowed_hosts: Vec<String>) -> Result<Self, HostPolicyError> {
        let allowed_hosts = allowed_hosts
            .into_iter()
            .map(|host| normalize_allowed_host(&host))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|host| normalize_host_identity(&host))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            listen_ip,
            allowed_hosts,
        })
    }

    pub fn validate_host(&self, headers: &HeaderMap) -> Result<ValidatedHost, HostPolicyError> {
        let raw = single_header(headers, &header::HOST)?;
        let validated = parse_authority(raw)?;
        if !self.is_allowed(&validated.identity) {
            return Err(HostPolicyError::HostNotAllowed);
        }
        Ok(validated)
    }

    pub fn validate_request(
        &self,
        headers: &HeaderMap,
        uri: &Uri,
        version: Version,
    ) -> Result<ValidatedHost, HostPolicyError> {
        if version != Version::HTTP_2 {
            return self.validate_host(headers);
        }
        let authority = uri.authority();
        if headers.contains_key(header::HOST) {
            let host = self.validate_host(headers)?;
            let authority = authority.ok_or(HostPolicyError::MissingHost)?;
            if host != parse_authority(authority.as_str())? {
                return Err(HostPolicyError::InvalidHost);
            }
            return Ok(host);
        }
        let authority = authority.ok_or(HostPolicyError::MissingHost)?;
        let validated = parse_authority(authority.as_str())?;
        if !self.is_allowed(&validated.identity) {
            return Err(HostPolicyError::HostNotAllowed);
        }
        Ok(validated)
    }

    pub fn validate_origin(
        &self,
        headers: &HeaderMap,
        host: &ValidatedHost,
    ) -> Result<(), HostPolicyError> {
        let raw = single_header(headers, &header::ORIGIN)?;
        validate_uri_text(raw)?;
        let uri = Uri::from_str(raw).map_err(|_| HostPolicyError::InvalidOrigin)?;
        let scheme = uri.scheme_str().ok_or(HostPolicyError::InvalidOrigin)?;
        let default_port = match scheme {
            "http" => 80,
            "https" => 443,
            _ => return Err(HostPolicyError::InvalidOrigin),
        };
        if uri.path_and_query().is_some_and(|path| {
            let value = path.as_str();
            !value.is_empty() && value != "/"
        }) {
            return Err(HostPolicyError::InvalidOrigin);
        }

        let authority = uri.authority().ok_or(HostPolicyError::InvalidOrigin)?;
        if authority.as_str().contains('@') {
            return Err(HostPolicyError::InvalidOrigin);
        }
        let origin_host = normalize_host_identity(authority.host())?;
        let origin_port = authority.port_u16().unwrap_or(default_port);
        let host_port = host.port.unwrap_or(default_port);
        if origin_host != host.identity || origin_port != host_port {
            return Err(HostPolicyError::OriginMismatch);
        }
        Ok(())
    }

    fn is_allowed(&self, host: &NormalizedHost) -> bool {
        if self.allowed_hosts.contains(host) {
            return true;
        }
        match host {
            NormalizedHost::Ip(address) if self.listen_ip.is_loopback() => address.is_loopback(),
            NormalizedHost::Ip(address) if self.listen_ip.is_unspecified() => true,
            NormalizedHost::Ip(address) => *address == self.listen_ip,
            NormalizedHost::Dns(name) => self.listen_ip.is_loopback() && name == "localhost",
        }
    }
}

pub fn normalize_allowed_host(raw: &str) -> Result<String, HostPolicyError> {
    let normalized = normalize_host_identity(raw)?;
    Ok(normalized.to_string())
}

pub fn validate_proxy_identity(
    headers: &HeaderMap,
    header_name: &HeaderName,
) -> Result<String, ProxyIdentityError> {
    let raw = single_header(headers, header_name).map_err(|_| ProxyIdentityError::Missing)?;
    if raw.is_empty() || raw.len() > 128 {
        return Err(ProxyIdentityError::Invalid);
    }
    if !raw
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'@' | b'-'))
    {
        return Err(ProxyIdentityError::Invalid);
    }
    Ok(raw.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPolicyError {
    MissingHost,
    DuplicateHeader,
    InvalidHost,
    HostNotAllowed,
    InvalidOrigin,
    OriginMismatch,
}

impl fmt::Display for HostPolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::MissingHost => "Host header is missing",
            Self::DuplicateHeader => "a security-sensitive header was repeated",
            Self::InvalidHost => "Host header is invalid",
            Self::HostNotAllowed => "Host header is not allowed",
            Self::InvalidOrigin => "Origin header is invalid",
            Self::OriginMismatch => "Origin does not match Host",
        })
    }
}

impl std::error::Error for HostPolicyError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyIdentityError {
    Missing,
    Invalid,
}

impl fmt::Display for ProxyIdentityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Missing => "trusted proxy identity header is missing or repeated",
            Self::Invalid => "trusted proxy identity header is malformed",
        })
    }
}

impl std::error::Error for ProxyIdentityError {}

fn single_header<'a>(
    headers: &'a HeaderMap,
    name: &HeaderName,
) -> Result<&'a str, HostPolicyError> {
    let mut values = headers.get_all(name).iter();
    let value = values.next().ok_or(HostPolicyError::MissingHost)?;
    if values.next().is_some() {
        return Err(HostPolicyError::DuplicateHeader);
    }
    value.to_str().map_err(|_| HostPolicyError::InvalidHost)
}

fn parse_authority(raw: &str) -> Result<ValidatedHost, HostPolicyError> {
    validate_uri_text(raw)?;
    let authority = Authority::from_str(raw).map_err(|_| HostPolicyError::InvalidHost)?;
    if authority.as_str().contains('@') {
        return Err(HostPolicyError::InvalidHost);
    }
    let identity =
        normalize_host_identity(authority.host()).map_err(|_| HostPolicyError::InvalidHost)?;
    let port = authority.port_u16();
    if authority.as_str().contains(':') && port.is_none() && !authority.host().starts_with('[') {
        return Err(HostPolicyError::InvalidHost);
    }
    Ok(ValidatedHost { identity, port })
}

fn validate_uri_text(raw: &str) -> Result<(), HostPolicyError> {
    if raw.is_empty()
        || raw != raw.trim()
        || raw.contains(',')
        || raw.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(HostPolicyError::InvalidOrigin);
    }
    Ok(())
}

fn normalize_host_identity(raw: &str) -> Result<NormalizedHost, HostPolicyError> {
    if raw.is_empty() || raw.len() > 253 || raw != raw.trim() {
        return Err(HostPolicyError::InvalidHost);
    }
    let unbracketed = raw
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(raw);
    if let Ok(address) = IpAddr::from_str(unbracketed) {
        return Ok(NormalizedHost::Ip(address.to_canonical()));
    }
    if raw.contains(':')
        || raw.contains('/')
        || raw.contains('*')
        || raw.contains(',')
        || raw.contains('@')
    {
        return Err(HostPolicyError::InvalidHost);
    }

    let normalized = raw.to_ascii_lowercase();
    if normalized.ends_with('.') {
        return Err(HostPolicyError::InvalidHost);
    }
    for label in normalized.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(HostPolicyError::InvalidHost);
        }
    }
    Ok(NormalizedHost::Dns(normalized))
}

pub fn single_header_value<'a>(
    headers: &'a HeaderMap,
    name: &HeaderName,
) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
}
