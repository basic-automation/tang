//! Embedding runtime bench: all-MiniLM-L6-v2 over 500 feed articles (title + summary, ≤ 128 tokens).
use std::time::Instant;
use tokenizers::{PaddingParams, Tokenizer, TruncationParams};

const MAX_LEN: usize = 128;
const BATCH: usize = 16;

/// Reads `corpus.txt` (one article per line) when `fx` is a file; parses the fixture feeds otherwise (feature `corpus`).
fn corpus(fx: &str) -> Vec<String> {
    if std::path::Path::new(fx).is_file() {
        let v: Vec<String> = std::fs::read_to_string(fx).unwrap().lines().map(str::to_owned).collect();
        eprintln!("corpus: {} lines from {fx}", v.len());
        return v;
    }
    corpus_feeds(fx)
}

fn corpus_feeds(_: &str) -> Vec<String> { panic!("pass corpus.txt") }

fn tok(dir: &str) -> Tokenizer {
    let mut t = Tokenizer::from_file(format!("{dir}/tokenizer.json")).unwrap();
    t.with_truncation(Some(TruncationParams { max_length: MAX_LEN, ..Default::default() })).unwrap();
    t.with_padding(Some(PaddingParams::default()));
    t
}

/// (ids, mask, type_ids) flattened, batch, seq
fn encode(t: &Tokenizer, texts: &[String]) -> (Vec<i64>, Vec<i64>, Vec<i64>, usize, usize) {
    let enc = t.encode_batch(texts.to_vec(), true).unwrap();
    let seq = enc[0].get_ids().len();
    let mut ids = vec![]; let mut m = vec![]; let mut ty = vec![];
    for e in &enc { ids.extend(e.get_ids().iter().map(|&x| x as i64)); m.extend(e.get_attention_mask().iter().map(|&x| x as i64)); ty.extend(e.get_type_ids().iter().map(|&x| x as i64)); }
    (ids, m, ty, enc.len(), seq)
}

/// mean-pool + L2 normalise; hidden is [b, seq, 384]
fn pool(hidden: &[f32], mask: &[i64], b: usize, seq: usize) -> Vec<Vec<f32>> {
    (0..b).map(|i| {
        let mut v = vec![0f32; 384]; let mut n = 0f32;
        for s in 0..seq { if mask[i * seq + s] == 1 { n += 1.0; for d in 0..384 { v[d] += hidden[(i * seq + s) * 384 + d] } } }
        let norm = v.iter().map(|x| (x / n).powi(2)).sum::<f32>().sqrt();
        v.iter().map(|x| x / n / norm).collect()
    }).collect()
}

fn cos(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }

fn report(name: &str, load: f64, total: f64, embs: &[Vec<f32>], reference: Option<&[Vec<f32>]>) {
    let agree = reference.filter(|r| !r.is_empty()).map(|r| embs.iter().zip(r).map(|(a, b)| cos(a, b)).fold(1f32, f32::min));
    println!("{name:<28} load {load:>7.0} ms   500 articles {total:>7.0} ms   {:>5.1} ms/article   min cos vs fp32 ort {}",
        total / 500.0, agree.map_or("—".into(), |a| format!("{a:.4}")));
}

#[cfg(any(feature = "ort-static", feature = "ort-dyn"))]
fn run_ort(dir: &str, file: &str, texts: &[String], t: &Tokenizer) -> Vec<Vec<f32>> {
    use ort::{session::Session, value::Tensor};
    let t0 = Instant::now();
    let mut s = Session::builder().unwrap().with_intra_threads(std::env::var("EMBED_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(4)).unwrap().commit_from_file(format!("{dir}/{file}")).unwrap();
    let load = t0.elapsed().as_secs_f64() * 1e3;
    let t1 = Instant::now();
    let mut out = vec![];
    for chunk in texts.chunks(BATCH) {
        let (ids, m, ty, b, seq) = encode(t, chunk);
        let r = s.run(ort::inputs![
            "input_ids" => Tensor::from_array(([b, seq], ids)).unwrap(),
            "attention_mask" => Tensor::from_array(([b, seq], m.clone())).unwrap(),
            "token_type_ids" => Tensor::from_array(([b, seq], ty)).unwrap()]).unwrap();
        let (_, h) = r[0].try_extract_tensor::<f32>().unwrap();
        out.extend(pool(h, &m, b, seq));
    }
    report(&format!("ort {file}"), load, t1.elapsed().as_secs_f64() * 1e3, &out, None);
    out
}

/// tract with a concrete [20, 128] graph (fixed padding) so the optimiser can specialise.
#[cfg(feature = "tract")]
fn run_tract(dir: &str, file: &str, texts: &[String], reference: &[Vec<f32>]) {
    use tract_onnx::prelude::*;
    let (bb, ss) = (20usize, MAX_LEN);
    let mut t = Tokenizer::from_file(format!("{dir}/tokenizer.json")).unwrap();
    t.with_truncation(Some(TruncationParams { max_length: ss, ..Default::default() })).unwrap();
    t.with_padding(Some(PaddingParams { strategy: tokenizers::PaddingStrategy::Fixed(ss), ..Default::default() }));
    let t0 = Instant::now();
    let model = match tract_onnx::onnx().model_for_path(format!("{dir}/{file}"))
        .and_then(|m| m.with_input_fact(0, i64::fact([bb, ss]).into()))
        .and_then(|m| m.with_input_fact(1, i64::fact([bb, ss]).into()))
        .and_then(|m| m.with_input_fact(2, i64::fact([bb, ss]).into()))
        .and_then(|m| m.into_optimized()).and_then(|m| m.into_runnable()) {
        Ok(m) => m, Err(e) => { println!("tract {file:<22} FAILED: {}", format!("{e:#}").lines().next().unwrap_or("")); return }
    };
    let load = t0.elapsed().as_secs_f64() * 1e3;
    let t1 = Instant::now();
    let mut out = vec![];
    for chunk in texts.chunks(bb) {
        let (ids, m, ty, b, seq) = encode(&t, chunk);
        let mk = |v: Vec<i64>| -> TValue { tract_ndarray::Array2::from_shape_vec((b, seq), v).unwrap().into_tensor().into() };
        let r = model.run(tvec![mk(ids), mk(m.clone()), mk(ty)]).unwrap();
        let h = r[0].to_array_view::<f32>().unwrap();
        out.extend(pool(h.as_slice().unwrap(), &m, b, seq));
    }
    report(&format!("tract {file} [20x128]"), load, t1.elapsed().as_secs_f64() * 1e3, &out, Some(reference));
}

#[cfg(feature = "tract")]
fn run_tract_sym(dir: &str, file: &str, texts: &[String], t: &Tokenizer, reference: &[Vec<f32>]) {
    use tract_onnx::prelude::*;
    let t0 = Instant::now();
    let model = tract_onnx::onnx().model_for_path(format!("{dir}/{file}")).unwrap();
    let b = model.symbols.sym("batch_size"); let s = model.symbols.sym("sequence_length");
    let f = || -> InferenceFact { i64::fact([b.to_dim(), s.to_dim()]).into() };
    let model = match model.with_input_fact(0, f()).and_then(|m| m.with_input_fact(1, f())).and_then(|m| m.with_input_fact(2, f()))
        .and_then(|m| m.into_optimized()).and_then(|m| m.into_runnable()) {
        Ok(m) => m, Err(e) => { println!("tract {file:<22} FAILED: {}", format!("{e:#}").lines().next().unwrap_or("")); return }
    };
    let load = t0.elapsed().as_secs_f64() * 1e3;
    let t1 = Instant::now();
    let mut out = vec![];
    for chunk in texts.chunks(BATCH) {
        let (ids, m, ty, b, seq) = encode(t, chunk);
        let mk = |v: Vec<i64>| -> TValue { tract_ndarray::Array2::from_shape_vec((b, seq), v).unwrap().into_tensor().into() };
        let r = match model.run(tvec![mk(ids), mk(m.clone()), mk(ty)]) { Ok(r) => r, Err(e) => { println!("tract {file} run FAILED: {e}"); return } };
        let h = r[0].to_array_view::<f32>().unwrap();
        out.extend(pool(h.as_slice().unwrap(), &m, b, seq));
    }
    report(&format!("tract {file} dyn"), load, t1.elapsed().as_secs_f64() * 1e3, &out, Some(reference));
}

#[cfg(feature = "candle")]
fn run_candle(dir: &str, texts: &[String], t: &Tokenizer, reference: &[Vec<f32>]) {
    use candle_core::{DType, Device, Tensor};
    use candle_transformers::models::bert::{BertModel, Config};
    let dev = Device::Cpu;
    let t0 = Instant::now();
    let cfg: Config = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/config.json")).unwrap()).unwrap();
    let vb = unsafe { candle_nn::VarBuilder::from_mmaped_safetensors(&[format!("{dir}/model.safetensors")], DType::F32, &dev).unwrap() };
    let model = BertModel::load(vb, &cfg).unwrap();
    let load = t0.elapsed().as_secs_f64() * 1e3;
    let t1 = Instant::now();
    let mut out = vec![];
    for chunk in texts.chunks(BATCH) {
        let (ids, m, ty, b, seq) = encode(t, chunk);
        let ids_t = Tensor::from_vec(ids, (b, seq), &dev).unwrap();
        let ty_t = Tensor::from_vec(ty, (b, seq), &dev).unwrap();
        let m_t = Tensor::from_vec(m.clone(), (b, seq), &dev).unwrap();
        let h = model.forward(&ids_t, &ty_t, Some(&m_t)).unwrap();
        let flat: Vec<f32> = h.flatten_all().unwrap().to_vec1().unwrap();
        out.extend(pool(&flat, &m, b, seq));
    }
    report("candle safetensors f32", load, t1.elapsed().as_secs_f64() * 1e3, &out, Some(reference));
}

/// Mummu (Burn) MiniLM: one string per call, on burn-flex CPU or wgpu GPU.
#[cfg(feature = "mummu")]
fn run_mummu(dir: &str, texts: &[String], t: &Tokenizer, reference: &[Vec<f32>], gpu: bool) {
    let dev = if gpu { mummu::backend::gpu_device() } else { mummu::backend::cpu_device() };
    let t0 = Instant::now();
    let m = match mummu::models::minilm::load_from_dir(std::path::Path::new(dir), &dev) { Ok(m) => m, Err(e) => { println!("mummu FAILED load: {e}"); return } };
    let load = t0.elapsed().as_secs_f64() * 1e3;
    let mut t1 = Instant::now();
    let mut out = vec![];
    for (i, txt) in texts.iter().enumerate() {
        let e = t.encode(txt.as_str(), true).unwrap();
        // tokenizer.json pads to 128; keep only real tokens (mummu pools with the mask anyway).
        let real = e.get_attention_mask().iter().filter(|&&x| x == 1).count();
        let ids = &e.get_ids()[..real];
        let mask = vec![1.0f32; real];
        match m.embed_ids(ids, &mask, &dev) { Ok(v) => out.push(v), Err(e) => { println!("mummu FAILED: {e}"); return } }
        if i == 0 && gpu { t1 = Instant::now(); out.clear(); out.push(m.embed_ids(ids, &mask, &dev).unwrap()); } // first call compiles kernels
    }
    if !reference.is_empty() {
        let mut c: Vec<(f32, usize)> = out.iter().zip(reference).enumerate().map(|(i, (a, b))| (cos(a, b), i)).collect();
        c.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let bad = c.iter().filter(|x| x.0 < 0.99).count();
        println!("  mummu: {bad} of 500 below 0.99; worst: {:?}", &c[..5.min(c.len())].iter().map(|(v, i)| (format!("{v:.3}"), *i, t.encode(texts[*i].as_str(), true).unwrap().get_ids().len())).collect::<Vec<_>>());
    }
    report(if gpu { "mummu gpu (wgpu)" } else { "mummu cpu (burn-flex)" }, load, t1.elapsed().as_secs_f64() * 1e3, &out, Some(reference));
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, fx) = (&a[1], &a[2]);
    let texts = corpus(fx);

    if a.iter().any(|x| x == "--dump") { for l in &texts { println!("{}", l.replace('\n', " ")); } return; }
    let t = tok(dir);
    // threads: EMBED_THREADS (ort intra-op; candle via RAYON_NUM_THREADS)
    #[allow(unused_mut, unused_assignments)]
    let mut reference: Vec<Vec<f32>> = vec![];
    #[cfg(any(feature = "ort-static", feature = "ort-dyn"))]
    if std::env::var("SKIP_ORT").is_err() {
        reference = run_ort(dir, "model.onnx", &texts, &t);
        let qf = std::env::var("ORT_INT8").unwrap_or("model_quint8_avx2.onnx".into());
        let q = run_ort(dir, &qf, &texts, &t);
        println!("  ort int8 min cos vs fp32: {:.4}", q.iter().zip(&reference).map(|(a, b)| cos(a, b)).fold(1f32, f32::min));
    }
    #[cfg(feature = "tract")]
    {
        run_tract_sym(dir, "model.onnx", &texts, &t, &reference);
    }
    #[cfg(feature = "candle")]
    if std::env::var("SKIP_CANDLE").is_err() { run_candle(dir, &texts, &t, &reference); }
    #[cfg(feature = "mummu")]
    {
        let mut t1 = Tokenizer::from_file(format!("{dir}/tokenizer.json")).unwrap();
        t1.with_truncation(Some(TruncationParams { max_length: MAX_LEN, ..Default::default() })).unwrap();
        if std::env::var("SKIP_MUMMU_CPU").is_err() { run_mummu(dir, &texts, &t1, &reference, false); }
        if std::env::var("SKIP_GPU").is_err() { run_mummu(dir, &texts, &t1, &reference, true); }
    }
}
