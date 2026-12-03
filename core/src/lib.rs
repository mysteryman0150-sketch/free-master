//! Free Master core.
//!
//! Manages virtual Android instances ("VMs"), the apps cloned into them,
//! a RAM budget across running instances, and persistence. The thing that
//! actually boots a guest Android is behind the [`manager::GuestEngine`]
//! trait and is NOT implemented here (see README).

pub mod config;
pub mod error;
pub mod ffi;
pub mod json;
pub mod manager;
pub mod optimize;
