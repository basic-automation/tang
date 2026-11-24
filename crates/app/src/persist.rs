//! Files in the app's private dirs: config.toml (user), state.toml (usage),
//! apps.cache (last listing), themes/ (user themes).

use std::path::PathBuf;
use std::time::SystemTime;

use launcher_core::{Config, Layout, State};

pub struct Paths {
    pub config: PathBuf,
    pub state: PathBuf,
    pub layout: PathBuf,
    pub guard: PathBuf,
    pub soak: PathBuf,
    pub apps_cache: PathBuf,
    pub themes: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    pub fn new() -> Self {
        let files = launcher_android_bridge::actions::files_dir();
        let cache = launcher_android_bridge::actions::cache_dir();
        Self {
            config: files.join("config.toml"),
            state: files.join("state.toml"),
            layout: files.join("layout.toml"),
            guard: files.join("guard.toml"),
            soak: files.join("soak.toml"),
            apps_cache: cache.join("apps.cache"),
            themes: files.join("themes"),
            cache,
        }
    }
}

pub fn mtime(p: &std::path::Path) -> SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Load config.toml, writing the commented default on first run. A broken
/// file is reported and the defaults are used (the file is left alone).
pub fn load_config(paths: &Paths) -> Config {
    if !paths.config.exists() {
        let _ = std::fs::create_dir_all(&paths.themes);
        if let Err(e) = std::fs::write(&paths.config, DEFAULT_CONFIG) {
            log::error!("write default config: {e}");
        }
    }
    match Config::load(&paths.config) {
        Ok(c) => c,
        Err(e) => {
            log::error!("config.toml: {e} — using defaults");
            Config::default()
        }
    }
}

/// layout.toml, migrated from config pins on first run (and written so the
/// migration happens once). A broken file falls back to the migration in
/// memory and is left alone.
pub fn load_layout(paths: &Paths, cfg: &Config) -> Layout {
    let first = !paths.layout.exists();
    match Layout::load(&paths.layout, cfg) {
        Ok(l) => {
            if l.read_only {
                log::warn!("layout.toml: schema {} is newer than this Tang; read-only", l.schema);
            }
            if first {
                if let Err(e) = l.save(&paths.layout) {
                    log::error!("layout.toml: {e}");
                }
            }
            l
        }
        Err(e) => {
            log::error!("layout.toml: {e} — using pins from config.toml");
            let mut l = Layout::migrate(cfg);
            l.read_only = true;
            l
        }
    }
}

pub fn load_state(paths: &Paths) -> State {
    State::load(&paths.state).unwrap_or_else(|e| {
        log::error!("state.toml: {e}");
        State::default()
    })
}

/// Written to `<filesDir>/config.toml` on first run. Edit with
/// `adb shell run-as dev.physics515.launcher` (or push a file); it is
/// re-read whenever the launcher comes back to the foreground.
pub const DEFAULT_CONFIG: &str = r#"# Launcher config. Re-read when the launcher resumes.
# Themes: builtin names (tokyo-night, catppuccin, catppuccin-latte, everforest,
# gruvbox, kanagawa, nord, rose-pine) or an Omarchy colors.toml placed in
# files/themes/<name>/colors.toml or files/themes/<name>.toml.
# "wallpaper" generates a theme from the system (Monet) wallpaper colours and
# follows wallpaper and dark-mode changes; it is also written to
# files/themes/wallpaper/colors.toml so you can copy it.
theme = "wallpaper"
palette_mode = "wallpaper"  # "wallpaper" (dark wallpaper → dark theme), "system" (follow dark mode), "dark" or "light"
display_gamut = "auto"   # "auto" (Display-P3 on wide-gamut screens), "srgb" or "p3"; read at startup

[palette]             # wallpaper theme generation
vibrance = "auto"     # "auto" (from the wallpaper's colourfulness) or 0.0 (greyish) .. 1.0 (gamut edge)
hue_shift = 0         # degrees (0..20) the red/green/blue/... colours lean toward the wallpaper hue

[search]
t9 = true             # all-digit queries (2-9) match as phone keypad input
show_reason = true    # "Firefox · browser" when a keyword matched, not the label
shortcut_reason = true # also show a matched app-shortcut label as the reason
                       # (labels that look like emails/phone numbers are never indexed)
max_results = 12
hidden = []           # package or package/activity, never shown
settings = true       # also list system-settings screens (Wi-Fi, USB-C port, ...)
settings_weight = 0.85 # rank below an equally good app match; 0 hides them

# How much each metadata source counts; a label match is 1.0, 0 disables it.
# Keywords shared by more than this fraction of apps (e.g. "text") only
# match when typed in full, at half weight. 1.0 disables.
# generic_fraction = 0.3

[search.weights]
# alias = 0.95          # [search.aliases] below
# activity_label = 0.9  # app label when an activity has its own label
# shortcut = 0.8        # app shortcuts ("New incognito tab", "Compose")
# tag = 0.8             # [search.tags] below
# role = 0.7            # what it is: browser, camera, email… (intent filters)
# package = 0.6         # package name parts: org.mozilla.firefox -> mozilla
# url_host = 0.6        # web links it opens: youtube.com -> youtube
# category = 0.5        # manifest category: game, audio, social…
# profile = 0.5         # work / private
# requires = 0.6        # needs Play services: play services, google, gms; push, fcm
# access = 0.6          # permission state: offline, no network, no sensors
# installer = 0.4       # fdroid, accrescent, aurora, play store, sideloaded
# mime_type = 0.35      # files it opens/receives: pdf, image, video…
# description = 0.3     # manifest description text (word-prefix)
# permission = 0.0      # camera, microphone, location… (noisy; opt in)

# Replace the words a role contributes (browser, email, calendar, contacts,
# gallery, maps, messaging, music, calculator, files, weather, market,
# fitness, phone, camera, video, game, news, social, productivity, notes,
# clock, podcasts, reader, wallet, vpn, keyboard, launcher).
[search.min_chars]  # query length before a source is consulted (defaults shown)
# alias = 2
# tag = 2
# role = 2
# shortcut = 2
# activity_label = 2
# package = 3
# url_host = 3
# category = 3
# profile = 3
# requires = 3
# access = 3
# installer = 3
# mime_type = 3
# description = 3
# permission = 3

[search.roles]
# browser = ["browser", "web", "internet", "www"]

# Extra names, by package or package/activity.
[search.aliases]
# "org.mozilla.firefox" = ["ff"]

[search.tags]
# "org.thoughtcrime.securesms" = ["family"]
"#;

/// Serialises background saves of one file: writers run one at a time and an
/// older snapshot never overwrites a newer one that already landed.
#[derive(Clone, Default)]
pub struct Writer(std::sync::Arc<WriterInner>);

#[derive(Default)]
pub struct WriterInner {
    next: std::sync::atomic::AtomicU64,
    /// Generation of the last snapshot written (or skipped as superseded).
    written: std::sync::Mutex<u64>,
}

impl Writer {
    /// Take a generation for a snapshot made *now* (call on the UI thread).
    pub fn ticket(&self) -> u64 {
        self.0.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
    }

    /// Run `write` for snapshot `gen` unless a newer one was already written.
    pub fn write<E: std::fmt::Display>(&self, gen: u64, what: &str, write: impl FnOnce() -> Result<(), E>) {
        let mut done = self.0.written.lock().unwrap_or_else(|e| e.into_inner());
        if *done >= gen {
            return;
        }
        if let Err(e) = write() {
            log::error!("{what}: {e}");
        }
        *done = gen;
    }
}
