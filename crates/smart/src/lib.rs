//! Smart topics model-agnostic core for Tang: WordPiece tokenizer, Embedder trait,
//! pooling, model download/verification, and ONNX Runtime embedder.
pub mod smart;
#[cfg(feature = "ort")]
pub mod smart_ort;
