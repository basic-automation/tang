//! Launcher brain. No Android, no UI: everything here runs under `cargo test`
//! on the desktop.

pub mod a11y;
pub mod calendar;
pub mod clock;
pub mod app;
pub mod config;
pub mod drawer;
pub mod lowdown;
pub mod lowdown_script;
pub mod lowdown_summary;
pub mod guard;
pub mod icon_pack;
pub mod motion;
pub mod layout;
pub mod look;
pub mod shell;
pub mod soak;
pub mod menu;
pub mod profiles;
pub mod recordings;
pub mod search;
pub mod settings;
pub mod tang_settings;
pub mod backup;
pub mod contacts;
pub mod web_suggest;
pub mod usage;
pub mod workspace;
pub mod command;
pub mod pager;
pub mod radial;
pub mod reorder;
pub mod text_edit;
pub mod notif_model;
pub mod weather;
pub mod widget_geom;

pub use app::{package_tokens, App, AppId, Grant, Keyword, NeedsPlay, Perm, Role, Source};
pub use config::{unique_tmp as config_tmp, Config, DisplayGamut, KeyboardMode, PaletteConfig, PaletteMode, PaletteVibrance, SearchConfig, State, Workspace, FALLBACK_THEME, WALLPAPER_THEME};
pub use search::{is_t9_query, search, t9_digit, Hit};
pub use profiles::{ActionHit, ProfileAction, ProfileFacts};
pub use settings::{catalog as settings_catalog, search_all, search_all_with, AnyHit, SettingEntry, SettingHit};
pub use usage::Usage;
pub use layout::{Item, Layout};
pub use shell::Shell;
