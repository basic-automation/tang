fn main() { let t = tokenizers::Tokenizer::from_file(std::env::args().nth(1).unwrap()).unwrap(); println!("{}", t.get_vocab_size(true)); }
