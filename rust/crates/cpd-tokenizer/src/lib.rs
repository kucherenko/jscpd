//! Cuts source code into the tokens that jscpd compares.
//!
//! [`tokenizer`] is the way in. It hands a source to the tokenizer of its
//! format:
//!
//! - [`javascript`] reads JavaScript, TypeScript, JSX and TSX with oxc,
//! - [`embedded`] reads files that hold several languages: [`markdown`],
//!   components of Vue, Svelte and Astro ([`sfc`]) and [`razor`],
//! - [`generic`] reads all the others.
//!
//! [`formats`] says which format a file has.

pub mod embedded;
pub mod formats;
pub mod generic;
pub mod javascript;
pub mod line_index;
mod markers;
pub mod tokenizer;

pub use embedded::{markdown, razor, sfc};
pub use javascript::ts_strip;
