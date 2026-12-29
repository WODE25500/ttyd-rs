use std::fmt;

use portable_pty::PtySize;
use serde::Deserialize;

use crate::auth::Credential;

pub const MAX_WS_MESSAGE_BYTES: usize = 64 * 1024;
pub const MAX_INPUT_BYTES: usize = 32 * 1024;
const MAX_RESIZE_BYTES: usize = 1024;
const MAX_TERMINAL_COLUMNS: u16 = 1000;
const MAX_TERMINAL_ROWS: u16 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalDimensions {
    pub columns: u16,
    pub rows: u16,
}

impl TerminalDimensions {
    pub fn new(columns: u16, rows: u16) -> Result<Self, ProtocolError> {
        if !(1..=MAX_TERMINAL_COLUMNS).contains(&columns)
            || !(1..=MAX_TERMINAL_ROWS).contains(&rows)
        {
            return Err(ProtocolError::Malformed);
        }
        Ok(Self { columns, rows })
    }

    pub fn as_pty_size(self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.columns,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSession {
    pub dimensions: TerminalDimensions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Input(Vec<u8>),
    Resize(TerminalDimensions),
    Pause,
    Resume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    Unauthorized,
    Malformed,
    TooLarge,
}

impl ProtocolError {
    pub fn close_code(self) -> u16 {
        match self {
            Self::Unauthorized => 1008,
            Self::Malformed => 1002,
            Self::TooLarge => 1009,
        }
    }
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Unauthorized => "authentication failed",
            Self::Malformed => "malformed protocol message",
            Self::TooLarge => "protocol message is too large",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for ProtocolError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartMessage {
    #[serde(rename = "AuthToken")]
    auth_token: Option<String>,
    columns: Option<u16>,
    rows: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResizeMessage {
    columns: u16,
    rows: u16,
}

pub fn parse_start_message(
    bytes: &[u8],
    credential: Option<&Credential>,
) -> Result<StartSession, ProtocolError> {
    if bytes.is_empty() || bytes.len() > MAX_WS_MESSAGE_BYTES {
        return Err(ProtocolError::Malformed);
    }

    let message: StartMessage =
        serde_json::from_slice(bytes).map_err(|_| ProtocolError::Malformed)?;

    if let Some(credential) = credential {
        let token = message
            .auth_token
            .as_deref()
            .ok_or(ProtocolError::Unauthorized)?;
        if !credential.token_matches(token) {
            return Err(ProtocolError::Unauthorized);
        }
    }

    let dimensions =
        TerminalDimensions::new(message.columns.unwrap_or(80), message.rows.unwrap_or(24))?;

    Ok(StartSession { dimensions })
}

pub fn parse_client_message(bytes: &[u8]) -> Result<ClientMessage, ProtocolError> {
    let (&command, payload) = bytes.split_first().ok_or(ProtocolError::Malformed)?;

    match command {
        b'0' => {
            if payload.len() > MAX_INPUT_BYTES {
                Err(ProtocolError::TooLarge)
            } else {
                Ok(ClientMessage::Input(payload.to_vec()))
            }
        }
        b'1' => {
            if payload.len() > MAX_RESIZE_BYTES {
                return Err(ProtocolError::TooLarge);
            }
            let resize: ResizeMessage =
                serde_json::from_slice(payload).map_err(|_| ProtocolError::Malformed)?;
            Ok(ClientMessage::Resize(TerminalDimensions::new(
                resize.columns,
                resize.rows,
            )?))
        }
        b'2' if payload.is_empty() => Ok(ClientMessage::Pause),
        b'3' if payload.is_empty() => Ok(ClientMessage::Resume),
        _ => Err(ProtocolError::Malformed),
    }
}

pub fn encode_frame(command: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 1);
    frame.push(command);
    frame.extend_from_slice(payload);
    frame
}

pub fn terminal_title_frame() -> Vec<u8> {
    encode_frame(b'1', b"ttyd-rs")
}

pub fn preferences_frame() -> Vec<u8> {
    encode_frame(b'2', b"{}")
}

#[cfg(test)]
mod tests {
    use super::{
        parse_client_message, parse_start_message, ClientMessage, ProtocolError,
        TerminalDimensions, MAX_INPUT_BYTES,
    };
    use crate::auth::Credential;

    #[test]
    fn accepts_upstream_start_and_control_frames() {
        let credential = Credential::parse("alice:s3cret").expect("credential");
        let start = parse_start_message(
            br#"{"AuthToken":"YWxpY2U6czNjcmV0","columns":120,"rows":40}"#,
            Some(&credential),
        )
        .expect("valid start");
        assert_eq!(
            start.dimensions,
            TerminalDimensions {
                columns: 120,
                rows: 40
            }
        );

        assert_eq!(
            parse_client_message(b"0hello"),
            Ok(ClientMessage::Input(b"hello".to_vec()))
        );
        assert_eq!(
            parse_client_message(br#"1{"columns":100,"rows":30}"#),
            Ok(ClientMessage::Resize(TerminalDimensions {
                columns: 100,
                rows: 30
            }))
        );
        assert_eq!(parse_client_message(b"2"), Ok(ClientMessage::Pause));
        assert_eq!(parse_client_message(b"3"), Ok(ClientMessage::Resume));
    }

    #[test]
    fn rejects_missing_auth_malformed_json_and_oversized_input() {
        let credential = Credential::parse("alice:s3cret").expect("credential");
        assert_eq!(
            parse_start_message(br#"{"columns":80,"rows":24}"#, Some(&credential)),
            Err(ProtocolError::Unauthorized)
        );
        assert_eq!(
            parse_client_message(br#"1{"columns":0,"rows":24}"#),
            Err(ProtocolError::Malformed)
        );
        let oversized = vec![b'x'; MAX_INPUT_BYTES + 1];
        let mut frame = vec![b'0'];
        frame.extend_from_slice(&oversized);
        assert_eq!(parse_client_message(&frame), Err(ProtocolError::TooLarge));
    }
}
