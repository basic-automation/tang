//! Feed core: parsing, dedupe keys, SQLite item store, OPML. No network here.
pub mod model;
pub mod opml;
pub mod discover;
pub mod engine;
pub mod fetch;
pub mod gnews;
pub mod flog;
pub mod thumbs;
pub mod parse;
pub mod prefs;
pub mod preview;
pub mod lists;
pub mod rank;
pub mod reader;
pub mod rules;
pub mod script;
pub mod signals;
pub mod smart;
pub mod lowdown_smart;
pub mod summary;
pub mod speak;
pub mod mathspeak;
pub mod numspeak;
pub mod voice;
pub mod g2p;
#[cfg(feature = "ort")]
pub mod smart_ort;
#[cfg(feature = "ort")]
pub mod voice_ort;
pub mod tags;
pub mod store;

pub use model::{Item, Subscription};
