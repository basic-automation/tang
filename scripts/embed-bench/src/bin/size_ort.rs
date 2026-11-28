fn main() { let t = tokenizers::Tokenizer::from_file(std::env::args().nth(1).unwrap()).unwrap(); println!("{}", t.get_vocab_size(true));
  let s = ort::session::Session::builder().unwrap().commit_from_file(std::env::args().nth(2).unwrap()).unwrap(); println!("{}", s.inputs.len()); }
