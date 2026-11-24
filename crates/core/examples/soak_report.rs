//! `cargo run -p launcher-core --example soak_report -- soak.toml`
//! Judges the daily-driver soak gates from a pulled soak.toml (see
//! scripts/soak-report.sh) with the same rules the app records against.

use launcher_core::soak::{Gate, Soak, FOLDERS_PER_DAY, SOAK_DAYS};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "soak.toml".into());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let soak: Soak = toml::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    println!("{:<12} {:>6} {:>9} {:>11} {:>8} {:>8}  folders", "day", "starts", "fallback", "not-default", "checks", "launch");
    for (d, x) in &soak.days {
        println!(
            "{:<12} {:>6} {:>9} {:>11} {:>8} {:>8}  {} {}",
            d,
            x.starts,
            x.fallbacks,
            x.not_default,
            x.home_checks,
            x.launches,
            x.folders.len(),
            x.folders.iter().cloned().collect::<Vec<_>>().join(",")
        );
    }
    let show = |name: &str, g: Gate| {
        println!("\n{name}: {} — best streak {}/{SOAK_DAYS} days", if g.passed { "PASS" } else { "not yet" }, g.streak);
        for (d, why) in g.breaks.iter().rev().take(5).rev() {
            println!("  break {d}: {why}");
        }
    };
    show("Daily driver (default home every check, 0 fallbacks)", soak.daily_driver());
    show(&format!("Folders (≥ {FOLDERS_PER_DAY} distinct folders used per day)"), soak.folders());
}
