//! Pure domain rules. No I/O, no database, no web framework.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod analytics;
pub mod audit;
pub mod case;
pub mod deflect;
pub mod email;
pub mod extract;
pub mod form;
pub mod packs;
pub mod rules;
pub mod semantic;
pub mod sla;
pub mod workflow;
