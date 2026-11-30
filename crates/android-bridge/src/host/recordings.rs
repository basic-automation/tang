//! Host: no call recordings (the page shows its empty / no-access states).

use std::collections::BTreeMap;

use launcher_core::recordings::Recording;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    List,
    Playback,
    Waveform,
    TrashDone,
    TrashCancelled,
    Changed,
}

impl Event {
    pub fn from_code(k: i32) -> Option<Self> {
        Some(match k {
            0 => Self::List,
            1 => Self::Playback,
            2 => Self::Waveform,
            3 => Self::TrashDone,
            4 => Self::TrashCancelled,
            5 => Self::Changed,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Access {
    pub folder: bool,
    pub all_audio: bool,
    pub contacts: bool,
    pub call_log: bool,
}

impl Access {
    pub fn any(self) -> bool {
        self.folder || self.all_audio
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    AllAudio = 0,
    Contacts = 1,
    CallLog = 2,
}

pub fn access() -> Access {
    Access::default()
}
pub fn pick_folder() -> bool {
    crate::host::record("recordings pick folder");
    false
}
pub fn watch(_on: bool) {}
pub fn release_folder() {}
pub fn request_permission(_p: Permission) -> bool {
    false
}
pub fn list(_contacts: bool, _direction: bool, _notes: &BTreeMap<String, String>) -> Result<Vec<Recording>> {
    Ok(vec![])
}
pub fn play(_uri: &str, _pos_ms: u32) -> bool {
    false
}
pub fn pause() {}
pub fn resume() {}
pub fn seek(_ms: u32) {}
pub fn speed(_s: f32) {}
pub fn stop() {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub pos_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    pub completed: bool,
}

pub fn position() -> Position {
    Position::default()
}
pub fn waveform(_r: &Recording, _buckets: u32) -> Option<Vec<u8>> {
    None
}
pub fn share(_uris: &[&str], _mime: &str) -> bool {
    false
}
pub fn open(_uri: &str, _mime: &str) -> bool {
    false
}
pub fn trash(_uris: &[&str], _permanent: bool) -> bool {
    false
}
pub fn is_grapheneos() -> bool {
    true
}
pub fn has_phone_settings() -> bool {
    false
}
pub fn open_phone_settings() -> bool {
    false
}
