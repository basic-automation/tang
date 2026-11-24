//! Call recordings: thin JNI wrappers over `Recordings.java` (via the
//! `LauncherBridge.rec*` delegators). Parsing, grouping, filters and cleanup
//! sets live in `launcher_core::recordings`.
//!
//! Threading: [`list`] is slow (provider queries, plus a metadata probe per
//! SAF file not yet cached) — call it off the GPUI thread. Waveforms decode
//! on Java's own `launcher-recordings` thread; [`waveform`] never blocks.
//! Java reports changes as `BridgeEvent::Recordings(kind)` ([`Event`]).

use std::collections::BTreeMap;

use jni::objects::JValue;
use launcher_core::recordings::{decode, Recording, SEP};

use crate::refs::{call_bridge, jstring, Result};

/// Kinds carried by `BridgeEvent::Recordings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Access changed (folder picked, permission answered) or files changed: re-list.
    List,
    /// Player started / paused / completed / failed.
    Playback,
    /// A waveform finished decoding (or failed): ask again.
    Waveform,
    /// The system trash/delete confirmation was accepted.
    TrashDone,
    /// … or dismissed.
    TrashCancelled,
    /// Watched files changed outside Tang (debounced; only while watching).
    /// Relist without re-probing access.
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
    /// Persisted SAF folder grant ("Grant this folder only").
    pub folder: bool,
    /// READ_MEDIA_AUDIO ("Allow all audio"): needed for trash requests.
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

fn void(name: &'static str, sig: &'static str, args: &[JValue]) {
    let r = call_bridge(name, |env, cls| {
        let n = jni::strings::JNIString::from(name);
        let s = jni::signature::RuntimeMethodSignature::from_str(sig).map_err(|e| e.to_string())?;
        env.call_static_method(cls, &n, s.method_signature(), args).map(|_| ()).map_err(|e| e.to_string())
    });
    if let Err(e) = r {
        log::error!("{name}: {e}");
    }
}

fn boolean(name: &'static str, sig: &'static str, args: &[JValue]) -> bool {
    call_bridge(name, |env, cls| {
        let n = jni::strings::JNIString::from(name);
        let s = jni::signature::RuntimeMethodSignature::from_str(sig).map_err(|e| e.to_string())?;
        env.call_static_method(cls, &n, s.method_signature(), args).and_then(|v| v.z()).map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("{name}: {e}"))
    .unwrap_or(false)
}

pub fn access() -> Access {
    let bits = call_bridge("recAccess", |env, cls| {
        env.call_static_method(cls, jni::jni_str!("recAccess"), jni::jni_sig!("()I"), &[])
            .and_then(|v| v.i())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("recAccess: {e}"))
    .unwrap_or(0);
    Access { folder: bits & 1 != 0, all_audio: bits & 2 != 0, contacts: bits & 4 != 0, call_log: bits & 8 != 0 }
}

/// System folder picker at Recordings/CallRecordings; result → `Event::List`.
pub fn pick_folder() -> bool {
    boolean("recPickFolder", "()Z", &[])
}

/// Observe outside changes (MediaStore audio, the granted folder) while the
/// screen is up; `false` unregisters.
pub fn watch(on: bool) {
    void("recWatch", "(Z)V", &[JValue::Bool(on)])
}

pub fn release_folder() {
    void("recReleaseFolder", "()V", &[])
}

/// Runtime permission request; only from a user toggle. Answer → `Event::List`.
pub fn request_permission(p: Permission) -> bool {
    boolean("recRequestPermission", "(I)Z", &[JValue::Int(p as i32)])
}

/// Every recording visible through the current access, newest first, with
/// notes attached. Slow: off the GPUI thread.
pub fn list(contacts: bool, direction: bool, notes: &BTreeMap<String, String>) -> Result<Vec<Recording>> {
    let flat = call_bridge("recList", |env, cls| {
        let v = env
            .call_static_method(cls, jni::jni_str!("recList"), jni::jni_sig!("(ZZ)Ljava/lang/String;"), &[JValue::Bool(contacts), JValue::Bool(direction)])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(jstring(env, v))
    })?;
    Ok(decode(&flat, notes))
}

pub fn play(uri: &str, pos_ms: u32) -> bool {
    call_bridge("recPlay", |env, cls| {
        let u = env.new_string(uri).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("recPlay"), jni::jni_sig!("(Ljava/lang/String;I)Z"), &[JValue::Object(&u), JValue::Int(pos_ms as i32)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("recPlay: {e}"))
    .unwrap_or(false)
}

pub fn pause() {
    void("recPause", "()V", &[])
}
pub fn resume() {
    void("recResume", "()V", &[])
}
pub fn seek(ms: u32) {
    void("recSeek", "(I)V", &[JValue::Int(ms as i32)])
}
/// 1.0, 1.5 or 2.0.
pub fn speed(s: f32) {
    void("recSpeed", "(F)V", &[JValue::Float(s)])
}
pub fn stop() {
    void("recStop", "()V", &[])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Position {
    pub pos_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    pub completed: bool,
}

/// Poll while a row is playing (e.g. each animation frame or every 100 ms).
pub fn position() -> Position {
    call_bridge("recPosition", |env, cls| {
        let obj = env
            .call_static_method(cls, jni::jni_str!("recPosition"), jni::jni_sig!("()[J"), &[])
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if obj.is_null() {
            return Ok(Position::default());
        }
        let arr = env.cast_local::<jni::objects::JLongArray>(obj).map_err(|e| e.to_string())?;
        let mut b = [0i64; 4];
        arr.get_region(env, 0, &mut b).map_err(|e| e.to_string())?;
        Ok(Position { pos_ms: b[0].max(0) as u64, duration_ms: b[1].max(0) as u64, playing: b[2] != 0, completed: b[3] != 0 })
    })
    .unwrap_or_default()
}

/// `buckets` peaks (0..=255) when cached; `None` starts a background decode
/// (→ `Event::Waveform`). Cached under cacheDir/waveforms by name + size.
pub fn waveform(r: &Recording, buckets: u32) -> Option<Vec<u8>> {
    call_bridge("recWaveform", |env, cls| {
        let u = env.new_string(&r.uri).map_err(|e| e.to_string())?;
        let n = env.new_string(&r.display_name).map_err(|e| e.to_string())?;
        let obj = env
            .call_static_method(
                cls,
                jni::jni_str!("recWaveform"),
                jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;JI)[B"),
                &[JValue::Object(&u), JValue::Object(&n), JValue::Long(r.size as i64), JValue::Int(buckets as i32)],
            )
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        if obj.is_null() {
            return Ok(None);
        }
        let arr = env.cast_local::<jni::objects::JByteArray>(obj).map_err(|e| e.to_string())?;
        let len = arr.len(env).map_err(|e| e.to_string())?;
        let mut b = vec![0i8; len];
        arr.get_region(env, 0, &mut b).map_err(|e| e.to_string())?;
        Ok(Some(b.into_iter().map(|v| v as u8).collect()))
    })
    .map_err(|e| log::error!("recWaveform: {e}"))
    .ok()
    .flatten()
}

fn join(uris: &[&str]) -> String {
    uris.join(&SEP.to_string())
}

/// Share sheet (ACTION_SEND / SEND_MULTIPLE, read grant on the URIs).
pub fn share(uris: &[&str], mime: &str) -> bool {
    string2_bool("recShare", &join(uris), mime)
}

/// "Open in…" chooser (ACTION_VIEW, read grant).
pub fn open(uri: &str, mime: &str) -> bool {
    string2_bool("recOpen", uri, mime)
}

fn string2_bool(name: &'static str, a: &str, b: &str) -> bool {
    call_bridge(name, |env, cls| {
        let ja = env.new_string(a).map_err(|e| e.to_string())?;
        let jb = env.new_string(b).map_err(|e| e.to_string())?;
        let n = jni::strings::JNIString::from(name);
        env.call_static_method(cls, &n, jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Z"), &[JValue::Object(&ja), JValue::Object(&jb)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("{name}: {e}"))
    .unwrap_or(false)
}

/// One system trash request (or, with `permanent`, delete request) for the
/// given MediaStore URIs. Android shows the confirmation; the outcome comes
/// back as `Event::TrashDone` / `Event::TrashCancelled`. Returns false (and
/// asks nothing) if any URI is not MediaStore-backed — those need "Allow all
/// audio" access first. Tang never deletes directly.
pub fn trash(uris: &[&str], permanent: bool) -> bool {
    if uris.is_empty() {
        return false;
    }
    call_bridge("recTrash", |env, cls| {
        let j = env.new_string(join(uris)).map_err(|e| e.to_string())?;
        env.call_static_method(cls, jni::jni_str!("recTrash"), jni::jni_sig!("(Ljava/lang/String;Z)Z"), &[JValue::Object(&j), JValue::Bool(permanent)])
            .and_then(|v| v.z())
            .map_err(|e| e.to_string())
    })
    .map_err(|e| log::error!("recTrash: {e}"))
    .unwrap_or(false)
}

/// GrapheneOS: one of its system packages (app.grapheneos.info / .apps /
/// .setupwizard) is installed with FLAG_SYSTEM.
pub fn is_grapheneos() -> bool {
    boolean("recIsGrapheneOS", "()Z", &[])
}

/// Whether an exported Phone-app recording settings screen was found.
pub fn has_phone_settings() -> bool {
    boolean("recHasPhoneSettings", "()Z", &[])
}

pub fn open_phone_settings() -> bool {
    boolean("recOpenPhoneSettings", "()Z", &[])
}
