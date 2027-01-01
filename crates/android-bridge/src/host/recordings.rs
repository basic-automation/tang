//! Host: no call recordings (the page shows its empty / no-access states),
//! or made-up ones with `TANG_REC_SAMPLE=1` (names and numbers are fictional).

use std::collections::BTreeMap;

use tang_core::recordings::{Direction, Recording};

fn sample() -> bool {
    std::env::var("TANG_REC_SAMPLE").is_ok_and(|v| v == "1")
}

/// What the pretend player is at: (position ms, duration ms, playing).
static PLAYER: std::sync::Mutex<(u64, u64, bool)> = std::sync::Mutex::new((0, 0, false));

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
    Access { all_audio: sample(), contacts: sample(), call_log: sample(), ..Default::default() }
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
pub fn list(_contacts: bool, _direction: bool, notes: &BTreeMap<String, String>) -> Result<Vec<Recording>> {
    if !sample() {
        return Ok(vec![]);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let people = [Some("Robin Vale"), None, Some("Sam Okafor"), Some("Robin Vale"), Some("Alex Marsh"), None];
    Ok((0..24usize)
        .map(|i| {
            let (who, secs) = (people[i % people.len()], [16u64, 35, 134, 2014, 91, 1200][i % 6]);
            let display_name = format!("sample-{i}.m4a");
            Recording {
                uri: format!("sample://{i}"),
                number: format!("+1555010{:04}", 100 + i % 6),
                time: now - 7 * 3600 - (i as i64) * 9 * 3600 - if i > 15 { 100 * 86_400 } else { 0 },
                duration_ms: secs * 1000,
                size: secs * 32_000,
                mime: "audio/mp4".into(),
                format: None,
                contact_name: who.map(String::from),
                direction: [Some(Direction::Out), None, Some(Direction::In)][i % 3],
                note: notes.get(&display_name).cloned(),
                display_name,
                trashable: true,
            }
        })
        .collect())
}
pub fn play(_uri: &str, pos_ms: u32) -> bool {
    *PLAYER.lock().unwrap() = (pos_ms as u64 + 5_000, 16_000, true);
    sample()
}
pub fn pause() {
    PLAYER.lock().unwrap().2 = false;
}
pub fn resume() {
    PLAYER.lock().unwrap().2 = true;
}
pub fn seek(ms: u32) {
    PLAYER.lock().unwrap().0 = ms as u64;
}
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
    let (pos_ms, duration_ms, playing) = *PLAYER.lock().unwrap();
    Position { pos_ms, duration_ms, playing, completed: false }
}
pub fn waveform(_r: &Recording, buckets: u32) -> Option<Vec<u8>> {
    sample().then(|| (0..buckets).map(|i| (60 + (i * i * 37 + i * 91) % 190) as u8).collect())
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
