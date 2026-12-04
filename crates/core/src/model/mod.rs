//! Dokumenttyper och korsvalidering för layout.json och config.json.
mod actions;
mod config;
mod layout;
mod mcp;
mod unique;
mod validation;
mod value_checks;

pub use actions::*;
pub use config::*;
pub use layout::*;
pub use mcp::*;
use unique::unique_map;
pub use validation::{parse_config, parse_layout, validate};
pub use value_checks::{valid_deck_command, valid_icon_name, valid_ssh_alias};

#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
mod tests;
