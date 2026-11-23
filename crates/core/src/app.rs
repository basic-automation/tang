use serde::{Deserialize, Serialize};

/// Stable identity of a launchable activity: `package/activity`.
/// Survives relabels and is what config/usage refer to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AppId(pub String);

impl AppId {
    pub fn new(package: &str, activity: &str) -> Self {
        Self(format!("{package}/{activity}"))
    }
    pub fn package(&self) -> &str {
        self.0.split_once('/').map_or(&self.0, |(p, _)| p)
    }
}

impl From<&str> for AppId {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

/// One entry in the app list, as reported by the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub id: AppId,
    pub label: String,
}

impl App {
    pub fn new(id: impl Into<AppId>, label: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into() }
    }
}
