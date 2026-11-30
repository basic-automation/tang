//! Minimal stderr logger (`RUST_LOG=debug|info|warn`, default info).

struct L(log::LevelFilter);

impl log::Log for L {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.0 && !m.target().starts_with("naga") && !m.target().starts_with("wgpu")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("{:5} {}: {}", r.level(), r.target(), r.args());
            // App logs are assertable too: `expect_log = "reader face Dyslexic"`.
            if r.level() <= log::Level::Info && r.target().starts_with("tang_desktop::ui") {
                launcher_android_bridge::host::LOG.lock().unwrap().push(format!("log: {}", r.args()));
            }
        }
    }
    fn flush(&self) {}
}

pub fn init() {
    let lvl = std::env::var("RUST_LOG").ok().and_then(|v| v.parse().ok()).unwrap_or(log::LevelFilter::Info);
    let _ = log::set_boxed_logger(Box::new(L(lvl)));
    log::set_max_level(lvl);
}
