//! UI components, following Atomic Design: each level is only built from the
//! levels below it.
//!
//! - [`atoms`]: smallest pieces, such as a key hint
//! - [`molecules`]: a few atoms with a single purpose
//! - [`organisms`]: complete sections of the screen
//! - [`templates`]: where the sections go
//!
//! Pages live in [`super::pages`], the only level which knows about the
//! application state. Components receive just the values they display.

pub mod atoms;
pub mod molecules;
pub mod organisms;
pub mod templates;
