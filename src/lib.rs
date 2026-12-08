//! Durable logging core and desktop workflow services, independent of Slint.
pub mod core;

pub mod application;

/// Offline ARRL/RAC lookup shared by entry validation and readback.
pub mod sections;

pub mod contest;

/// Versioned activity definitions and isolated Lua evaluation.
pub mod activity;

/// Offline POTA reference catalog, independent of rules and contact history.
pub mod parks;
