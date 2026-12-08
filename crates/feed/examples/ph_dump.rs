fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let text = std::env::args().nth(2).unwrap();
    let mut lex = tang_feed::voice::Lexicon::from_tsv(&std::fs::read_to_string(dir.join("lexicon.tsv")).unwrap());
    if let Ok(b) = std::fs::read(dir.join("g2p.bin")) { lex = lex.with_g2p(tang_feed::g2p::G2p::from_bytes(&b).unwrap()) }
    let spoken = tang_feed::speak::clean(&text);
    println!("clean: {spoken}");
    let ph = lex.phrase(&spoken); println!("ph:    {ph}"); let k = tang_feed::voice_ort::kitten_ipa(&ph); println!("kitten:{k}"); let miss: String = k.chars().filter(|c| !tang_feed::voice_ort::KITTEN_SYMBOLS.contains(*c)).collect(); println!("missing: {miss:?}");
}
// kitten view
#[allow(dead_code)]
fn _k() {}
