//! The Lowdown summary model (Phase 9, decision 2026-12-26): Gemma 3 270M instruct, converted to
//! MoE. Mummu runs MoE models only, so there is no loader here for the dense GGUF, and nothing
//! to download until the converted model is on mummu-models: [`FILES`] is empty and the feature
//! stays hidden ([`available`]). The check, cache and battery rule live in
//! `tang_core::lowdown_summary`.
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tang_smart::smart::ModelFile;

/// Our own release: the converted (MoE) model, never a dense one.
pub const RELEASE: &str =
    "https://github.com/physics515/mummu-models/releases/download/lowdown-summary-v1/";

/// The converted model's files, pinned by SHA-256. Empty until it is published.
pub const FILES: &[ModelFile] = &[];

/// Is there a model to offer?
pub fn available() -> bool { !FILES.is_empty() }

/// `files/summary`: the model file; deleted by [`remove`].
pub fn dir(files: &Path) -> PathBuf { files.join("summary") }

pub fn download_bytes() -> u64 { FILES.iter().map(|f| f.bytes).sum() }

pub fn installed(files: &Path) -> bool {
    available() && FILES.iter().all(|f| std::fs::metadata(dir(files).join(f.name)).is_ok_and(|m| m.len() == f.bytes))
}

/// HTTPS from [`RELEASE`] only, SHA-256 checked before the file is renamed into place.
pub fn download(files: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<(), String> {
    tang_smart::smart::fetch_files(RELEASE, &dir(files), FILES, progress, cancel)
}

pub fn remove(files: &Path) -> Result<(), String> {
    let d = dir(files);
    if d.exists() { std::fs::remove_dir_all(&d).map_err(|e| e.to_string())? }
    Ok(())
}

/// Gemma's chat format. Gemma has no system role: the system turn leads the first user turn.
pub fn gemma_prompt(chat: &[tang_core::lowdown_summary::Turn]) -> String {
    let mut out = String::from("<bos>");
    let mut system = String::new();
    for (role, text) in chat {
        match *role {
            "system" => { system = text.clone(); }
            "assistant" => out += &format!("<start_of_turn>model\n{}<end_of_turn>\n", text.trim()),
            _ => {
                let body = if system.is_empty() { text.trim().to_string() } else { format!("{}\n\n{}", std::mem::take(&mut system).trim(), text.trim()) };
                out += &format!("<start_of_turn>user\n{body}<end_of_turn>\n");
            }
        }
    }
    out + "<start_of_turn>model\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gemma_prompt_folds_system_into_first_user_turn() {
        let chat = vec![
            ("system", "Rules.".to_string()),
            ("user", "Ex in".to_string()),
            ("assistant", "Ex out".to_string()),
            ("user", "Today".to_string()),
        ];
        assert_eq!(
            gemma_prompt(&chat),
            "<bos><start_of_turn>user\nRules.\n\nEx in<end_of_turn>\n<start_of_turn>model\nEx out<end_of_turn>\n<start_of_turn>user\nToday<end_of_turn>\n<start_of_turn>model\n"
        );
    }
    /// Mummu runs MoE models only (user, 2026-12-26): never offer a dense GGUF.
    #[test]
    fn no_dense_model_is_offered() {
        assert!(RELEASE.contains("/physics515/mummu-models/"));
        assert!(FILES.iter().all(|f| !f.name.ends_with(".gguf")));
    }
}
