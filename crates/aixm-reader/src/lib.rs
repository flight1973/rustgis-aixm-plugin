//! The AIXM reader the RustGIS AIXM plugins share: AIXM 5.1, 5.1.1 and 5.2 messages (and the
//! FAA's NASR subscriber files of AIXM 5.1) read into a layer per feature kind, each feature as it
//! is on an effective date ([`aixm::read`]), and those layers as a plugin tool returns them
//! ([`output::tool_output`]).
//!
//! It has no plugin interface of its own, so it builds for `wasm32-unknown-unknown` (the
//! WebAssembly plugin, `aixm-web`) and natively (the process plugin, `aixm-desktop`) alike.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod aixm;
mod crs;
mod fasthash;
mod geo;
pub mod model;
pub mod output;
mod time;
mod xml;
