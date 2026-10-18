//! Abstract syntax tree for the SARFAR v0.1 grammar.
//!
//! The tree is what the checker, the temporary interpreter, and the formatter share.
//! It is not an intermediate representation for native code generation.

use crate::span::Span;

/// A whole source file: function declarations and exactly one `main` block.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Main(Main),
    Function(Function),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Main {
    /// Span of the `main` keyword.
    pub span: Span,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub ret: Type,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub name_span: Span,
    pub ty: Type,
    pub span: Span,
}

/// Types SARFAR can name. `Error` is an internal poison type used after a diagnostic.
///
/// `Ref` and `RefMut` are the v0.4 borrow types `&T` and `&mut T`. They are
/// second-class: the type checker only accepts them as a parameter type, so a
/// loan never outlives the call that created it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int,
    String,
    Bool,
    Array(Box<Type>),
    Ref(Box<Type>),
    RefMut(Box<Type>),
    Error,
}

impl Type {
    /// `int` and `bool` are copied. `string` and `[T]` are moved.
    pub fn is_copy(&self) -> bool {
        matches!(self, Type::Int | Type::Bool)
    }

    /// The type a value of this type reads as. A borrow reads as its referent.
    pub fn referent(&self) -> &Type {
        match self {
            Type::Ref(inner) | Type::RefMut(inner) => inner,
            other => other,
        }
    }

    pub fn is_ref(&self) -> bool {
        matches!(self, Type::Ref(_) | Type::RefMut(_))
    }

    /// True when a borrow type appears anywhere inside this type.
    pub fn contains_ref(&self) -> bool {
        match self {
            Type::Ref(_) | Type::RefMut(_) => true,
            Type::Array(inner) => inner.contains_ref(),
            _ => false,
        }
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Int => write!(f, "int"),
            Type::String => write!(f, "string"),
            Type::Bool => write!(f, "bool"),
            Type::Array(inner) => write!(f, "[{inner}]"),
            Type::Ref(inner) => write!(f, "&{inner}"),
            Type::RefMut(inner) => write!(f, "&mut {inner}"),
            Type::Error => write!(f, "<error>"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        mutable: bool,
        name: String,
        name_span: Span,
        ty: Option<Type>,
        init: Expr,
        span: Span,
    },
    Assign {
        name: String,
        name_span: Span,
        value: Expr,
        span: Span,
    },
    /// `name[i] = value`, or nested: `name[i][j] = value` (v0.8). `indexes`
    /// is left to right and never empty.
    IndexAssign {
        name: String,
        name_span: Span,
        indexes: Vec<Expr>,
        value: Expr,
        span: Span,
    },
    Echo {
        value: Expr,
        span: Span,
    },
    Return {
        value: Expr,
        span: Span,
    },
    If {
        cond: Expr,
        then_branch: Block,
        else_branch: Option<ElseBranch>,
        span: Span,
    },
    Repeat {
        count: Expr,
        body: Block,
        span: Span,
    },
    For {
        name: String,
        name_span: Span,
        iter: Expr,
        body: Block,
        span: Span,
    },
    Expr {
        expr: Expr,
        span: Span,
    },
    /// A bare `{ ... }`. Its bindings, and any borrow stored in them, end at `}`.
    Block {
        body: Block,
        span: Span,
    },
    /// `while cond { ... }` (v0.11). `cond` is checked before every iteration.
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    /// `break`: leave the innermost loop (v0.11).
    Break {
        span: Span,
    },
    /// `continue`: start the next iteration of the innermost loop (v0.11).
    Continue {
        span: Span,
    },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Let { span, .. }
            | Stmt::Assign { span, .. }
            | Stmt::IndexAssign { span, .. }
            | Stmt::Echo { span, .. }
            | Stmt::Return { span, .. }
            | Stmt::If { span, .. }
            | Stmt::Repeat { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Expr { span, .. }
            | Stmt::Block { span, .. }
            | Stmt::While { span, .. }
            | Stmt::Break { span }
            | Stmt::Continue { span } => *span,
        }
    }
}

/// `else` is either a block or an `else if`.
#[derive(Debug, Clone, PartialEq)]
pub enum ElseBranch {
    Block(Block),
    If(Box<Stmt>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int {
        value: i64,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    Str {
        parts: Vec<StrPart>,
        span: Span,
    },
    Name {
        name: String,
        span: Span,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    Index {
        recv: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Array {
        elems: Vec<Expr>,
        span: Span,
    },
    /// Deep copy. The operand is read, not moved.
    Clone {
        expr: Box<Expr>,
        span: Span,
    },
    /// `&expr` or `&mut expr`. Only legal as a call argument or a `for` source,
    /// and only on a name. The type checker enforces both.
    Borrow {
        mutable: bool,
        expr: Box<Expr>,
        span: Span,
    },
    /// Placeholder produced when parsing fails. Never executed.
    Error {
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Int { span, .. }
            | Expr::Bool { span, .. }
            | Expr::Str { span, .. }
            | Expr::Name { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Index { span, .. }
            | Expr::Array { span, .. }
            | Expr::Clone { span, .. }
            | Expr::Borrow { span, .. }
            | Expr::Error { span } => *span,
        }
    }
}

/// Built-in functions. A user function with the same name takes precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    /// `len(x)`: elements of an array or Unicode scalars of a string (v0.8).
    Len,
    /// `push(&mut xs, v)`: append `v`, return the new length (v0.10).
    Push,
    /// `pop(&mut xs)`: remove and return the last element (v0.10).
    Pop,
    /// `contains(xs, v)`: whether `v == x` for some element (v0.10).
    Contains,
    /// `slice(x, start, end)`: copy of elements or scalars `start..end` (v0.10).
    Slice,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Builtin> {
        match name {
            "len" => Some(Builtin::Len),
            "push" => Some(Builtin::Push),
            "pop" => Some(Builtin::Pop),
            "contains" => Some(Builtin::Contains),
            "slice" => Some(Builtin::Slice),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Len => "len",
            Builtin::Push => "push",
            Builtin::Pop => "pop",
            Builtin::Contains => "contains",
            Builtin::Slice => "slice",
        }
    }

    pub fn arity(self) -> usize {
        match self {
            Builtin::Len | Builtin::Pop => 1,
            Builtin::Push | Builtin::Contains => 2,
            Builtin::Slice => 3,
        }
    }

    /// Built-ins that only read their arguments. The others take `&mut` first,
    /// so the borrow rules apply to them like to any call.
    pub fn reads_only(self) -> bool {
        matches!(self, Builtin::Len | Builtin::Contains | Builtin::Slice)
    }
}

/// Names of the functions declared in `program`.
pub fn user_functions(program: &Program) -> std::collections::HashSet<String> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(f.name.clone()),
            Item::Main(_) => None,
        })
        .collect()
}

/// The built-in a call targets, unless a user function with that name exists.
pub fn builtin_target(
    callee: &Expr,
    user_fns: &std::collections::HashSet<String>,
) -> Option<Builtin> {
    match callee {
        Expr::Name { name, .. } if !user_fns.contains(name) => Builtin::from_name(name),
        _ => None,
    }
}

/// A borrowable place: a name, or a name followed by indexes (`grid[r][c]`).
/// Returns the root name, its span, and the index expressions left to right.
pub fn place_parts(expr: &Expr) -> Option<(&str, Span, Vec<&Expr>)> {
    match expr {
        Expr::Name { name, span } => Some((name, *span, Vec::new())),
        Expr::Index { recv, index, .. } => {
            let (name, span, mut indexes) = place_parts(recv)?;
            indexes.push(index);
            Some((name, span, indexes))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    And,
    Or,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Eq => "==",
            BinOp::NotEq => "!=",
            BinOp::Lt => "<",
            BinOp::LtEq => "<=",
            BinOp::Gt => ">",
            BinOp::GtEq => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }

    /// Higher binds tighter. Used by the formatter to reinsert parentheses.
    pub fn precedence(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Eq | BinOp::NotEq => 3,
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => 4,
            BinOp::Add | BinOp::Sub => 5,
            BinOp::Mul | BinOp::Div | BinOp::Rem => 6,
        }
    }
}
