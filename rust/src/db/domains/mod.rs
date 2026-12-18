//! Typed domain repositories inside the persistence boundary.
//!
//! Domain modules call these operations instead of opening a connection
//! closure or naming a driver type. SQL and row mapping stay here.

pub mod identity;
pub mod registration;
pub mod session;
