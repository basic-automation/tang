//! Launcher brain. No Android, no UI: everything here runs under `cargo test`
//! on the desktop.

pub mod app;
pub mod config;
pub mod search;
pub mod usage;

pub use app::{App, AppId};
pub use config::{Config, State, Workspace};
pub use search::{is_t9_query, search, t9_digit, Hit};
pub use usage::Usage;
