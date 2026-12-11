// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_std]

//! Ember core firmware engine (`no_std`, zero heap allocation, host-testable).

pub mod aux;
pub mod blinky;
pub mod button;
pub mod config;
pub mod persist;
pub mod safety;
pub mod ui;

pub use ui::{EmberEngine, State};
