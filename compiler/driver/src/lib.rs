//! NavaScript compiler driver.
//!
//! This module contains the command-line interface and the orchestration of
//! the compiler pipeline. Front-end and back-end code live in their own
//! modules.

pub mod build;
pub mod cli;
pub mod modules;
