//! Host: the app list from `files/../apps.txt` in the dev data dir, else a
//! built-in fixture. `apps.txt`: one app per line, `label \t package \t class`
//! (`#` comments; optional 4th field = flags).

use crate::raw::{FLAG_SYSTEM, FLAG_WORK};
use crate::{RawApp, RawMeta};

pub type Result<T> = std::result::Result<T, String>;

const FIXTURE: &[(&str, &str, u32)] = &[
    ("Phone", "com.android.dialer", FLAG_SYSTEM),
    ("Messages", "com.android.messaging", FLAG_SYSTEM),
    ("Camera", "app.grapheneos.camera", FLAG_SYSTEM),
    ("Vanadium", "app.vanadium.browser", FLAG_SYSTEM),
    ("Contacts", "com.android.contacts", FLAG_SYSTEM),
    ("Settings", "com.android.settings", FLAG_SYSTEM),
    ("Clock", "com.android.deskclock", FLAG_SYSTEM),
    ("Calculator", "com.android.calculator2", FLAG_SYSTEM),
    ("Files", "com.android.documentsui", FLAG_SYSTEM),
    ("Gallery", "app.grapheneos.gallery", FLAG_SYSTEM),
    ("Signal", "org.thoughtcrime.securesms", 0),
    ("Molly", "im.molly.app", 0),
    ("Element", "im.vector.app", 0),
    ("K-9 Mail", "com.fsck.k9", 0),
    ("Firefox", "org.mozilla.firefox", 0),
    ("Organic Maps", "app.organicmaps", 0),
    ("Aurora Store", "com.aurora.store", 0),
    ("F-Droid", "org.fdroid.fdroid", 0),
    ("Termux", "com.termux", 0),
    ("AntennaPod", "de.danoeh.antennapod", 0),
    ("NewPipe", "org.schabi.newpipe", 0),
    ("Bitwarden", "com.x8bit.bitwarden", 0),
    ("Aegis", "com.beemdevelopment.aegis", 0),
    ("Auditor", "app.attestation.auditor", FLAG_SYSTEM),
    ("Weather", "org.breezyweather", 0),
    ("Notes", "org.fossify.notes", 0),
    ("Music", "org.fossify.musicplayer", 0),
    ("Calendar", "org.fossify.calendar", 0),
    ("Slack", "com.Slack", FLAG_WORK),
    ("Docs", "com.google.android.apps.docs", FLAG_WORK),
];

pub fn list_apps() -> Result<Vec<RawApp>> {
    let my = crate::actions::my_serial();
    let mk = |label: &str, pkg: &str, cls: &str, flags: u32| RawApp {
        serial: if flags & FLAG_WORK != 0 { 10 } else { my },
        primary: flags & FLAG_WORK == 0,
        pkg: pkg.into(),
        cls: if cls.is_empty() { format!("{pkg}.MainActivity") } else { cls.into() },
        label: label.into(),
        app_label: label.into(),
        flags,
        updated_ms: 1,
    };
    let file = crate::host::data_dir().join("apps.txt");
    let mut apps: Vec<RawApp> = if let Ok(s) = std::fs::read_to_string(&file) {
        s
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                (f.len() >= 2).then(|| mk(f[0], f[1], f.get(2).copied().unwrap_or(""), f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0)))
            })
            .collect()
    } else {
        FIXTURE.iter().map(|&(l, p, f)| mk(l, p, "", f)).collect()
    };
    // A phone `files/` copy pins apps this list lacks: add them so the grid,
    // dock and folders show up (label from the package name).
    for (pkg, cls) in referenced_apps() {
        if !apps.iter().any(|a| a.pkg == pkg && a.cls == cls) {
            let label = pkg.rsplit('.').next().unwrap_or(&pkg);
            let label = label[..1].to_uppercase() + &label[1..];
            apps.push(mk(&label, &pkg, &cls, 0));
        }
    }
    Ok(apps)
}

/// `"pkg/cls"` app ids quoted in layout.toml / state.toml.
fn referenced_apps() -> Vec<(String, String)> {
    let files = crate::actions::files_dir();
    let mut out: Vec<(String, String)> = vec![];
    for f in ["layout.toml", "state.toml"] {
        let Ok(s) = std::fs::read_to_string(files.join(f)) else { continue };
        for q in s.split('"').skip(1).step_by(2) {
            let id = q.split('@').next().unwrap_or(q);
            let Some((pkg, cls)) = id.split_once('/') else { continue };
            let ok = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "._$".contains(c));
            if ok(pkg) && ok(cls) && pkg.contains('.') && !out.iter().any(|(p, c)| p == pkg && c == cls) {
                out.push((pkg.to_string(), cls.to_string()));
            }
        }
    }
    out
}

pub fn metadata() -> Result<Vec<RawMeta>> {
    let m = |pkg: &str, source: &str, word: &str| RawMeta { serial: None, pkg: pkg.into(), source: source.into(), word: word.into() };
    Ok(vec![
        m("app.vanadium.browser", "role", "browser"),
        m("org.mozilla.firefox", "role", "browser"),
        m("org.thoughtcrime.securesms", "role", "messaging"),
        m("com.android.messaging", "role", "messaging"),
        m("com.android.dialer", "role", "phone"),
        m("app.grapheneos.camera", "role", "camera"),
        m("com.fsck.k9", "role", "email"),
    ])
}
