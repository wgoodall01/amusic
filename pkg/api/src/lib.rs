//! amusic server: a composition-first music library.
//!
//! - [`config`]: the `config.toml` in the app directory.
//! - [`ctx`]: [`Context`](ctx::Context), threaded through everything; it is also a derepo
//!   executor, so `save(&thing, &ctx)` works.
//! - [`db`]: opening the catalog, creating the schema.
//! - [`auth`]: API keys, passwords, JWTs.
//! - [`model`]: one struct per table and the derived queries.
//! - [`services`]: operations over several models: the search language.
//! - [`api`]: the HTTP API under `/api`, with its OpenAPI document.

pub mod api;
pub mod auth;
pub mod config;
pub mod ctx;
pub mod db;
pub mod model;
pub mod services;

pub use config::Config;
pub use ctx::{Access, Context};
