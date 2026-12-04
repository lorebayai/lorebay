//! The Lorebay server.

pub use config::Config;
pub use lorebay_auth::hash_password;
pub use server::run;

mod config;
mod domain;
mod fallback;
mod pages;
mod server;
mod worker;
