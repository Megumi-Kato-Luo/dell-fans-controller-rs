//! Error types shared by the CLI, IPMI stack and web server.

use std::io;

/// Top-level error type for `decfan`.
#[derive(Debug, thiserror::Error)]
pub enum DecfanError {
    #[error("{0}")]
    Config(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Ipmi(String),
    #[error("IPMI command 0x{command:02x} failed with completion code 0x{code:02x} ({name})")]
    Completion {
        command: u8,
        code: u8,
        name: &'static str,
    },
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("timed out waiting for a response from the BMC")]
    Timeout,
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

impl DecfanError {
    /// Short machine-friendly error kind used by the web API.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Config(_) => "config",
            Self::InvalidInput(_) => "invalid_input",
            Self::Auth(_) => "auth",
            Self::Timeout => "timeout",
            Self::Completion { .. } => "completion",
            Self::Ipmi(_) | Self::Protocol(_) | Self::Io(_) => "ipmi",
            Self::Json(_) => "internal",
        }
    }
}

/// Convenience result alias.
pub type Result<T> = std::result::Result<T, DecfanError>;

/// Human-readable name for an IPMI completion code.
#[must_use]
pub fn completion_code_name(code: u8) -> &'static str {
    match code {
        0x00 => "OK",
        0xc0 => "Node busy",
        0xc1 => "Invalid command",
        0xc2 => "Invalid command on given LUN",
        0xc3 => "Timeout while processing command",
        0xc4 => "Out of space",
        0xc5 => "Reservation cancelled or invalid",
        0xc6 => "Request data truncated",
        0xc7 => "Request data length invalid",
        0xc8 => "Request data field length limit exceeded",
        0xc9 => "Parameter out of range",
        0xca => "Cannot return number of requested data bytes",
        0xcb => "Requested sensor, data, or record not present",
        0xcc => "Invalid data field in request",
        0xcd => "Command illegal for specified sensor or record type",
        0xce => "Command response could not be provided",
        0xcf => "Cannot execute duplicated request",
        0xd0 => "Command response could not be provided (SDR)",
        0xd1 => "Command response could not be provided (SDR update)",
        0xd2 => "Command response could not be provided (device)",
        0xd3 => "Command response could not be provided (firmware)",
        0xd4 => "Insufficient privilege level",
        0xd5 => "Command not supported in present state",
        0xd6 => "Cannot execute command, sub-function disabled or unavailable",
        0xff => "Unspecified error",
        _ => "Unknown error",
    }
}
