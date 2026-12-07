//! Inline TeX read as words: `$n^{1/2+o(1)}$` → "n to the one half plus o of one".
//! Only `$…$`, `$$…$$`, `\(…\)` and `\[…\]` spans are touched; a `$` followed or preceded by
//! a space inside the span (prices: "$5 and $10") is left alone.

/// Replace every math span in `s` with its spoken words.
pub fn speak_math(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((pre, body, post)) = next_span(rest) {
        out.push_str(pre);
        out.push_str(&tex_words(body));
        rest = post;
    }
    out.push_str(rest);
    out
}

fn next_span(s: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let i = from + s[from..].find(['$', '\\'])?;
        let t = &s[i..];
        let (open, close) = if t.starts_with("$$") { ("$$", "$$") } else if t.starts_with('$') { ("$", "$") } else if t.starts_with("\\(") { ("\\(", "\\)") } else if t.starts_with("\\[") { ("\\[", "\\]") } else { from = i + 1; continue };
        let inner = &t[open.len()..];
        if let Some(e) = inner.find(close) {
            let body = &inner[..e];
            let ok = !body.is_empty() && e <= 300 && (open != "$" || (!body.starts_with(char::is_whitespace) && !body.ends_with(char::is_whitespace)));
            if ok { return Some((&s[..i], body, &inner[e + close.len()..])) }
        }
        from = i + open.len();
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok { Cmd(String), Group(Vec<Tok>), Ch(char) }

fn lex(s: &str) -> Vec<Tok> {
    fn go(c: &mut std::iter::Peekable<std::str::Chars>, nested: bool) -> Vec<Tok> {
        let mut v = vec![];
        while let Some(ch) = c.next() {
            match ch {
                '{' => v.push(Tok::Group(go(c, true))),
                '}' if nested => return v,
                '}' => {}
                '\\' => {
                    let mut name = String::new();
                    while let Some(&n) = c.peek() { if n.is_ascii_alphabetic() { name.push(n); c.next(); } else { break } }
                    if name.is_empty() { if let Some(n) = c.next() { name.push(n) } }
                    v.push(Tok::Cmd(name));
                }
                _ => v.push(Tok::Ch(ch)),
            }
        }
        v
    }
    go(&mut s.chars().peekable(), false)
}

fn greek(n: &str) -> Option<&'static str> {
    Some(match n {
        "alpha" => "alpha", "beta" => "beta", "gamma" | "Gamma" => "gamma", "delta" | "Delta" => "delta", "epsilon" | "varepsilon" => "epsilon",
        "zeta" => "zeta", "eta" => "eta", "theta" | "Theta" | "vartheta" => "theta", "iota" => "iota", "kappa" => "kappa", "lambda" | "Lambda" => "lambda",
        "mu" => "mu", "nu" => "nu", "xi" | "Xi" => "xi", "pi" | "Pi" => "pi", "rho" => "rho", "sigma" | "Sigma" => "sigma", "tau" => "tau",
        "phi" | "Phi" | "varphi" => "phi", "chi" => "chi", "psi" | "Psi" => "psi", "omega" | "Omega" => "omega",
        _ => return None,
    })
}

fn cmd_word(n: &str) -> Option<&'static str> {
    if let Some(g) = greek(n) { return Some(g) }
    Some(match n {
        "cdot" | "times" => "times", "le" | "leq" => "is at most", "ge" | "geq" => "is at least", "ne" | "neq" => "is not equal to",
        "approx" | "sim" => "is about", "in" => "in", "to" | "rightarrow" => "goes to", "infty" => "infinity", "pm" => "plus or minus",
        "ldots" | "dots" | "cdots" => "and so on", "log" => "log", "ln" => "natural log", "exp" => "exp", "sin" => "sine", "cos" => "cosine",
        "tan" => "tangent", "max" => "max", "min" => "min", "sum" => "the sum", "prod" => "the product", "int" => "the integral", "lim" => "the limit",
        "partial" => "partial", "nabla" => "del", "forall" => "for all", "exists" => "there exists", "subset" | "subseteq" => "is a subset of",
        "cup" => "union", "cap" => "intersect", "ll" => "much less than", "gg" => "much greater than", "mid" => "divides", "equiv" => "is equivalent to",
        "," | ";" | ":" | "quad" | "qquad" | " " | "!" => "",
        _ => return None,
    })
}

const NUMS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

/// "1/2" → "one half", "2/3" → "two thirds"; None when not a small fraction.
fn fraction(a: &str, b: &str) -> Option<String> {
    let (x, y): (usize, usize) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    if x == 0 || x > 12 || !(2..=12).contains(&y) { return None }
    let d = ["", "", "half", "third", "quarter", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth"][y];
    Some(format!("{} {}{}", NUMS[x], d, if x > 1 { if y == 2 { "ves" } else { "s" } } else { "" }).replace("halfves", "halves"))
}

fn words(toks: &[Tok]) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    // Next argument: a group, or one token.
    let arg = |i: &mut usize| -> Vec<Tok> {
        match toks.get(*i) { Some(Tok::Group(g)) => { *i += 1; g.clone() } Some(t) => { *i += 1; vec![t.clone()] } None => vec![] }
    };
    while i < toks.len() {
        let t = toks[i].clone();
        i += 1;
        match t {
            Tok::Group(g) => out.push(words(&g)),
            Tok::Ch('^') => {
                let a = arg(&mut i);
                let w = words(&a);
                out.push(match w.as_str() { "two" | "2" => "squared".into(), "three" | "3" => "cubed".into(), "minus one" | "minus 1" => "inverse".into(), _ => format!("to the {w}") });
            }
            Tok::Ch('_') => { let a = arg(&mut i); out.push(format!("sub {}", words(&a))) }
            Tok::Cmd(c) if c == "frac" || c == "dfrac" || c == "tfrac" => {
                let (a, b) = (arg(&mut i), arg(&mut i));
                let (wa, wb) = (words(&a), words(&b));
                out.push(fraction(&flat(&a), &flat(&b)).unwrap_or(format!("{wa} over {wb}")));
            }
            Tok::Cmd(c) if c == "sqrt" => { let a = arg(&mut i); out.push(format!("the square root of {}", words(&a))) }
            Tok::Cmd(c) if matches!(c.as_str(), "mathbb" | "mathcal" | "mathrm" | "mathbf" | "mathit" | "text" | "textrm" | "operatorname" | "mathsf" | "boldsymbol") => { let a = arg(&mut i); out.push(words(&a)) }
            Tok::Cmd(c) if matches!(c.as_str(), "left" | "right" | "big" | "Big" | "bigg" | "Bigg" | "displaystyle") => {}
            Tok::Cmd(c) => match cmd_word(&c) { Some(w) => out.push(w.into()), None => out.push(c) },
            Tok::Ch(c) if c.is_ascii_digit() => {
                // A digit run, or a small "a/b" fraction.
                let mut n = c.to_string();
                while let Some(Tok::Ch(d)) = toks.get(i) { if d.is_ascii_digit() || *d == '.' { n.push(*d); i += 1 } else { break } }
                if let (Some(Tok::Ch('/')), Some(Tok::Ch(d))) = (toks.get(i), toks.get(i + 1)) {
                    if let Some(f) = fraction(&n, &d.to_string()) { if !matches!(toks.get(i + 2), Some(Tok::Ch(x)) if x.is_ascii_digit()) { out.push(f); i += 2; continue } }
                }
                out.push(n);
            }
            Tok::Ch(c) if c.is_alphabetic() => {
                out.push(c.to_string());
                // f(x), o(1): "of".
                if matches!(toks.get(i), Some(Tok::Ch('('))) { out.push("of".into()); i += 1 }
            }
            Tok::Ch(c) => out.push(match c {
                '+' => "plus", '-' | '−' => "minus", '=' => "equals", '<' => "is less than", '>' => "is greater than", '/' => "over",
                '*' => "times", '!' => "factorial", '|' => "", ',' => ",", '\'' => "prime", '(' | ')' | '[' | ']' | ' ' | '~' | '&' => "",
                '≤' => "is at most", '≥' => "is at least", '≈' => "is about", '∞' => "infinity",
                _ => "",
            }.into()),
        }
    }
    let s = out.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    s.replace(" ,", ",")
}

fn flat(t: &[Tok]) -> String { t.iter().map(|x| match x { Tok::Ch(c) => c.to_string(), _ => "#".into() }).collect() }

/// Spoken words for one TeX expression.
pub fn tex_words(tex: &str) -> String { words(&lex(tex)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        assert_eq!(speak_math("runs in $n^{1/2+o(1)}$ time"), "runs in n to the one half plus o of 1 time");
        assert_eq!(tex_words("x^2 + y_i"), "x squared plus y sub i");
        assert_eq!(tex_words("\\frac{a}{b} \\le \\epsilon"), "a over b is at most epsilon");
        assert_eq!(tex_words("\\frac{2}{3}"), "two thirds");
        assert_eq!(tex_words("O(n \\log n)"), "O of n log n");
        assert_eq!(tex_words("\\sqrt{n}"), "the square root of n");
        assert_eq!(tex_words("\\mathbb{R}^d"), "R to the d");
        assert_eq!(speak_math("costs $5 and $10 now"), "costs $5 and $10 now");
        assert_eq!(speak_math("a \\(k^{-1}\\) b"), "a k inverse b");
    }
}
