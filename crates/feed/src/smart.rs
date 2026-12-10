//! Smart topics re-export: model-agnostic core lives in `tang-smart` (crates/smart).
//! This file re-exports every public symbol so existing import paths stay unchanged.
//! Feed-specific items stay here: text_of(Entry), key(Entry), similar(Entry), topics,
//! embed_pending, remove(feed_dir, store).
use crate::store::{Entry, Store};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use tang_smart::smart as smart_core;

// ===== Re-exports from tang-smart =====
pub use smart_core::Embedder;
pub use smart_core::{batch, pool, DocKey, WordPiece};
pub use smart_core::{dir, download_bytes, installed, model_file, ModelFile, FILES};
pub use smart_core::{dot, Key, Topic};
pub use smart_core::{download, download_from, fetch_files, fetch_files_with, Https, Transport};
pub use smart_core::{BATCH, DIM, MAX_TOKENS, PASS_LIMIT, RELEASE};

// ===== Feed-specific items (use crate::store) =====

/// What gets embedded: title + plain-text summary.
pub fn text_of(e: &Entry) -> String {
    let mut s = e.item.title.clone();
    if let Some(sum) = &e.item.summary {
        let mut plain = String::new();
        let mut tag = false;
        for c in sum.chars() {
            match c {
                '<' => tag = true,
                '>' => {
                    tag = false;
                    plain.push(' ')
                }
                _ if !tag => plain.push(c),
                _ => {}
            }
        }
        let plain = plain
            .replace("&amp;", "&")
            .replace("&nbsp;", " ")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">");
        s.push_str(". ");
        s.push_str(
            plain
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .as_str(),
        );
    }
    s
}

pub fn key(e: &Entry) -> Key {
    (e.item.feed_url.clone(), e.item.key.clone())
}

/// Deletes the model and every stored vector (turning smart topics off).
pub fn remove(feed_dir: &Path, store: &Store) -> Result<(), String> {
    smart_core::remove(feed_dir)?;
    // The Lowdown's event vectors and cache go with the model (`files/lowdown.db`).
    if let Some(files) = feed_dir.parent() { crate::lowdown_smart::forget(files) }
    store.clear_vectors().map_err(|e| e.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pass {
    pub embedded: usize,
    pub left: usize,
    pub time: Duration,
}

/// Embeds articles that have no vector yet, newest first, up to `limit`, stopping after `budget`.
pub fn embed_pending(
    store: &mut Store,
    emb: &mut dyn Embedder,
    limit: usize,
    budget: Duration,
) -> Result<Pass, String> {
    let t0 = Instant::now();
    let todo = store.missing_vectors(limit).map_err(|e| e.to_string())?;
    let mut embedded = 0;
    for chunk in todo.chunks(BATCH) {
        if t0.elapsed() > budget {
            break;
        }
        let texts: Vec<String> = chunk.iter().map(text_of).collect();
        let v = emb.embed(&texts)?;
        let rows: Vec<_> = chunk
            .iter()
            .zip(v)
            .map(|(e, v)| (e.item.feed_url.clone(), e.item.key.clone(), v))
            .collect();
        store.put_vectors(&rows).map_err(|e| e.to_string())?;
        embedded += chunk.len();
    }
    let left = store
        .missing_vectors(usize::MAX >> 1)
        .map(|v| v.len())
        .unwrap_or(0);
    Ok(Pass {
        embedded,
        left,
        time: t0.elapsed(),
    })
}

/// "More like this": the `n` nearest articles to `target` by cosine, ≥ `min` similarity.
pub fn similar<'a>(
    target: &Key,
    entries: &'a [Entry],
    vecs: &HashMap<Key, Vec<f32>>,
    n: usize,
    min: f32,
) -> Vec<(&'a Entry, f32)> {
    let Some(t) = vecs.get(target) else {
        return vec![];
    };
    let mut v: Vec<(&Entry, f32)> = entries
        .iter()
        .filter(|e| &key(e) != target)
        .filter_map(|e| vecs.get(&key(e)).map(|x| (e, dot(t, x))))
        .filter(|(e, s)| {
            *s >= min
                && e.item.title
                    != entries
                        .iter()
                        .find(|x| &key(x) == target)
                        .map_or("", |x| x.item.title.as_str())
        })
        .collect();
    v.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap()
            .then(a.0.item.key.cmp(&b.0.item.key))
    });
    v.truncate(n);
    v
}

/// "Topics found in your library": spherical k-means over the vectors (deterministic
/// farthest-point seeding), clusters under 3 articles dropped, each labelled by its most
/// distinctive title word (TF-IDF against the whole library). Largest first.
pub fn topics(entries: &[Entry], vecs: &HashMap<Key, Vec<f32>>) -> Vec<Topic> {
    let items: Vec<(&Entry, &Vec<f32>)> = entries
        .iter()
        .filter_map(|e| vecs.get(&key(e)).map(|v| (e, v)))
        .collect();
    let n = items.len();
    if n < 6 {
        return vec![];
    }
    let k = ((n as f64 / 2.0).sqrt().round() as usize).clamp(2, 12);
    let mut cent: Vec<Vec<f32>> = vec![items[0].1.clone()];
    while cent.len() < k {
        let far = (0..n)
            .min_by(|&a, &b| {
                let sa = cent
                    .iter()
                    .map(|c| dot(c, items[a].1))
                    .fold(f32::MIN, f32::max);
                let sb = cent
                    .iter()
                    .map(|c| dot(c, items[b].1))
                    .fold(f32::MIN, f32::max);
                sa.partial_cmp(&sb).unwrap()
            })
            .unwrap();
        cent.push(items[far].1.clone());
    }
    let mut asg = vec![0usize; n];
    for _ in 0..20 {
        let mut moved = false;
        for (i, (_, v)) in items.iter().enumerate() {
            let best = (0..k)
                .max_by(|&a, &b| {
                    dot(&cent[a], v)
                        .partial_cmp(&dot(&cent[b], v))
                        .unwrap()
                        .then(b.cmp(&a))
                })
                .unwrap();
            if asg[i] != best {
                asg[i] = best;
                moved = true
            }
        }
        for (c, centre) in cent.iter_mut().enumerate() {
            let mut s = vec![0f32; DIM];
            let mut any = false;
            for (i, (_, v)) in items.iter().enumerate() {
                if asg[i] == c {
                    any = true;
                    for d in 0..DIM {
                        s[d] += v[d]
                    }
                }
            }
            if any {
                let nn = s.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
                *centre = s.into_iter().map(|x| x / nn).collect()
            }
        }
        if !moved {
            break;
        }
    }
    let docs: Vec<Vec<String>> = items
        .iter()
        .map(|(e, _)| {
            let mut t = crate::tags::tokens(&e.item.title);
            t.sort();
            t.dedup();
            t
        })
        .collect();
    let mut df: HashMap<&str, usize> = HashMap::new();
    for d in &docs {
        for t in d {
            *df.entry(t).or_default() += 1
        }
    }
    let mut out: Vec<Topic> = vec![];
    for c in 0..k {
        let members: Vec<usize> = (0..n).filter(|&i| asg[i] == c).collect();
        if members.len() < 3 {
            continue;
        }
        let mut tf: HashMap<&str, usize> = HashMap::new();
        for &i in &members {
            for t in &docs[i] {
                *tf.entry(t).or_default() += 1
            }
        }
        let label = tf
            .iter()
            .filter(|(_, &f)| f >= 2)
            .map(|(t, &f)| {
                (
                    *t,
                    f as f64 / members.len() as f64 * (n as f64 / df[t] as f64).ln(),
                )
            })
            .filter(|(t, _)| !out.iter().any(|o| o.label == *t))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(b.0.cmp(a.0)))
            .map(|x| x.0.to_string());
        let Some(label) = label else { continue };
        out.push(Topic {
            label,
            keys: members.iter().map(|&i| key(items[i].0)).collect(),
        });
    }
    out.sort_by(|a, b| b.keys.len().cmp(&a.keys.len()).then(a.label.cmp(&b.label)));
    out
}
