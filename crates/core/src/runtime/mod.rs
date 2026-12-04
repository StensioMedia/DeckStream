//! Händelsestyrd logik. Alla tidpunkter är monotona millisekunder från samma klocka.
mod agents;
mod navigation;
mod permissions;
mod presses;
mod restart;
mod view;

pub use agents::*;
pub use navigation::*;
pub use permissions::{Completion, PermissionRequest, decision_response};
pub use presses::*;
pub use restart::RestartBudget;
pub use view::*;

#[cfg(test)]
mod agent_tests;
#[cfg(test)]
mod press_tests;
#[cfg(test)]
mod priority_tests;
#[cfg(test)]
mod view_tests;
