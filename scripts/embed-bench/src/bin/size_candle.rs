use candle_transformers::models::bert::{BertModel, Config};
fn main() { let t = tokenizers::Tokenizer::from_file(std::env::args().nth(1).unwrap()).unwrap(); println!("{}", t.get_vocab_size(true));
  let cfg: Config = serde_json::from_str(&std::fs::read_to_string(std::env::args().nth(2).unwrap()).unwrap()).unwrap();
  let vb = unsafe { candle_nn::VarBuilder::from_mmaped_safetensors(&[std::env::args().nth(3).unwrap()], candle_core::DType::F32, &candle_core::Device::Cpu).unwrap() };
  let m = BertModel::load(vb, &cfg).unwrap();
  let x = candle_core::Tensor::zeros((1, 4), candle_core::DType::I64, &candle_core::Device::Cpu).unwrap();
  println!("{:?}", m.forward(&x, &x, None).unwrap().dims()); }
