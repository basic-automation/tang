//! Launcher brain. No Android, no UI: everything here runs under `cargo test`
//! on the desktop.

pub mod app;
pub mod config;
pub mod search;
pub mod usage;

pub use app::{package_tokens, App, AppId, Keyword, Role, Source};
pub use config::{unique_tmp as config_tmp, Config, SearchConfig, State, Workspace};
pub use search::{is_t9_query, search, t9_digit, Hit};
pub use usage::Usage;
