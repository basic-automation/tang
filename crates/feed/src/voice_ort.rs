//! Tang voice synthesis: Kokoro-82M on the ONNX Runtime smart topics already ships (feature `ort`).
//! Model dir: `kokoro.onnx` (int8), `tokens.tsv`, `lexicon.tsv`, `g2p.bin` (optional), `voices/<name>.f32`
//! (510 × 256 little-endian floats per voice).
use crate::voice::{windows, Lexicon, Vocab, STYLE_DIM};
use ort::{session::Session, value::Tensor};
use std::path::{Path, PathBuf};

pub struct Kokoro { session: Session, vocab: Vocab, lex: Lexicon, dir: PathBuf, space: i64 }

impl Kokoro {
    pub fn load(dir: &Path) -> Result<Self, String> {
        #[cfg(target_os = "android")]
        ort::init_from("libonnxruntime.so").commit().map_err(|e| format!("ONNX Runtime: {e}"))?;
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).map_err(|e| format!("{f}: {e}"));
        let vocab = Vocab::from_tsv(&read("tokens.tsv")?);
        let mut lex = Lexicon::from_tsv(&read("lexicon.tsv")?);
        // Optional: without it unknown words are spelled out.
        if let Ok(b) = std::fs::read(dir.join("g2p.bin")) { lex = lex.with_g2p(crate::g2p::G2p::from_bytes(&b)?) }
        let space = *vocab.tokens(" ").first().ok_or("tokens.tsv: no space")?;
        let session = Session::builder().and_then(|b| b.with_intra_threads(crate::smart_ort::THREADS))
            .and_then(|b| b.commit_from_file(dir.join("kokoro.onnx")))
            .map_err(|e| format!("model: {e}"))?;
        Ok(Self { session, vocab, lex, dir: dir.to_path_buf(), space })
    }

    pub fn voice(&self, name: &str) -> Result<Vec<f32>, String> {
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return Err("bad voice name".into()) }
        let b = std::fs::read(self.dir.join("voices").join(format!("{name}.f32"))).map_err(|e| format!("voice {name}: {e}"))?;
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
