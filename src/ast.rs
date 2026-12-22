//! AST for parsed Rattle (`.rt`) source.
//!
//! The parser only keeps what the boundary checks need: function
//! signatures with their contract clauses, and the clause expressions.
//! Everything else in a file (modules, uses, structs, bodies) is skipped
//! and recorded as [`Item::Other`] so that reports can say what was seen.

/// A whole parsed file.
#[derive(Debug, Clone)]
pub struct Program {
    /// File name as given to the parser, kept for reports and JSON.
    pub file_name: String,
    /// Top-level items in source order.
    pub items: Vec<Item>,
    /// Non-fatal problems found while parsing. Parsing is lenient: a
    /// malformed clause degrades to an unknown expression, it never
    /// aborts the file.
    pub diagnostics: Vec<Diagnostic>,
}

/// A non-fatal parse problem, with a 1-based source line.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub line: usize,
    pub message: String,
}

/// A top-level item.
#[derive(Debug, Clone)]
pub enum Item {
    Function(Box<Function>),
    /// Anything the parser skips: `mod`, `use`, `struct`, `ghost`
    /// imports, inner attributes, and so on.
    Other {
        kind: &'static str,
        line: usize,
    },
}

/// A function signature with its contract clauses.
#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub is_pub: bool,
    /// Attributes attached to the function, without the `#[...]`
    /// brackets, for example `total` or `inline(always)`.
    pub attrs: Vec<String>,
    pub params: Vec<Param>,
    /// Raw return type text, for example `u16` or `(u8, u8)`.
    pub ret: Option<String>,
    pub clauses: Vec<Clause>,
    /// Names declared with `ghost name: { Type }` in the signature.
    /// Clauses that mention them cannot be checked at runtime.
    pub ghost_params: Vec<String>,
    /// True when the first parameter is `self`, `&self` or `&mut self`.
    pub has_self: bool,
    /// True when the function was found inside an `impl` block.
    pub in_impl: bool,
    /// 1-based source line of the `fn` keyword.
    pub line: usize,
}

/// One function parameter.
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    /// Raw type text with lifetimes stripped, for example `&[u8]`.
    pub ty: String,
    /// True for `&mut` parameters.
    pub is_mut: bool,
}

/// Which kind of contract clause this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClauseKind {
    Requires,
    Ensures,
    /// `always io { ... }` and friends: statements about system calls.
    Always,
}

impl ClauseKind {
    /// Lower-case name used in reports and generated comments.
    pub fn as_str(self) -> &'static str {
        match self {
            ClauseKind::Requires => "requires",
            ClauseKind::Ensures => "ensures",
            ClauseKind::Always => "always",
        }
    }
}

/// One `requires` or `ensures` clause.
#[derive(Debug, Clone)]
pub struct Clause {
    pub kind: ClauseKind,
    /// Clause name when written as `requires room { ... }`.
    pub name: Option<String>,
    /// Raw text inside the braces, trimmed.
    pub text: String,
    /// 1-based source line.
    pub line: usize,
}

/// A contract expression, in the subset that the parser structures.
/// Anything it cannot structure becomes [`Expr::Unknown`] with the raw
/// text, so that classification can report why.
#[derive(Debug, Clone)]
pub enum Expr {
    /// Integer literal, decimal or hex.
    Num(i128),
    BoolLit(bool),
    /// A name or path, possibly with dotted segments: `at`, `s.now`,
    /// `result.0`, `specs.Loaded`, `get_elem?`.
    Path(String),
    /// Application without parentheses: `length s.now`,
    /// `specs.deflate_bound (length input.now)`.
    App {
        head: Box<Expr>,
        args: Vec<Expr>,
    },
    Bin {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Not(Box<Expr>),
    /// `( ... )`, kept so that generated code can parenthesize.
    Group(Box<Expr>),
    List(Vec<Expr>),
    /// A `λ ...` term. Never checked in v0.
    Lambda,
    /// A fragment that could not be structured, kept as raw text.
    Unknown(String),
}

/// Binary operators, with both the unicode and the ASCII spellings
/// normalized to one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    /// `^`, exponentiation
    Pow,
    /// `×` or `&&`
    And,
    /// `⊎` or `||`
    Or,
    /// `→` or `=>`
    Imp,
}

impl BinOp {
    /// Symbol used when rendering expressions back to text.
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Eq => "≡",
            BinOp::Ne => "≢",
            BinOp::Lt => "<",
            BinOp::Le => "≤",
            BinOp::Gt => ">",
            BinOp::Ge => "≥",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "^",
            BinOp::And => "×",
            BinOp::Or => "⊎",
            BinOp::Imp => "→",
        }
    }
}
