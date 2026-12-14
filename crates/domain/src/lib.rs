//! best-domain — clean-room domain model for the StockFlow ERP.
//!
//! Entity names are derived from the legacy app's embedded data dictionary.
//! Unlike the legacy schema, this
//! model is normalized: one stock-movement ledger, one auth system, no
//! `*SUPPR` tombstone tables (documents carry a void state + audit log).

pub mod audit;
pub mod catalog;
pub mod finance;
pub mod fiscal;
pub mod payment;
pub mod sales;
pub mod security;
pub mod stock;
pub mod tiers;

pub use audit::*;
pub use catalog::*;
pub use finance::*;
pub use fiscal::*;
pub use payment::*;
pub use sales::*;
pub use security::*;
pub use stock::*;
pub use tiers::*;
