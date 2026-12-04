//! Minimal, privacy-safe application settings, layout indicators, selection conversion, and non-sensitive logging.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![forbid(unsafe_code)]

pub mod config;
pub mod constants;
pub mod indicator;
pub mod logsetup;
pub mod pycompat;
pub mod selection_commands;
pub mod selection_text;
