//! Host: the accessibility tree is captured (not sent anywhere) so scripted
//! runs can target elements by label (`tap = "Command bar, Do that thang"`) and assert on
//! what is on screen. On only with `TANG_A11Y=1` (the runner sets it for
//! `--script`), like a TalkBack/uiautomator attach on the phone.

use std::sync::Mutex;

/// Last encoded tree (`tang_core::a11y::encode`): id, l, t, r, b (px), role, flags, text.
pub static TREE: Mutex<String> = Mutex::new(String::new());

pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TANG_A11Y").is_ok_and(|v| v == "1"))
}

pub fn update(encoded: &str) {
    *TREE.lock().unwrap() = encoded.to_string();
}

/// One visible node: rect in dp (l, t, r, b) and its text.
#[derive(Debug, Clone)]
pub struct Node {
    pub rect: [f32; 4],
    pub text: String,
    /// `tang_core::a11y::flag` bits.
    pub flags: u16,
}

/// All nodes, paint order (topmost last).
pub fn nodes() -> Vec<Node> {
    let d = crate::host::density();
    TREE.lock()
        .unwrap()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(8, '\t').collect();
            (f.len() == 8).then(|| Node {
                rect: [1, 2, 3, 4].map(|i| f[i].parse::<f32>().unwrap_or(0.0) / d),
                text: f[7].to_string(),
                flags: f[6].parse().unwrap_or(0),
            })
        })
        .collect()
}

/// Topmost node whose text contains `needle` (case-insensitive).
pub fn find(needle: &str) -> Option<Node> {
    let n = needle.to_lowercase();
    nodes().into_iter().rev().find(|x| x.text.to_lowercase().contains(&n))
}
