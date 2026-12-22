//! Tokenizer for Rattle contract clause text.
//!
//! Clause bodies are AnTT propositions: mathematical notation with
//! unicode operators and application without parentheses. The lexer
//! accepts what appears in real Rattle contracts and stays lenient:
//! anything unexpected is an error, and the caller degrades that clause
//! to "not checked" instead of failing the whole file.

/// One clause token.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// Integer literal, decimal or hex with underscores (`0x80_0000`).
    Num(i128),
    /// Identifier or path. Dots glue segments (`s.now.room`), a
    /// trailing `?` marks optional application (`get_elem?`).
    Ident(String),
    /// Operator, in one of its spellings (`≡`, `==`, `×`, `→`, ...).
    Op(&'static str),
    LParen,
    RParen,
    LBrack,
    RBrack,
    Comma,
    Colon,
}

/// Lexing failed at some offset.
#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub offset: usize,
    pub message: String,
}

/// Tokenize clause text. Returns an error on the first unexpected
/// character; callers treat a failed clause as not checkable.
pub fn lex(text: &str) -> Result<Vec<Tok>, LexError> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];

        if c.is_whitespace() {
            i += 1;
            continue;
        }

        // Integer literals: decimal or 0x-hex, underscores allowed.
        if c.is_ascii_digit() {
            let (tok, next) = lex_number(&chars, i)?;
            toks.push(tok);
            i = next;
            continue;
        }

        // Identifiers and paths. Unicode letters count (ℕ, ℤ, λ, ∀, ∃
        // appear in propositions); math symbols like ≡ or ≤ do not.
        if c.is_alphabetic() || c == '_' {
            let mut s = String::new();
            while i < chars.len() && is_ident_char(chars[i]) {
                s.push(chars[i]);
                i += 1;
            }
            // Dotted segments must start with an identifier char or a
            // digit (result.0); a lone dot is punctuation, not glue.
            while i + 1 < chars.len()
                && chars[i] == '.'
                && (chars[i + 1].is_alphanumeric() || chars[i + 1] == '_')
            {
                s.push('.');
                i += 1;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    s.push(chars[i]);
                    i += 1;
                }
            }
            // A trailing dot (lambda binder terminator, as in
            // `λ input stream.`) stays part of the name; it only ever
            // appears inside clauses that are not checked anyway.
            if i < chars.len() && chars[i] == '.' {
                s.push('.');
                i += 1;
            }
            // Optional application marker: get_elem?
            if i < chars.len() && chars[i] == '?' {
                s.push('?');
                i += 1;
            }
            toks.push(Tok::Ident(s));
            continue;
        }

        // Two-character operators first.
        if i + 1 < chars.len() {
            let op: Option<&'static str> = match [chars[i], chars[i + 1]] {
                ['=', '='] => Some("=="),
                ['!', '='] => Some("!="),
                ['<', '='] => Some("<="),
                ['>', '='] => Some(">="),
                ['&', '&'] => Some("&&"),
                ['|', '|'] => Some("||"),
                ['=', '>'] => Some("=>"),
                _ => None,
            };
            if let Some(op) = op {
                toks.push(Tok::Op(op));
                i += 2;
                continue;
            }
        }

        let single = match c {
            '≡' => Tok::Op("≡"),
            '≢' => Tok::Op("≢"),
            '≤' => Tok::Op("≤"),
            '≥' => Tok::Op("≥"),
            '<' => Tok::Op("<"),
            '>' => Tok::Op(">"),
            '+' => Tok::Op("+"),
            '-' => Tok::Op("-"),
            '*' => Tok::Op("*"),
            '/' => Tok::Op("/"),
            '%' => Tok::Op("%"),
            '^' => Tok::Op("^"),
            '×' => Tok::Op("×"),
            '⊎' => Tok::Op("⊎"),
            '→' => Tok::Op("→"),
            '!' => Tok::Op("!"),
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '[' => Tok::LBrack,
            ']' => Tok::RBrack,
            ',' => Tok::Comma,
            ':' => Tok::Colon,
            other => {
                return Err(LexError {
                    offset: offset_of(&chars, i),
                    message: format!("unexpected character {other:?} in clause"),
                })
            }
        };
        toks.push(single);
        i += 1;
    }

    Ok(toks)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == 'ℕ' || c == 'ℤ' || c == 'λ' || c == '∀' || c == '∃'
}

fn lex_number(chars: &[char], start: usize) -> Result<(Tok, usize), LexError> {
    let mut i = start;
    let mut hex = false;
    if chars[i] == '0' && i + 1 < chars.len() && (chars[i + 1] == 'x' || chars[i + 1] == 'X') {
        hex = true;
        i += 2;
    }
    let mut value: i128 = 0;
    let mut digits = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '_' {
            i += 1;
            continue;
        }
        let digit = if hex { c.to_digit(16) } else { c.to_digit(10) };
        let Some(digit) = digit else { break };
        value = value
            .wrapping_mul(if hex { 16 } else { 10 })
            .wrapping_add(digit as i128);
        digits += 1;
        i += 1;
    }
    if digits == 0 {
        return Err(LexError {
            offset: start,
            message: "malformed number literal".to_string(),
        });
    }
    Ok((Tok::Num(value), i))
}

/// Character offset of a char index (the error offset is reported in
/// bytes, like std diagnostics).
fn offset_of(chars: &[char], index: usize) -> usize {
    chars[..index].iter().map(|c| c.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_numbers() {
        assert_eq!(lex("2"), Ok(vec![Tok::Num(2)]));
        assert_eq!(lex("0x80_0000"), Ok(vec![Tok::Num(0x80_0000)]));
        assert_eq!(lex("256 512"), Ok(vec![Tok::Num(256), Tok::Num(512)]));
    }

    #[test]
    fn lexes_paths_with_dots_and_suffixes() {
        assert_eq!(lex("s.now.room"), Ok(vec![Tok::Ident("s.now.room".into())]));
        assert_eq!(lex("result.0"), Ok(vec![Tok::Ident("result.0".into())]));
        assert_eq!(
            lex("specs.get_elem?"),
            Ok(vec![Tok::Ident("specs.get_elem?".into())])
        );
        // A dot not followed by an identifier char stays punctuation.
        assert_eq!(lex("a.b"), Ok(vec![Tok::Ident("a.b".into())]));
    }

    #[test]
    fn lexes_operators_in_both_spellings() {
        assert_eq!(lex("≡"), Ok(vec![Tok::Op("≡")]));
        assert_eq!(lex("=="), Ok(vec![Tok::Op("==")]));
        assert_eq!(lex("≤"), Ok(vec![Tok::Op("≤")]));
        assert_eq!(lex("≢"), Ok(vec![Tok::Op("≢")]));
        assert_eq!(lex("×"), Ok(vec![Tok::Op("×")]));
        assert_eq!(lex("→"), Ok(vec![Tok::Op("→")]));
        assert_eq!(lex("&&"), Ok(vec![Tok::Op("&&")]));
    }

    #[test]
    fn lexes_real_clauses() {
        // From rattle/examples/zlib/bytes/src/lib.rt
        let toks = lex("at + 2 ≤ length s.now").unwrap();
        assert_eq!(
            toks,
            vec![
                Tok::Ident("at".into()),
                Tok::Op("+"),
                Tok::Num(2),
                Tok::Op("≤"),
                Tok::Ident("length".into()),
                Tok::Ident("s.now".into()),
            ]
        );
        // From rattle/examples/zlib/blocks/src/lib.rt
        let toks = lex("(0 < self.old.room) × (more ≤ 1)").unwrap();
        assert_eq!(
            toks,
            vec![
                Tok::LParen,
                Tok::Num(0),
                Tok::Op("<"),
                Tok::Ident("self.old.room".into()),
                Tok::RParen,
                Tok::Op("×"),
                Tok::LParen,
                Tok::Ident("more".into()),
                Tok::Op("≤"),
                Tok::Num(1),
                Tok::RParen,
            ]
        );
    }

    #[test]
    fn rejects_unknown_characters() {
        let err = lex("a $ b").unwrap_err();
        assert!(err.message.contains("unexpected character"));
    }
}
