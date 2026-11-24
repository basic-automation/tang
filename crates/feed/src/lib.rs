//! Feed core: parsing, dedupe keys, SQLite item store, OPML. No network here.
pub mod model;
pub mod opml;
pub mod parse;
pub mod store;

pub use model::{Item, Subscription};
