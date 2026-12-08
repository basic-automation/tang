//! Tang voice synthesis: Kokoro-82M on the ONNX Runtime smart topics already ships (feature `ort`).
//! Model dir: `kokoro.onnx` (int8), `tokens.tsv`, `lexicon.tsv`, `g2p.bin` (optional), `<voice>.f32`
//! (510 × 256 little-endian floats per voice).
use crate::voice::{windows, Lexicon, Vocab, STYLE_DIM};
use ort::{session::Session, value::Tensor};
use std::path::{Path, PathBuf};

/// ONNX Runtime knobs (measured on the 10a; see docs/perf.md).
#[derive(Debug, Clone, Copy)]
pub struct Tuning { pub threads: usize, pub xnnpack: bool, pub spin: bool }
// Two models run side by side while reading (one per synth worker), so 2 threads each.
impl Default for Tuning { fn default() -> Self { Self { threads: 2, xnnpack: false, spin: true } } }

pub struct Kokoro { session: Session, vocab: Vocab, lex: Lexicon, dir: PathBuf, space: i64 }

impl Kokoro {
    pub fn load(dir: &Path) -> Result<Self, String> { Self::load_tuned(dir, Tuning::default()) }

    pub fn load_tuned(dir: &Path, tune: Tuning) -> Result<Self, String> {
        #[cfg(target_os = "android")]
        ort::init_from("libonnxruntime.so").commit().map_err(|e| format!("ONNX Runtime: {e}"))?;
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).map_err(|e| format!("{f}: {e}"));
        let vocab = Vocab::from_tsv(&read("tokens.tsv")?);
        let mut lex = Lexicon::from_tsv(&read("lexicon.tsv")?);
        // Optional: without it unknown words are spelled out.
        if let Ok(b) = std::fs::read(dir.join("g2p.bin")) { lex = lex.with_g2p(crate::g2p::G2p::from_bytes(&b)?) }
        let space = *vocab.tokens(" ").first().ok_or("tokens.tsv: no space")?;
        let mut b = Session::builder().map_err(|e| e.to_string())?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3).map_err(|e| e.to_string())?
            .with_intra_threads(tune.threads).map_err(|e| e.to_string())?
            .with_intra_op_spinning(tune.spin).map_err(|e| e.to_string())?;
        if tune.xnnpack {
            use ort::execution_providers::XNNPACKExecutionProvider;
            let x = XNNPACKExecutionProvider::default().with_intra_op_num_threads(std::num::NonZeroUsize::new(tune.threads).unwrap_or(std::num::NonZeroUsize::MIN)).build();
            b = b.with_execution_providers([x]).map_err(|e| e.to_string())?;
        }
        let session = Ok::<_, ort::Error>(b)
            .and_then(|b| b.commit_from_file(dir.join("kokoro.onnx")))
            .map_err(|e| format!("model: {e}"))?;
        Ok(Self { session, vocab, lex, dir: dir.to_path_buf(), space })
    }

    pub fn voice(&self, name: &str) -> Result<Vec<f32>, String> {
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err("bad voice name".into()) }
        let b = std::fs::read(self.dir.join(format!("{name}.f32"))).map_err(|e| format!("voice {name}: {e}"))?;
        if b.len() % (STYLE_DIM * 4) != 0 || b.is_empty() { return Err(format!("voice {name}: bad size")) }
        Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }

    pub fn phonemes(&self, text: &str) -> String { self.lex.phrase(text) }

    /// Speak `text` with `voice` (from `voice()`) at `speed` (1.0 = normal): 24 kHz mono samples.
    pub fn synth(&mut self, text: &str, voice: &[f32], speed: f32) -> Result<Vec<f32>, String> {
        let tokens = self.vocab.tokens(&self.lex.phrase(text));
        let rows = voice.len() / STYLE_DIM;
        let mut audio = vec![];
        for w in windows(&tokens, self.space) {
            let row = (w.len().min(rows)).saturating_sub(1);
            let style = voice[row * STYLE_DIM..(row + 1) * STYLE_DIM].to_vec();
            let mut ids = Vec::with_capacity(w.len() + 2);
            ids.push(0); ids.extend_from_slice(w); ids.push(0);
            let n = ids.len();
            let e = |e: ort::Error| e.to_string();
            let out = self.session.run(ort::inputs![
                "tokens" => Tensor::from_array(([1usize, n], ids)).map_err(e)?,
                "style" => Tensor::from_array(([1usize, STYLE_DIM], style)).map_err(e)?,
                "speed" => Tensor::from_array(([1usize], vec![speed])).map_err(e)?,
            ]).map_err(e)?;
            let (_, a) = out[0].try_extract_tensor::<f32>().map_err(e)?;
            audio.extend_from_slice(a);
        }
        Ok(audio)
    }
}

/// Kitten TTS nano 0.8 (KittenML, Apache-2.0): a ~15M-parameter StyleTTS-style model, several
/// times cheaper than Kokoro, for speeds Kokoro can't keep up with on the phone. Dir:
/// `kitten.onnx`, `<voice>.f32` (400 × 256 floats). Same misaki phonemes as Kokoro, with
/// its one-letter diphthongs spelled out the espeak way Kitten learned.
pub struct Kitten { session: Session, ids: std::collections::HashMap<char, i64>, lex: Lexicon, dir: PathBuf }

/// Kitten's symbol table, index = id (`kittentts_legacy/onnx_model.py`).
pub const KITTEN_SYMBOLS: &str = "$;:,.!?¡¿—…\"«»\"\" ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzɑɐɒæɓʙβɔɕçɗɖðʤəɘɚɛɜɝɞɟʄɡɠɢʛɦɧħɥʜɨɪʝɭɬɫɮʟɱɯɰŋɳɲɴøɵɸθœɶʘɹɺɾɻʀʁɽʂʃʈʧʉʊʋⱱʌɣɤʍχʎʏʑʐʒʔʡʕʢǀǁǂǃˈˌːˑʼʴʰʱʲʷˠˤ˞↓↑→↗↘'̩'ᵻ";
/// Samples Kitten's reference code cuts off the end of every chunk (a tail artefact).
const KITTEN_TAIL: usize = 5000;

/// misaki → espeak spellings Kitten knows.
pub fn kitten_ipa(p: &str) -> String {
    let mut o = String::with_capacity(p.len() + 16);
    for c in p.chars() {
        match c {
            'A' => o.push_str("eɪ"), 'I' => o.push_str("aɪ"), 'W' => o.push_str("aʊ"), 'O' => o.push_str("oʊ"),
            'Y' => o.push_str("ɔɪ"), 'Q' => o.push_str("əʊ"), 'ᵊ' => o.push('ə'), 'T' => o.push('ɾ'),
            '“' | '”' => o.push('"'),
            c => o.push(c),
        }
    }
    o
}

impl Kitten {
    pub fn load(dir: &Path, threads: usize) -> Result<Self, String> {
        #[cfg(target_os = "android")]
        ort::init_from("libonnxruntime.so").commit().map_err(|e| format!("ONNX Runtime: {e}"))?;
        // Kitten reads the same words as Kokoro: borrow Kokoro's lexicon (and g2p) beside it.
        let lexdir = dir.parent().map(|p| p.join("voice")).filter(|p| p.join("lexicon.tsv").exists()).unwrap_or(dir.to_path_buf());
        let mut lex = Lexicon::from_tsv(&std::fs::read_to_string(lexdir.join("lexicon.tsv")).map_err(|e| format!("lexicon: {e}"))?);
        if let Ok(b) = std::fs::read(lexdir.join("g2p.bin")) { lex = lex.with_g2p(crate::g2p::G2p::from_bytes(&b)?) }
        let ids = KITTEN_SYMBOLS.chars().enumerate().map(|(i, c)| (c, i as i64)).collect();
        let session = Session::builder().map_err(|e| e.to_string())?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3).map_err(|e| e.to_string())?
            .with_intra_threads(threads).map_err(|e| e.to_string())?
            .commit_from_file(dir.join("kitten.onnx")).map_err(|e| format!("model: {e}"))?;
        Ok(Self { session, ids, lex, dir: dir.to_path_buf() })
    }

    pub fn voice(&self, name: &str) -> Result<Vec<f32>, String> {
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { return Err("bad voice name".into()) }
        let b = std::fs::read(self.dir.join(format!("{name}.f32"))).map_err(|e| format!("voice {name}: {e}"))?;
        if b.len() % (STYLE_DIM * 4) != 0 || b.is_empty() { return Err(format!("voice {name}: bad size")) }
        Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }

    pub fn phonemes(&self, text: &str) -> String { kitten_ipa(&self.lex.phrase(text)) }

    /// Speak `text` at `speed`: 24 kHz mono samples.
    pub fn synth(&mut self, text: &str, voice: &[f32], speed: f32) -> Result<Vec<f32>, String> {
        let toks: Vec<i64> = self.phonemes(text).chars().filter_map(|c| self.ids.get(&c).copied()).collect();
        let space = self.ids[&' '];
        let rows = voice.len() / STYLE_DIM;
        let mut audio = vec![];
        for w in windows(&toks, space) {
            // Kitten picks the style row by the chunk's character count; tokens are close enough.
            let row = w.len().min(rows - 1);
            let style = voice[row * STYLE_DIM..(row + 1) * STYLE_DIM].to_vec();
            let mut ids = Vec::with_capacity(w.len() + 3);
            ids.push(0); ids.extend_from_slice(w); ids.push(10); ids.push(0);
            let n = ids.len();
            let e = |e: ort::Error| e.to_string();
            // The voices were tuned with a 0.8 speed prior (config.json).
            let out = self.session.run(ort::inputs![
                "input_ids" => Tensor::from_array(([1usize, n], ids)).map_err(e)?,
                "style" => Tensor::from_array(([1usize, STYLE_DIM], style)).map_err(e)?,
                "speed" => Tensor::from_array(([1usize], vec![speed * 0.8])).map_err(e)?,
            ]).map_err(e)?;
            let (_, a) = out[0].try_extract_tensor::<f32>().map_err(e)?;
            audio.extend_from_slice(&a[..a.len().saturating_sub(KITTEN_TAIL)]);
        }
        Ok(audio)
    }
}
