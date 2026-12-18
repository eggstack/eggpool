//! Typed domain repositories inside the persistence boundary.
//!
//! Domain modules call these operations instead of opening a connection
//! closure or naming a driver type. SQL and row mapping stay here.

pub mod accounts;
pub mod admission;
pub mod identity;
pub mod lifecycle;
pub mod model_policy;
pub mod operator;
pub mod registration;
pub mod reload;
pub mod routing_policy;
pub mod security_events;
pub mod session;
