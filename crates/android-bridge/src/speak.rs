//! Read this thang (docs/design/read-aloud.md): Rust → `ReadAloud.java`.
//! Rust builds the sentence list (`tang_feed::speak`) and hands all of it over; Java speaks it
//! with the phone's offline TextToSpeech inside a mediaPlayback foreground service, so it keeps
//! going with the screen off and answers the lock screen / headset itself. Rust polls
//! [`poll`] (only while reading) to mirror the chunk index for the highlight.

/// Engine report from [`poll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    /// 0 idle, 1 playing, 2 paused, 3 done, 4 error (no offline voice / engine failed).
    pub state: i32,
    pub index: usize,
    /// Word being spoken, byte range into chunk `index`'s text (system engine, API 26+).
    pub word: Option<(usize, usize)>,
}

pub const IDLE: i32 = 0;
pub const PLAYING: i32 = 1;
pub const PAUSED: i32 = 2;
pub const DONE: i32 = 3;
pub const ERROR: i32 = 4;

/// Chunk separator on the wire (ASCII record separator; never in cleaned text).
pub const SEP: char = '\u{1e}';

pub fn parse_status(s: &str) -> Status {
    let f: Vec<i64> = s.split('\t').map(|x| x.trim().parse().unwrap_or(-1)).collect();
    let g = |i: usize| f.get(i).copied().unwrap_or(-1);
    Status {
        state: g(0).clamp(0, 4) as i32,
        index: g(1).max(0) as usize,
        word: (g(2) >= 0 && g(3) > g(2)).then(|| (g(2) as usize, g(3) as usize)),
    }
}

/// One installed offline voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    /// "United Kingdom · rjs".
    pub label: String,
    /// Display language ("English"); "" from builds that didn't send it.
    pub lang: String,
}

/// "id \t label [\t language \t localeTag]" lines (device language first).
pub fn parse_voices(s: &str) -> Vec<Voice> {
    s.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (id, label) = (f.next()?, f.next()?);
            Some(Voice { id: id.into(), label: label.into(), lang: f.next().unwrap_or("").into() })
        })
        .collect()
}

#[cfg(target_os = "android")]
pub use jni_calls::*;

#[cfg(target_os = "android")]
mod jni_calls {
    use super::*;
    use crate::refs::call_bridge;
    use jni::objects::JValue;

    /// Start reading `chunks` from `from`. `voice` "" = default offline voice.
    pub fn start(chunks: &[String], from: usize, rate: f32, voice: &str, title: &str, artist: &str) -> bool {
        let joined = chunks.join(&SEP.to_string());
        call_bridge("speakStart", |env, cls| {
            let t = env.new_string(&joined).map_err(|e| e.to_string())?;
            let v = env.new_string(voice).map_err(|e| e.to_string())?;
            let ti = env.new_string(title).map_err(|e| e.to_string())?;
            let a = env.new_string(artist).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("speakStart"), jni::jni_sig!("(Ljava/lang/String;IFLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z"),
                &[JValue::Object(&t), JValue::Int(from as i32), JValue::Float(rate), JValue::Object(&v), JValue::Object(&ti), JValue::Object(&a)])
                .and_then(|v| v.z()).map_err(|e| e.to_string())
        }).unwrap_or_else(|e| { log::error!("speakStart: {e}"); false })
    }
    pub fn pause() {
        let _ = call_bridge("speakPause", |env, cls| env.call_static_method(cls, jni::jni_str!("speakPause"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string()))
            .map_err(|e| log::error!("speakPause: {e}"));
    }
    pub fn resume() {
        let _ = call_bridge("speakResume", |env, cls| env.call_static_method(cls, jni::jni_str!("speakResume"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string()))
            .map_err(|e| log::error!("speakResume: {e}"));
    }
    pub fn stop() {
        let _ = call_bridge("speakStop", |env, cls| env.call_static_method(cls, jni::jni_str!("speakStop"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string()))
            .map_err(|e| log::error!("speakStop: {e}"));
    }
    pub fn poll() -> Status {
        call_bridge("speakPoll", |env, cls| {
            let v = env.call_static_method(cls, jni::jni_str!("speakPoll"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(crate::refs::jstring(env, v))
        }).map(|s| parse_status(&s)).unwrap_or_default()
    }
    /// "Hear it": one short line in voice `id` (pauses any reading).
    pub fn sample(id: &str, text: &str) {
        let _ = call_bridge("speakSample", |env, cls| {
            let (i, t) = (env.new_string(id).map_err(|e| e.to_string())?, env.new_string(text).map_err(|e| e.to_string())?);
            env.call_static_method(cls, jni::jni_str!("speakSample"), jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[jni::objects::JValue::Object(&i), jni::objects::JValue::Object(&t)]).map(|_| ()).map_err(|e| e.to_string())
        });
    }
    /// Stop a "Hear it" sample.
    pub fn sample_stop() {
        let _ = call_bridge("speakSampleStop", |env, cls| env.call_static_method(cls, jni::jni_str!("speakSampleStop"), jni::jni_sig!("()V"), &[]).map(|_| ()).map_err(|e| e.to_string()));
    }
    /// Installed offline voices, any language (network voices are never offered: on-device rule).
    pub fn voices() -> Vec<Voice> {
        call_bridge("speakVoices", |env, cls| {
            let v = env.call_static_method(cls, jni::jni_str!("speakVoices"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(crate::refs::jstring(env, v))
        }).map(|s| parse_voices(&s)).unwrap_or_default()
    }
}

/// Desktop stand-in: no audio; walks the chunks on a clock (2.5 s per chunk at 1x) so the
/// reader highlight, mini player and resume can be exercised in the desktop preview.
#[cfg(not(target_os = "android"))]
mod desktop {
    use super::*;
    use std::sync::Mutex;
    use std::time::Instant;
    struct Fake { len: usize, base: usize, since: Option<Instant>, rate: f32 }
    static FAKE: Mutex<Option<Fake>> = Mutex::new(None);
    fn at(f: &Fake) -> usize { f.base + f.since.map_or(0, |t| (t.elapsed().as_secs_f32() * f.rate / 2.5) as usize) }
    pub fn start(chunks: &[String], from: usize, rate: f32, _voice: &str, _title: &str, _artist: &str) -> bool {
        *FAKE.lock().unwrap() = Some(Fake { len: chunks.len(), base: from, since: Some(Instant::now()), rate: rate.max(0.1) });
        true
    }
    pub fn pause() { if let Some(f) = FAKE.lock().unwrap().as_mut() { f.base = at(f); f.since = None } }
    pub fn resume() { if let Some(f) = FAKE.lock().unwrap().as_mut() { if f.since.is_none() { f.since = Some(Instant::now()) } } }
    pub fn stop() { *FAKE.lock().unwrap() = None }
    pub fn poll() -> Status {
        match FAKE.lock().unwrap().as_ref() {
            None => Status::default(),
            Some(f) if at(f) >= f.len => Status { state: DONE, index: f.len.saturating_sub(1), word: None },
            Some(f) => Status { state: if f.since.is_some() { PLAYING } else { PAUSED }, index: at(f), word: None },
        }
    }
    pub fn voices() -> Vec<Voice> {
        parse_voices("desk-us\tUnited States · desk\tEnglish\ten-US\ndesk-gb\tUnited Kingdom · desk\tEnglish\ten-GB\ndesk-de\tGermany · desk\tGerman\tde-DE\n")
    }
    pub fn sample(id: &str, _text: &str) { crate::host::record(format!("speak sample {id}")); }
    pub fn sample_stop() { crate::host::record("speak sample stop".to_string()); }
}
#[cfg(not(target_os = "android"))]
pub use desktop::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses() {
        assert_eq!(parse_status("1\t3\t4\t9"), Status { state: 1, index: 3, word: Some((4, 9)) });
        assert_eq!(parse_status("2\t0\t-1\t-1"), Status { state: 2, index: 0, word: None });
        assert_eq!(parse_status("junk"), Status::default());
        let v = parse_voices("a\tA voice\tEnglish\ten-US\nbad\nb\tB");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], Voice { id: "a".into(), label: "A voice".into(), lang: "English".into() });
        assert_eq!(v[1].lang, "", "older two-field lines still parse");
    }
}
