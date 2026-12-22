//! Lenient parser for Rattle (`.rt`) source.
//!
//! The parser extracts function signatures with their contract clauses
//! and structures the clause expressions. Everything else (modules,
//! uses, structs, impl headers, function bodies) is skipped with
//! brace-and-semicolon discipline. It never panics on malformed input:
//! problems become diagnostics and the affected clause degrades to an
//! unknown expression.
//!
//! Bodies are skipped, not parsed, but the skipper is literal-aware so
//! that strings, char literals, byte literals and loop labels inside a
//! body cannot fool the brace matching.

use crate::ast::{BinOp, Clause, ClauseKind, Diagnostic, Expr, Function, Item, Param, Program};
use crate::lexer::{self, Tok};

/// Parse a whole file. `file_name` is only kept for reports.
pub fn parse(file_name: &str, source: &str) -> Program {
    let cleaned = strip_comments(source);
    let mut p = Parser::new(file_name.to_string(), cleaned);
    let items = p.parse_items(true);
    Program {
        file_name: file_name.to_string(),
        items,
        diagnostics: p.diagnostics,
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    diagnostics: Vec<Diagnostic>,
    line_starts: Vec<usize>,
}

impl Parser {
    fn new(file_name: String, chars: Vec<char>) -> Parser {
        let mut line_starts = vec![0];
        for (i, c) in chars.iter().enumerate() {
            if *c == '\n' {
                line_starts.push(i + 1);
            }
        }
        let _ = file_name;
        Parser {
            chars,
            pos: 0,
            diagnostics: Vec::new(),
            line_starts,
        }
    }

    fn line_of(&self, index: usize) -> usize {
        // 1-based line of a char index.
        match self.line_starts.binary_search(&index) {
            Ok(line) => line + 1,
            Err(line) => line,
        }
    }

    fn diagnostic(&mut self, index: usize, message: String) {
        self.diagnostics.push(Diagnostic {
            line: self.line_of(index),
            message,
        });
    }

    fn eof(&self) -> bool {
        self.pos >= self.chars.len()
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn skip_ws(&mut self) {
        while !self.eof() && self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    /// Read the identifier-ish word at the current position without
    /// consuming it.
    fn peek_word(&self) -> String {
        let mut s = String::new();
        let mut i = self.pos;
        while i < self.chars.len() {
            let c = self.chars[i];
            if c.is_alphanumeric() || c == '_' {
                s.push(c);
                i += 1;
            } else {
                break;
            }
        }
        s
    }

    /// Consume the given word if it appears at the current position as
    /// a whole word.
    fn eat_word(&mut self, word: &str) -> bool {
        self.skip_ws();
        if self.peek_word() == word {
            let after = self.peek_at(word.chars().count());
            if after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                return false;
            }
            self.pos += word.chars().count();
            true
        } else {
            false
        }
    }

    fn eat_punct(&mut self, c: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn ident(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        while !self.eof() {
            let c = self.peek().unwrap();
            if c.is_alphanumeric() || c == '_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos > start {
            Some(self.chars[start..self.pos].iter().collect())
        } else {
            None
        }
    }

    // -- item level ----------------------------------------------------

    /// Parse items until EOF (`top` true) or until the closing `}` of
    /// the enclosing impl block (`top` false).
    fn parse_items(&mut self, top: bool) -> Vec<Item> {
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.eof() {
                break;
            }
            if !top && self.peek() == Some('}') {
                break;
            }

            let line = self.line_of(self.pos);

            // Attributes: #[...] outer, #![...] inner.
            if self.peek() == Some('#') {
                let attrs = self.parse_attributes();
                self.skip_ws();
                let is_pub = self.eat_word("pub");
                if is_pub {
                    self.skip_ws();
                }
                if let Some(f) = self.parse_fn_maybe_extern(attrs, is_pub, top) {
                    items.push(Item::Function(Box::new(f)));
                    continue;
                }
                continue;
            }

            if self.peek_word() == "extern" || self.peek_word() == "fn" {
                if let Some(f) = self.parse_fn_maybe_extern(Vec::new(), false, top) {
                    items.push(Item::Function(Box::new(f)));
                    continue;
                }
                // extern { } block or extern crate: skip as an item.
                let kind = static_item_kind(&self.peek_word());
                self.skip_item();
                items.push(Item::Other { kind, line });
                continue;
            }

            if self.peek_word() == "pub" {
                self.pos += 3;
                self.skip_ws();
                if let Some(f) = self.parse_fn_maybe_extern(Vec::new(), true, top) {
                    items.push(Item::Function(Box::new(f)));
                    continue;
                }
                // pub use / pub struct / pub mod / ...
                let kind = self.peek_word();
                let kind = static_item_kind(&kind);
                self.skip_item();
                items.push(Item::Other { kind, line });
                continue;
            }

            if self.peek_word() == "impl" {
                self.pos += 4;
                self.parse_impl(&mut items);
                continue;
            }

            let word = self.peek_word();
            let kind = static_item_kind(&word);
            if !word.is_empty() && !kind.is_empty() {
                self.skip_item();
                items.push(Item::Other { kind, line });
                continue;
            }

            // Unknown top-level token: skip it and keep going.
            self.diagnostic(
                self.pos,
                format!("skipping unexpected token {:?}", self.peek()),
            );
            self.pos += 1;
        }
        items
    }

    /// Parse `#[...]` groups. Inner attributes (`#![...]`) are dropped.
    fn parse_attributes(&mut self) -> Vec<String> {
        let mut attrs = Vec::new();
        while self.peek() == Some('#') {
            self.pos += 1;
            let inner = self.peek() == Some('!');
            if inner {
                self.pos += 1;
            }
            // Do not consume the '[' here: capture_balanced_until
            // expects to stand on the opening bracket.
            if self.peek() != Some('[') {
                self.diagnostic(self.pos, "attribute without brackets".to_string());
                break;
            }
            let text = self.capture_balanced_until(']');
            if inner {
                continue; // file-level attribute, not attached to a fn
            }
            attrs.push(text.trim().to_string());
            self.skip_ws();
        }
        attrs
    }

    /// Parse an `impl` block: skip its header, then parse the items
    /// inside it.
    fn parse_impl(&mut self, items: &mut Vec<Item>) {
        // Header until the opening brace. No strings appear in impl
        // headers, so a plain scan is safe.
        while !self.eof() && self.peek() != Some('{') {
            self.pos += 1;
        }
        if self.eof() {
            self.diagnostic(self.pos, "impl block without body".to_string());
            return;
        }
        self.pos += 1; // consume '{'
        let inner = self.parse_items(false);
        items.extend(inner);
        if self.eat_punct('}') {
            // consumed
        } else {
            self.diagnostic(self.pos, "impl block without closing brace".to_string());
        }
    }

    /// Skip one non-function item: a run of balanced groups and plain
    /// text, ending at a `;` at depth zero or when the next item
    /// keyword starts at depth zero. The keyword check only applies
    /// after the first character, so an item that starts with a
    /// keyword (`ghost { ... };`) is consumed instead of re-found.
    fn skip_item(&mut self) {
        let mut depth = 0usize;
        let mut started = false;
        while !self.eof() {
            let c = self.peek().unwrap();
            match c {
                '"' => {
                    self.skip_string();
                    started = true;
                    continue;
                }
                '\'' => {
                    self.skip_quote();
                    started = true;
                    continue;
                }
                '{' | '[' | '(' => {
                    depth += 1;
                    self.pos += 1;
                    started = true;
                    continue;
                }
                '}' | ']' | ')' => {
                    depth = depth.saturating_sub(1);
                    self.pos += 1;
                    started = true;
                    continue;
                }
                ';' if depth == 0 => {
                    self.pos += 1;
                    return;
                }
                _ => {
                    if depth == 0 && started {
                        let word = self.peek_word();
                        if !static_item_kind(&word).is_empty() {
                            return;
                        }
                    }
                    self.pos += 1;
                    started = true;
                }
            }
        }
    }

    // -- functions -----------------------------------------------------

    /// After `pub` and/or attributes, parse `extern "ABI" fn` or `fn`.
    /// Returns None when no function follows, so the caller can fall
    /// back to item skipping (`extern { }` blocks, `extern crate`).
    fn parse_fn_maybe_extern(
        &mut self,
        attrs: Vec<String>,
        is_pub: bool,
        top: bool,
    ) -> Option<Function> {
        if self.peek_word() == "extern" {
            let save = self.pos;
            self.pos += "extern".len();
            self.skip_ws();
            if self.peek() == Some('"') {
                self.skip_string();
                self.skip_ws();
                if self.peek_word() != "fn" {
                    self.pos = save;
                }
            } else {
                self.pos = save;
            }
        }
        self.skip_ws();
        if self.eat_word("fn") {
            Some(self.parse_function(is_pub, !top, attrs))
        } else {
            None
        }
    }

    /// Parse a function. The cursor sits right after the `fn` keyword.
    fn parse_function(&mut self, is_pub: bool, in_impl: bool, attrs: Vec<String>) -> Function {
        let line = self.line_of(
            self.pos
                .saturating_sub(2)
                .min(self.chars.len().saturating_sub(1)),
        );
        let name = self.ident().unwrap_or_else(|| {
            self.diagnostic(self.pos, "function without a name".to_string());
            "?".to_string()
        });

        // Generic parameters, for example fn foo<T>(...).
        self.skip_ws();
        if self.peek() == Some('<') {
            self.skip_angle_brackets();
        }

        // Parameter list.
        let mut params = Vec::new();
        let mut has_self = false;
        self.skip_ws();
        if self.eat_punct('(') {
            loop {
                self.skip_ws();
                if self.eof() || self.peek() == Some(')') {
                    break;
                }
                let raw = self.read_param_text();
                if raw.trim().is_empty() {
                    self.pos += 1; // stray comma
                    continue;
                }
                let p = raw.trim().to_string();
                if p == "self"
                    || p == "mut self"
                    || p.starts_with("self")
                    || (p.starts_with('&') && p.contains("self"))
                {
                    has_self = true;
                } else if p.starts_with('\'') {
                    // lifetime parameter, nothing to bind
                } else if let Some((pname, ty)) = split_param(&p) {
                    // `mut len` declares a mutable binding; the name is `len`.
                    let (pname, is_mut) = match pname.strip_prefix("mut ") {
                        Some(rest) => (rest.to_string(), true),
                        None => (pname, ty.starts_with("&mut")),
                    };
                    params.push(Param {
                        name: pname,
                        ty,
                        is_mut,
                    });
                } else {
                    self.diagnostic(self.pos, format!("unparsed parameter `{p}`"));
                }
                self.skip_ws();
                if self.eat_punct(',') {
                    continue;
                }
            }
            if !self.eat_punct(')') {
                self.diagnostic(self.pos, "parameter list without closing paren".to_string());
            }
        }

        // Optional where clause, then return type and clauses.
        self.skip_ws();
        if self.peek_word() == "where" {
            self.skip_where_clause();
        }

        let mut clauses = Vec::new();
        let mut ghost_params = Vec::new();
        let ret = self.parse_ret_and_clauses(&mut clauses, &mut ghost_params);

        // Body or trait declaration.
        self.skip_ws();
        if self.eat_punct(';') {
            // declaration without body, fine
        } else if self.peek() == Some('{') {
            self.skip_balanced_body();
        } else {
            self.diagnostic(self.pos, "function without body or semicolon".to_string());
        }

        Function {
            name,
            is_pub,
            attrs,
            params,
            ret,
            clauses,
            ghost_params,
            has_self,
            in_impl,
            line,
        }
    }

    /// Read one parameter's text up to the next top-level comma.
    fn read_param_text(&mut self) -> String {
        let mut s = String::new();
        let mut depth = 0i32;
        while !self.eof() {
            let c = self.peek().unwrap();
            match c {
                '<' | '[' | '(' => {
                    depth += 1;
                    s.push(c);
                    self.pos += 1;
                }
                '>' | ']' | ')' => {
                    if depth == 0 {
                        break; // the closing paren of the parameter list
                    }
                    depth -= 1;
                    s.push(c);
                    self.pos += 1;
                }
                ',' if depth == 0 => break,
                _ => {
                    s.push(c);
                    self.pos += 1;
                }
            }
        }
        s
    }

    /// Skip a `where` clause up to the next clause keyword or brace.
    fn skip_where_clause(&mut self) {
        while !self.eof() {
            let word = self.peek_word();
            if matches!(word.as_str(), "requires" | "ensures" | "always" | "ghost") {
                return;
            }
            if self.peek() == Some('{') {
                return;
            }
            self.pos += 1;
        }
    }

    /// Parse the return type and all contract clauses that follow the
    /// signature. Returns the raw return type text, or None.
    fn parse_ret_and_clauses(
        &mut self,
        clauses: &mut Vec<Clause>,
        ghost_params: &mut Vec<String>,
    ) -> Option<String> {
        let mut ret = String::new();
        let mut depth = 0i32;
        let mut ret_done = false;

        // Scan for the end of the return type: a clause keyword or a
        // body brace at depth zero.
        while !self.eof() {
            let c = self.peek().unwrap();
            match c {
                '<' | '[' | '(' => {
                    depth += 1;
                    ret.push(c);
                    self.pos += 1;
                }
                '>' | ']' | ')' => {
                    depth -= 1;
                    ret.push(c);
                    self.pos += 1;
                }
                '{' if depth <= 0 => {
                    ret_done = true;
                    break;
                }
                _ => {
                    if depth <= 0 {
                        let word = self.peek_word();
                        if matches!(word.as_str(), "requires" | "ensures" | "always" | "ghost") {
                            ret_done = true;
                            break;
                        }
                    }
                    ret.push(c);
                    self.pos += 1;
                }
            }
        }
        if !ret_done && self.eof() {
            self.diagnostic(self.pos, "signature without body".to_string());
        }

        let ret = ret.trim();
        // Strip the `->` arrow so the type text stands alone.
        let ret = match ret.strip_prefix("->") {
            Some(t) => t.trim(),
            None => ret,
        };
        let ret = if ret.is_empty() {
            None
        } else {
            Some(ret.to_string())
        };

        // Clause loop.
        loop {
            self.skip_ws();
            if self.eof() {
                break;
            }
            if self.peek_word() == "requires" {
                self.pos += "requires".len();
                clauses.push(self.parse_clause(ClauseKind::Requires));
            } else if self.peek_word() == "ensures" {
                self.pos += "ensures".len();
                clauses.push(self.parse_clause(ClauseKind::Ensures));
            } else if self.peek_word() == "always" {
                self.pos += "always".len();
                clauses.push(self.parse_clause(ClauseKind::Always));
            } else if self.peek_word() == "ghost" {
                self.pos += "ghost".len();
                self.skip_ws();
                if let Some(name) = self.ident() {
                    ghost_params.push(name);
                    // consume the `: { Type }` annotation
                    self.skip_ws();
                    if self.peek() == Some(':') {
                        self.pos += 1;
                        self.skip_ws();
                    }
                    if self.peek() == Some('{') {
                        let _ = self.capture_balanced_until('}');
                    }
                }
            } else {
                break;
            }
        }

        ret
    }

    /// Parse one clause. The cursor sits right after the kind keyword.
    fn parse_clause(&mut self, kind: ClauseKind) -> Clause {
        let line = self.line_of(self.pos);
        self.skip_ws();
        let mut name = None;
        if self.peek() != Some('{') {
            name = self.ident();
            if name.is_none() {
                self.diagnostic(
                    self.pos,
                    format!("{} clause without a name or brace", kind.as_str()),
                );
            }
        }
        self.skip_ws();
        let text = if self.peek() == Some('{') {
            self.capture_balanced_until('}').trim().to_string()
        } else {
            self.diagnostic(self.pos, "clause without braces".to_string());
            String::new()
        };
        Clause {
            kind,
            name,
            text,
            line,
        }
    }

    // -- low-level scanning --------------------------------------------

    /// At an opening bracket, consume the balanced group and return its
    /// inner text. Handles nested groups of the same kind, nested
    /// braces when closing on `}`, strings and char literals.
    fn capture_balanced_until(&mut self, close: char) -> String {
        let open = if close == ']' { '[' } else { '{' };
        let mut inner = String::new();
        let mut depth = 0i32;
        while !self.eof() {
            let c = self.peek().unwrap();
            if c == open {
                depth += 1;
                // Only nested opens belong to the inner text.
                if depth > 1 {
                    inner.push(c);
                }
                self.pos += 1;
                continue;
            }
            if c == close {
                if depth == 1 {
                    self.pos += 1;
                    return inner;
                }
                depth -= 1;
                inner.push(c);
                self.pos += 1;
                continue;
            }
            // Other brackets nest only when closing on a brace.
            if close == '}' && matches!(c, '{' | '[' | '(') {
                depth += 1;
                inner.push(c);
                self.pos += 1;
                continue;
            }
            if close == '}' && matches!(c, '}' | ']' | ')') {
                depth -= 1;
                inner.push(c);
                self.pos += 1;
                continue;
            }
            // Strings and char literals are copied verbatim.
            if c == '"' {
                inner.push(c);
                self.pos += 1;
                while !self.eof() {
                    let d = self.peek().unwrap();
                    inner.push(d);
                    self.pos += 1;
                    if d == '\\' && !self.eof() {
                        let e = self.peek().unwrap();
                        inner.push(e);
                        self.pos += 1;
                        continue;
                    }
                    if d == '"' {
                        break;
                    }
                }
                continue;
            }
            if c == '\'' {
                let end = after_quote(&self.chars, self.pos);
                for &ch in &self.chars[self.pos..end.min(self.chars.len())] {
                    inner.push(ch);
                }
                self.pos = end;
                continue;
            }
            inner.push(c);
            self.pos += 1;
        }
        self.diagnostic(self.pos, "unbalanced group".to_string());
        inner
    }

    /// Skip a function body: brace matching that understands strings,
    /// char literals, byte literals and loop labels.
    fn skip_balanced_body(&mut self) {
        let mut depth = 0i32;
        while !self.eof() {
            let c = self.peek().unwrap();
            match c {
                '"' => self.skip_string(),
                '\'' => self.skip_quote(),
                '{' => {
                    depth += 1;
                    self.pos += 1;
                }
                '}' => {
                    depth -= 1;
                    self.pos += 1;
                    if depth == 0 {
                        return;
                    }
                }
                _ => self.pos += 1,
            }
        }
        self.diagnostic(self.pos, "body without closing brace".to_string());
    }

    /// Skip a double-quoted string (covers byte strings too: the `b`
    /// prefix is just an identifier character before the quote).
    fn skip_string(&mut self) {
        self.pos += 1; // opening quote
        while !self.eof() {
            let c = self.peek().unwrap();
            self.pos += 1;
            if c == '\\' {
                if !self.eof() {
                    self.pos += 1; // escaped character
                }
                continue;
            }
            if c == '"' {
                return;
            }
        }
    }

    /// Skip what follows a single quote: a char literal (`'a'`,
    /// `'\n'`, `'}'`), a lifetime (`'a`) or a loop label (`'blocks:`).
    fn skip_quote(&mut self) {
        self.pos = after_quote(&self.chars, self.pos);
    }

    /// Skip a generic parameter list `<...>`.
    fn skip_angle_brackets(&mut self) {
        let mut depth = 0i32;
        while !self.eof() {
            let c = self.peek().unwrap();
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    self.pos += 1;
                    if depth == 0 {
                        return;
                    }
                    continue;
                }
                '\'' => {
                    self.skip_quote();
                    continue;
                }
                _ => {}
            }
            self.pos += 1;
        }
        self.diagnostic(self.pos, "generic parameters without closing >".to_string());
    }
}

/// Split `name: Type` at the first top-level colon. Returns None for
/// parameters without a colon.
fn split_param(p: &str) -> Option<(String, String)> {
    let mut depth = 0i32;
    for (i, c) in p.char_indices() {
        match c {
            '<' | '[' | '(' => depth += 1,
            '>' | ']' | ')' => depth -= 1,
            ':' if depth == 0 => {
                let name = p[..i].trim().to_string();
                let ty = p[i + 1..].trim().to_string();
                // strip lifetimes from the type text: &'a [u8] -> &[u8]
                let mut out = String::new();
                let mut chars = ty.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '\'' {
                        while chars
                            .peek()
                            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
                        {
                            chars.next();
                        }
                        continue;
                    }
                    out.push(c);
                }
                let ty = out.split_whitespace().collect::<Vec<_>>().join(" ");
                if name.is_empty() {
                    return None;
                }
                return Some((name, ty));
            }
            _ => {}
        }
    }
    None
}

/// Given a single quote at index `i`, return the index just past the
/// literal or name it starts: char literals (`'a'`, `'\n'`, `'}'`) are
/// consumed whole, lifetimes (`'a`) and labels (`'name:`) stop after
/// the word.
fn after_quote(chars: &[char], mut i: usize) -> usize {
    // chars[i] is the opening quote.
    i += 1;
    if i < chars.len() && chars[i] == '\\' {
        // escape literal: skip the escaped char and the closing quote
        i += 1;
        if i < chars.len() {
            i += 1;
        }
        if i < chars.len() && chars[i] == '\'' {
            i += 1;
        }
        return i;
    }
    if i + 1 < chars.len() && chars[i + 1] == '\'' {
        // single-char literal: 'X'
        return i + 2;
    }
    // lifetime or label: consume word chars only
    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
        i += 1;
    }
    i
}

/// Map an item keyword to a stable label, or "" when the word does not
/// start a skippable item.
fn static_item_kind(word: &str) -> &'static str {
    match word {
        "mod" => "mod",
        "use" => "use",
        "struct" => "struct",
        "enum" => "enum",
        "trait" => "trait",
        "type" => "type",
        "const" => "const",
        "static" => "static",
        "ghost" => "ghost",
        "extern" => "extern",
        "crate" => "crate",
        _ => "",
    }
}

/// Replace comments with spaces, keeping offsets and newlines stable.
/// String and char literals are respected so that `//` inside a string
/// is not treated as a comment.
fn strip_comments(source: &str) -> Vec<char> {
    let chars: Vec<char> = source.chars().collect();
    let mut out: Vec<char> = chars.clone();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '/' if i + 1 < chars.len() && chars[i + 1] == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    out[i] = ' ';
                    i += 1;
                }
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                let mut depth = 0;
                while i < chars.len() {
                    if i + 1 < chars.len() && chars[i] == '/' && chars[i + 1] == '*' {
                        depth += 1;
                        out[i] = ' ';
                        out[i + 1] = ' ';
                        i += 2;
                        continue;
                    }
                    if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '/' {
                        depth -= 1;
                        out[i] = ' ';
                        out[i + 1] = ' ';
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                    if chars[i] != '\n' {
                        out[i] = ' ';
                    }
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\\' {
                        i += 2;
                        continue;
                    }
                    if chars[i] == '"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            '\'' => {
                i = after_quote(&chars, i);
            }
            _ => i += 1,
        }
    }
    out
}

/// Structure a clause's token list into an expression. Returns the
/// expression and, on failure, a message plus the raw remaining text.
pub fn parse_clause_expr(text: &str) -> Result<Expr, (String, String)> {
    let toks = lexer::lex(text).map_err(|e| (e.message, text.to_string()))?;
    let mut p = ExprParser { toks, pos: 0 };
    let expr = p.parse_implies();
    p.skip_ws_toks();
    if p.pos < p.toks.len() {
        let rest: Vec<String> = p.toks[p.pos..]
            .iter()
            .map(|t| match t {
                Tok::Num(n) => n.to_string(),
                Tok::Ident(s) => s.clone(),
                Tok::Op(s) => s.to_string(),
                Tok::LParen => "(".into(),
                Tok::RParen => ")".into(),
                Tok::LBrack => "[".into(),
                Tok::RBrack => "]".into(),
                Tok::Comma => ",".into(),
                Tok::Colon => ":".into(),
            })
            .collect();
        return Err((
            format!("trailing tokens after expression: {}", rest.join(" ")),
            text.to_string(),
        ));
    }
    Ok(expr)
}

struct ExprParser {
    toks: Vec<Tok>,
    pos: usize,
}

impl ExprParser {
    fn skip_ws_toks(&mut self) {
        // whitespace is not tokenized; placeholder for symmetry
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    /// The operator at the cursor, if any, without double references.
    fn peek_op(&self) -> Option<&'static str> {
        match self.toks.get(self.pos) {
            Some(Tok::Op(op)) => Some(op),
            _ => None,
        }
    }

    fn starts_atom(&self) -> bool {
        matches!(
            self.peek(),
            Some(Tok::Num(_)) | Some(Tok::Ident(_)) | Some(Tok::LParen) | Some(Tok::LBrack)
        )
    }

    // implies := or_term ("→" or_term)*
    fn parse_implies(&mut self) -> Expr {
        let mut lhs = self.parse_or();
        loop {
            if !matches!(self.peek_op(), Some("→" | "=>")) {
                break;
            }
            self.pos += 1;
            let rhs = self.parse_or();
            lhs = Expr::Bin {
                op: BinOp::Imp,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        lhs
    }

    // or := and ("⊎" and)*
    fn parse_or(&mut self) -> Expr {
        let mut lhs = self.parse_and();
        loop {
            if !matches!(self.peek_op(), Some("⊎" | "||")) {
                break;
            }
            self.pos += 1;
            let rhs = self.parse_and();
            lhs = Expr::Bin {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        lhs
    }

    // and := cmp ("×" cmp)*
    fn parse_and(&mut self) -> Expr {
        let mut lhs = self.parse_cmp();
        loop {
            if !matches!(self.peek_op(), Some("×" | "&&")) {
                break;
            }
            self.pos += 1;
            let rhs = self.parse_cmp();
            lhs = Expr::Bin {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        lhs
    }

    // cmp := add (cmpop add)?  (non-associative in practice)
    fn parse_cmp(&mut self) -> Expr {
        let lhs = self.parse_add();
        let op = match self.peek_op() {
            Some("≡") | Some("==") => Some(BinOp::Eq),
            Some("≢") | Some("!=") => Some(BinOp::Ne),
            Some("≤") | Some("<=") => Some(BinOp::Le),
            Some("≥") | Some(">=") => Some(BinOp::Ge),
            Some("<") => Some(BinOp::Lt),
            Some(">") => Some(BinOp::Gt),
            _ => None,
        };
        match op {
            Some(op) => {
                self.pos += 1;
                let rhs = self.parse_add();
                Expr::Bin {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                }
            }
            None => lhs,
        }
    }

    // add := mul (("+"|"-") mul)*
    fn parse_add(&mut self) -> Expr {
        let mut lhs = self.parse_mul();
        loop {
            let op = match self.peek_op() {
                Some("+") => BinOp::Add,
                Some("-") => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul();
            lhs = Expr::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        lhs
    }

    // mul := pow (("*"|"/"|"%") pow)*
    fn parse_mul(&mut self) -> Expr {
        let mut lhs = self.parse_pow();
        loop {
            let op = match self.peek_op() {
                Some("*") => BinOp::Mul,
                Some("/") => BinOp::Div,
                Some("%") => BinOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_pow();
            lhs = Expr::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        lhs
    }

    // pow := unary ("^" pow)?  (right-associative, binds tighter than *)
    fn parse_pow(&mut self) -> Expr {
        let base = self.parse_unary();
        if self.peek_op() == Some("^") {
            self.pos += 1;
            let exp = self.parse_pow();
            return Expr::Bin {
                op: BinOp::Pow,
                lhs: Box::new(base),
                rhs: Box::new(exp),
            };
        }
        base
    }

    fn parse_unary(&mut self) -> Expr {
        if self.peek_op() == Some("!") {
            self.pos += 1;
            return Expr::Not(Box::new(self.parse_unary()));
        }
        self.parse_app()
    }

    // app := atom+ (juxtaposition is application)
    fn parse_app(&mut self) -> Expr {
        let mut atoms: Vec<Expr> = Vec::new();
        while self.starts_atom() {
            atoms.push(self.parse_atom());
        }
        match atoms.len() {
            0 => Expr::Unknown(String::new()),
            1 => atoms.remove(0),
            _ => {
                let head = atoms.remove(0);
                Expr::App {
                    head: Box::new(head),
                    args: atoms,
                }
            }
        }
    }

    fn parse_atom(&mut self) -> Expr {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Expr::Num(n)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                if name == "λ" {
                    Expr::Lambda
                } else if name == "true" {
                    Expr::BoolLit(true)
                } else if name == "false" {
                    Expr::BoolLit(false)
                } else {
                    Expr::Path(name)
                }
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let inner = self.parse_implies();
                if matches!(self.peek(), Some(Tok::RParen)) {
                    self.pos += 1;
                }
                Expr::Group(Box::new(inner))
            }
            Some(Tok::LBrack) => {
                self.pos += 1;
                let mut items = Vec::new();
                while !matches!(self.peek(), Some(Tok::RBrack) | None) {
                    let before = self.pos;
                    items.push(self.parse_implies());
                    if self.pos == before {
                        // No progress (stray token): consume it to keep
                        // the loop moving.
                        self.pos += 1;
                        continue;
                    }
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.pos += 1;
                    }
                }
                if matches!(self.peek(), Some(Tok::RBrack)) {
                    self.pos += 1;
                }
                Expr::List(items)
            }
            Some(Tok::Op(op)) => Expr::Unknown(op.to_string()),
            Some(Tok::RParen) | Some(Tok::RBrack) | Some(Tok::Comma) | Some(Tok::Colon) => {
                Expr::Unknown(String::new())
            }
            None => Expr::Unknown(String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_simple_function() {
        let src = r#"
// Copyright 2026 Anthropic PBC
#![total]

#[inline(always)]
pub fn load16(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
    ensures { specs.Loaded 2 result (drop at s.now) }
{
    let s = s.split_at(at).1;
    s[0] as u16 | (s[1] as u16) << 8
}
"#;
        let program = parse("test.rt", src);
        let fns: Vec<&Function> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(fns.len(), 1);
        let f = fns[0];
        assert_eq!(f.name, "load16");
        assert!(f.is_pub);
        // The inner #![total] is file-level and dropped; the outer
        // attribute is kept.
        assert_eq!(f.attrs, vec!["inline(always)".to_string()]);
        assert_eq!(f.params.len(), 2);
        assert_eq!(f.params[0].name, "s");
        assert_eq!(f.params[0].ty, "&[u8]");
        assert_eq!(f.params[1].name, "at");
        assert_eq!(f.ret.as_deref(), Some("u16"));
        assert_eq!(f.clauses.len(), 2);
        assert_eq!(f.clauses[0].kind, ClauseKind::Requires);
        assert_eq!(f.clauses[0].text, "at + 2 ≤ length s.now");
        assert_eq!(f.clauses[1].kind, ClauseKind::Ensures);
        assert!(program.diagnostics.is_empty(), "{:?}", program.diagnostics);
    }

    #[test]
    fn parses_named_clauses_and_ghost_params() {
        let src = r#"
pub fn halves(n: u8) -> (u8, u8)
    requires small { n < 100 }
    ensures sum { result.0 + result.1 ≡ n }
{
    (n / 2, n - n / 2)
}

pub fn below(value: u8) -> u8
    ghost limit: { ℕ }
    requires { value < limit }
    ensures { result < limit }
{
    value
}
"#;
        let program = parse("test.rt", src);
        let fns: Vec<&Function> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(fns[0].clauses[0].name.as_deref(), Some("small"));
        assert_eq!(fns[0].clauses[1].name.as_deref(), Some("sum"));
        assert_eq!(fns[1].ghost_params, vec!["limit".to_string()]);
        assert_eq!(fns[1].clauses.len(), 2);
    }

    #[test]
    fn skips_bodies_with_tricky_literals() {
        let src = r#"
fn tricky() -> u8 {
    let s = "{ not a block } and // not a comment";
    let c = '}';
    'labels: loop {
        let b = b'\x41';
        break;
    }
    0
}

fn after() -> u8 { 1 }
"#;
        let program = parse("test.rt", src);
        let fns: Vec<&Function> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(fns.len(), 2);
        assert_eq!(fns[1].name, "after");
    }

    #[test]
    fn parses_impl_blocks_and_flags_self() {
        let src = r#"
impl Blocks {
    pub fn room(&self) -> usize
        ensures { result ≡ self.now.room }
    {
        self.tokens.len() - self.count
    }

    fn helper(x: u8) -> u8 { x }
}
"#;
        let program = parse("test.rt", src);
        let fns: Vec<&Function> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(fns.len(), 2);
        assert!(fns[0].has_self);
        assert!(fns[0].in_impl);
        assert!(!fns[1].has_self);
        assert!(fns[1].in_impl);
    }

    #[test]
    fn parses_ghost_imports_and_always_clauses() {
        let src = r#"
#![never_panics]

ghost { from Rattle.cli.specs.Filter use Exits, OnCourse };

fn main() -> u8
    always io { Own (OnCourse specs.Compresses) io.log }
    ensures io { Exits (λ input stream. result ≡ 0) (all_calls io.log) result }
{
    0
}
"#;
        let program = parse("test.rt", src);
        let has_ghost_item = program
            .items
            .iter()
            .any(|i| matches!(i, Item::Other { kind: "ghost", .. }));
        assert!(has_ghost_item);
        let f = program
            .items
            .iter()
            .find_map(|i| match i {
                Item::Function(f) => Some(f.as_ref()),
                _ => None,
            })
            .unwrap();
        assert_eq!(f.clauses.len(), 2);
        assert_eq!(f.clauses[0].kind, ClauseKind::Always);
        assert_eq!(f.clauses[0].name.as_deref(), Some("io"));
        assert_eq!(f.clauses[1].name.as_deref(), Some("io"));
    }

    #[test]
    fn structures_clause_expressions() {
        // application without parentheses
        let e = parse_clause_expr("length s.now").unwrap();
        assert!(matches!(e, Expr::App { .. }));
        // implication with a grouped antecedent
        let e =
            parse_clause_expr("more ≡ 1 → specs.get_elem? self.old.input self.old.at ≡ Some byte")
                .unwrap();
        assert!(matches!(e, Expr::Bin { op: BinOp::Imp, .. }));
        // conjunction of parenthesized comparisons
        let e = parse_clause_expr("(0 < self.old.room) × (more ≤ 1)").unwrap();
        assert!(matches!(e, Expr::Bin { op: BinOp::And, .. }));
        // hex literals
        let e = parse_clause_expr("0 < 0x80_0000").unwrap();
        assert!(matches!(e, Expr::Bin { op: BinOp::Lt, .. }));
    }

    #[test]
    fn structures_exponentiation() {
        // From cargo-rattle's adder crate: a + b < 2 ^ 32
        let e = parse_clause_expr("a + b < 2 ^ 32").unwrap();
        // The comparison sits on top; its right side is a power.
        match &e {
            Expr::Bin {
                op: BinOp::Lt, rhs, ..
            } => {
                assert!(matches!(rhs.as_ref(), Expr::Bin { op: BinOp::Pow, .. }));
            }
            other => panic!("unexpected shape: {other:?}"),
        }
        // Right-associative: 2 ^ 3 ^ 2 parses as 2 ^ (3 ^ 2).
        let e = parse_clause_expr("2 ^ 3 ^ 2").unwrap();
        match &e {
            Expr::Bin {
                op: BinOp::Pow,
                rhs,
                ..
            } => {
                assert!(matches!(rhs.as_ref(), Expr::Bin { op: BinOp::Pow, .. }));
            }
            other => panic!("unexpected shape: {other:?}"),
        }
    }
}
