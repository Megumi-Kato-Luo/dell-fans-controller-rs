//! `decfan` — a cross-platform Dell server fan controller using native IPMI
//! over LAN (RMCP+).
//!
//! The crate is split into a library (everything except argument parsing and
//! process exit) and a small binary. Keeping the logic in the library allows
//! integration tests to drive the real protocol stack against a mock BMC.

pub mod bmc;
pub mod cli;
pub mod config;
pub mod error;
pub mod i18n;
pub mod ipmi;
pub mod open;
pub mod preset;
pub mod sdr;
pub mod web;
