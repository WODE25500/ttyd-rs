use std::fmt;

use anyhow::{bail, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use subtle::ConstantTimeEq;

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
