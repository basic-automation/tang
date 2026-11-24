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
}
