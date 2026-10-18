//! Structure and name checks share the dedicated type pass.
//!
//! `typecheck` is that pass. `check` and `run` then run the move checker in
//! [`crate::ownership`] before the interpreter. `check_program` returns type
//! diagnostics only.

pub use crate::types::{check_program, typecheck, TypeCheck};
