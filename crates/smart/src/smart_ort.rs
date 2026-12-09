//! ONNX Runtime embedder for smart topics (feature `ort`). Today's runtime; see ROADMAP for the mummu switch.
use crate::smart::{self, Embedder, WordPiece, DIM};
use ort::{session::Session, value::Tensor};
use std::path::Path;

/// Intra-op threads: 4 measured fastest on the 10a (8 lands work on the slow cores).
pub const THREADS: usize = 4;

pub struct OrtEmbedder {
    session: Session,
    tok: WordPiece,
}

impl OrtEmbedder {
    /// Loads from the smart-topics model dir (`smart::dir`). On Android this also loads
    /// `libonnxruntime.so` from the APK's native libs, by soname (once per process).
    pub fn load(model_dir: &Path) -> Result<Self, String> {
        #[cfg(target_os = "android")]
        {
            // Bundled in lib/arm64-v8a (scripts/run.sh); the app's linker namespace finds it.
            ort::init_from("libonnxruntime.so")
                .commit()
                .map_err(|e| format!("ONNX Runtime: {e}"))?;
            // Builds before 2026-11-30 downloaded a copy next to the model: free that space.
            let _ = std::fs::remove_file(model_dir.join("libonnxruntime.so"));
        }
        let tok = WordPiece::from_tokenizer_json(
            &std::fs::read_to_string(model_dir.join("tokenizer.json"))
                .map_err(|e| e.to_string())?,
        )?;
        let session = Session::builder()
            .and_then(|b| b.with_intra_threads(THREADS))
            .and_then(|b| b.commit_from_file(model_dir.join(smart::model_file())))
            .map_err(|e| format!("model: {e}"))?;
        Ok(Self { session, tok })
    }
}

impl Embedder for OrtEmbedder {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        if texts.is_empty() {
            return Ok(vec![]);
        }
        let (ids, mask, types, b, seq) = smart::batch(&self.tok, texts);
        let e = |x: ort::Error| x.to_string();
        let out = self
            .session
            .run(ort::inputs![
            "input_ids" => Tensor::from_array(([b, seq], ids)).map_err(e)?,
            "attention_mask" => Tensor::from_array(([b, seq], mask.clone())).map_err(e)?,
            "token_type_ids" => Tensor::from_array(([b, seq], types)).map_err(e)?])
            .map_err(e)?;
        let (shape, h) = out[0].try_extract_tensor::<f32>().map_err(e)?;
        if shape.len() != 3 || shape[2] as usize != DIM {
            return Err(format!("unexpected output shape {shape:?}"));
        }
        Ok(smart::pool(h, &mask, b, seq))
    }
}
