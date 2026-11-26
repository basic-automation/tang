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
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
