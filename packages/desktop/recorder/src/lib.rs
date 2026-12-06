//! The Alloy recorder sidecar.
//!
//! The capture pipeline runs on Windows and Linux. Shared wire types, filename
//! sanitizers, protocol constants, and settings helpers live in `alloy-protocol`.

pub use alloy_protocol::{names, protocol, settings, types};

#[cfg(any(windows, target_os = "linux"))]
mod agent;

#[cfg(any(windows, target_os = "linux"))]
pub use agent::run;
