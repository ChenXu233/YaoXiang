//! Layers tests — mirrors src/frontend/core/sema/layers/
//!
//! Tests for the proof pipeline layers.
//! RFC-027 §2: equivalence checking (Layer 0)
//! RFC-027 §7: termination checking
//! RFC-027 §4: predicate checking (Layer 3)

mod borrow_provenance;
mod equivalence;
pub mod is_subtype;
pub mod ownership;
mod predicate;
mod termination;
