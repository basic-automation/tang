//! Spelling → sound for words the lexicon doesn't know: a port of g2p_en's GRU seq2seq
//! (Kyubyong/g2p, Apache-2.0; ~3.3 MB of weights), pure Rust, no ONNX. Weights file
//! `g2p.bin` = the checkpoint's 12 arrays as little-endian f32, in `SHAPES` order.
//! Output is ARPAbet, mapped to Kokoro/misaki phonemes by `arpa_to_misaki`.

const H: usize = 256;
const NG: usize = 29;
const NP: usize = 74;
const MAX_OUT: usize = 20;
/// enc_emb, enc_w_ih, enc_w_hh, enc_b_ih, enc_b_hh, dec_emb, dec_w_ih, dec_w_hh, dec_b_ih, dec_b_hh, fc_w, fc_b
const SHAPES: [usize; 12] = [NG * H, 3 * H * H, 3 * H * H, 3 * H, 3 * H, NP * H, 3 * H * H, 3 * H * H, 3 * H, 3 * H, NP * H, NP];
const PHONES: [&str; NP] = ["<pad>", "<unk>", "<s>", "</s>", "AA0", "AA1", "AA2", "AE0", "AE1", "AE2", "AH0", "AH1", "AH2", "AO0", "AO1", "AO2", "AW0", "AW1", "AW2", "AY0", "AY1", "AY2", "B", "CH", "D", "DH", "EH0", "EH1", "EH2", "ER0", "ER1", "ER2", "EY0", "EY1", "EY2", "F", "G", "HH", "IH0", "IH1", "IH2", "IY0", "IY1", "IY2", "JH", "K", "L", "M", "N", "NG", "OW0", "OW1", "OW2", "OY0", "OY1", "OY2", "P", "R", "S", "SH", "T", "TH", "UH0", "UH1", "UH2", "UW", "UW0", "UW1", "UW2", "V", "W", "Y", "Z", "ZH"];

struct Gru { w_ih: Vec<f32>, w_hh: Vec<f32>, b_ih: Vec<f32>, b_hh: Vec<f32> }

impl Gru {
    fn step(&self, x: &[f32], h: &mut [f32]) {
        let mv = |w: &[f32], v: &[f32], b: &[f32]| -> Vec<f32> { (0..3 * H).map(|r| b[r] + w[r * H..(r + 1) * H].iter().zip(v).map(|(a, b)| a * b).sum::<f32>()).collect() };
        let (a, b) = (mv(&self.w_ih, x, &self.b_ih), mv(&self.w_hh, h, &self.b_hh));
        let sig = |v: f32| 1.0 / (1.0 + (-v).exp());
        for i in 0..H {
            let r = sig(a[i] + b[i]);
            let z = sig(a[H + i] + b[H + i]);
            let n = (a[2 * H + i] + r * b[2 * H + i]).tanh();
            h[i] = (1.0 - z) * n + z * h[i];
        }
    }
}

pub struct G2p { enc_emb: Vec<f32>, enc: Gru, dec_emb: Vec<f32>, dec: Gru, fc_w: Vec<f32>, fc_b: Vec<f32> }

impl G2p {
    pub fn from_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() != SHAPES.iter().sum::<usize>() * 4 { return Err(format!("g2p.bin: {} bytes, wrong size", b.len())) }
        let mut f = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        let mut a: Vec<Vec<f32>> = SHAPES.iter().map(|&n| f.by_ref().take(n).collect()).collect();
        let mut t = || a.remove(0);
        let enc_emb = t();
        let enc = Gru { w_ih: t(), w_hh: t(), b_ih: t(), b_hh: t() };
        let dec_emb = t();
        let dec = Gru { w_ih: t(), w_hh: t(), b_ih: t(), b_hh: t() };
        Ok(Self { enc_emb, enc, dec_emb, dec, fc_w: t(), fc_b: t() })
    }

    /// ARPAbet for a word (letters only; others are dropped).
    pub fn arpa(&self, word: &str) -> Vec<&'static str> {
        let mut h = vec![0f32; H];
        let low = word.to_ascii_lowercase();
        let ids = low.bytes().filter(u8::is_ascii_lowercase).map(|c| (c - b'a') as usize + 3).chain([2]);
        for g in ids { self.enc.step(&self.enc_emb[g * H..(g + 1) * H], &mut h) }
        let mut prev = 2usize;
        let mut out = vec![];
        for _ in 0..MAX_OUT {
            self.dec.step(&self.dec_emb[prev * H..(prev + 1) * H], &mut h);
            let p = (0..NP).map(|r| (r, self.fc_b[r] + self.fc_w[r * H..(r + 1) * H].iter().zip(&h).map(|(a, b)| a * b).sum::<f32>()))
                .fold((0, f32::MIN), |m, x| if x.1 > m.1 { x } else { m }).0;
            if p == 3 { break }
            out.push(PHONES[p]);
            prev = p;
        }
        out
    }

    /// Kokoro phonemes for a word.
    pub fn word(&self, word: &str) -> String { arpa_to_misaki(&self.arpa(word)) }
}

/// ARPAbet → misaki US symbols, stress marks before the vowel.
pub fn arpa_to_misaki(arpa: &[&str]) -> String {
    let mut s = String::new();
    for p in arpa {
        let (base, stress) = match p.as_bytes().last() { Some(d @ b'0'..=b'2') => (&p[..p.len() - 1], Some(d - b'0')), _ => (*p, None) };
        match stress { Some(1) => s.push('ˈ'), Some(2) => s.push('ˌ'), _ => {} }
        s.push_str(match (base, stress) {
            ("AH", Some(0)) => "ə", ("AH", _) => "ʌ",
            ("ER", Some(0)) => "əɹ", ("ER", _) => "ɜɹ",
            ("AA", _) => "ɑ", ("AE", _) => "æ", ("AO", _) => "ɔ", ("AW", _) => "W", ("AY", _) => "I",
            ("EH", _) => "ɛ", ("EY", _) => "A", ("IH", _) => "ɪ", ("IY", _) => "i", ("OW", _) => "O",
            ("OY", _) => "Y", ("UH", _) => "ʊ", ("UW", _) => "u",
            ("B", _) => "b", ("CH", _) => "ʧ", ("D", _) => "d", ("DH", _) => "ð", ("F", _) => "f", ("G", _) => "ɡ",
            ("HH", _) => "h", ("JH", _) => "ʤ", ("K", _) => "k", ("L", _) => "l", ("M", _) => "m", ("N", _) => "n",
            ("NG", _) => "ŋ", ("P", _) => "p", ("R", _) => "ɹ", ("S", _) => "s", ("SH", _) => "ʃ", ("T", _) => "t",
            ("TH", _) => "θ", ("V", _) => "v", ("W", _) => "w", ("Y", _) => "j", ("Z", _) => "z", ("ZH", _) => "ʒ",
            _ => "",
        });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping() {
        assert_eq!(arpa_to_misaki(&["M", "OW0", "N", "EH1", "R", "OW0"]), "mOnˈɛɹO");
        assert_eq!(arpa_to_misaki(&["K", "R", "EY1", "K", "AH0", "N"]), "kɹˈAkən");
    }

    /// Matches the Python reference (needs the weights: TANG_G2P=path/to/g2p.bin).
    #[test]
    #[ignore]
    fn reference() {
        let g = G2p::from_bytes(&std::fs::read(std::env::var("TANG_G2P").unwrap()).unwrap()).unwrap();
        assert_eq!(g.arpa("monero").join(" "), "M OW0 N EH1 R OW0");
        assert_eq!(g.arpa("tmgm").join(" "), "T EH1 M G AH0 M");
        assert_eq!(g.arpa("dogecoin").join(" "), "D AA2 G IH0 K UW1 N");
        assert_eq!(g.arpa("kraken").join(" "), "K R EY1 K AH0 N");
    }
}
