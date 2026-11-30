//! Widget provider list format shared with `WidgetHost.providers` (desktop-testable).

/// One installable widget provider.
#[derive(Debug, Clone, PartialEq)]
pub struct Provider {
    /// Flattened ComponentName.
    pub provider: String,
    pub label: String,
    pub package: String,
    pub min_w_dp: u32,
    pub min_h_dp: u32,
    pub configurable: bool,
    pub serial: u64,
    /// Resize limits (dp, 0 = unset), target cells (API 31+, 0 = unset)
    /// and `resizeMode`; older bridges omit them.
    pub min_resize_w_dp: u32,
    pub min_resize_h_dp: u32,
    pub max_resize_w_dp: u32,
    pub max_resize_h_dp: u32,
    pub target_cols: u32,
    pub target_rows: u32,
    pub resize_mode: u32,
    /// PackageManager application label for `package` (older bridges omit it).
    pub app_label: String,
}

/// Header for a provider group: the launchable app's label, else the
/// PackageManager application label, else a readable name built from the
/// package id. Never the raw package id.
pub fn group_label(launch_label: Option<&str>, app_label: &str, package: &str) -> String {
    let ok = |s: &str| !s.trim().is_empty() && s.trim() != package;
    if let Some(l) = launch_label.filter(|l| ok(l)) {
        return l.trim().to_string();
    }
    if ok(app_label) {
        return app_label.trim().to_string();
    }
    readable_package(package)
}

/// "com.android.systemui" -> "Systemui"; "com.google.android.apps.photos" -> "Photos".
fn readable_package(package: &str) -> String {
    const NOISE: &[&str] = &["com", "org", "net", "dev", "io", "android", "google", "apps", "app"];
    let seg = package
        .rsplit('.')
        .find(|s| !s.is_empty() && !NOISE.contains(&s.to_ascii_lowercase().as_str()))
        .or_else(|| package.rsplit('.').find(|s| !s.is_empty()))
        .unwrap_or("App");
    let words: Vec<String> = seg
        .split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        })
        .collect();
    if words.is_empty() { "App".to_string() } else { words.join(" ") }
}

fn n(f: &[&str], i: usize) -> u32 {
    f.get(i).and_then(|x| x.trim().parse().ok()).unwrap_or(0)
}

/// Parse `WidgetHost.providers` output (tab-separated lines).
pub fn parse_providers(s: &str) -> Vec<Provider> {
    s.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 7).then(|| Provider {
                provider: f[0].to_string(),
                label: f[1].to_string(),
                package: f[2].to_string(),
                min_w_dp: f[3].parse().unwrap_or(0),
                min_h_dp: f[4].parse().unwrap_or(0),
                configurable: f[5] == "1",
                serial: f[6].parse().unwrap_or(0),
                min_resize_w_dp: n(&f, 7),
                min_resize_h_dp: n(&f, 8),
                max_resize_w_dp: n(&f, 9),
                max_resize_h_dp: n(&f, 10),
                target_cols: n(&f, 11),
                target_rows: n(&f, 12),
                resize_mode: n(&f, 13),
                app_label: f.get(14).map(|x| x.trim().to_string()).unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_label_prefers_launch_then_app_label_then_readable() {
        assert_eq!(group_label(Some("Clock"), "Clock app", "com.x.clock"), "Clock");
        assert_eq!(group_label(None, "System UI", "com.android.systemui"), "System UI");
        assert_eq!(group_label(None, "com.android.multiuser", "com.android.multiuser"), "Multiuser");
        assert_eq!(group_label(Some(""), "", "com.android.systemui"), "Systemui");
        assert_eq!(group_label(None, "", "com.google.android.apps.photos"), "Photos");
        assert_eq!(group_label(None, "", "org.foo.my_notes"), "My Notes");
    }

    #[test]
    fn parses_app_label_column() {
        let s = "a/.B\tB\tcom.a\t1\t1\t0\t0\t0\t0\t0\t0\t0\t0\t0\tSystem UI\n";
        assert_eq!(parse_providers(s)[0].app_label, "System UI");
    }

    #[test]
    fn parses_provider_lines() {
        let p = parse_providers("com.a/.W\tClock\tcom.a\t110\t40\t1\t0\nbad line\n");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].label, "Clock");
        assert!(p[0].configurable);
        assert_eq!((p[0].min_w_dp, p[0].min_h_dp), (110, 40));
    }

    #[test]
    fn parses_resize_limits_when_present() {
        let p = parse_providers("com.a/.W\tClock\tcom.a\t110\t40\t0\t0\t40\t40\t300\t0\t3\t2\t3\n");
        assert_eq!((p[0].min_resize_w_dp, p[0].max_resize_w_dp, p[0].target_cols, p[0].target_rows, p[0].resize_mode), (40, 300, 3, 2, 3));
        let old = parse_providers("com.a/.W\tClock\tcom.a\t110\t40\t0\t0\n");
        assert_eq!((old[0].min_resize_w_dp, old[0].resize_mode), (0, 0));
    }
}
