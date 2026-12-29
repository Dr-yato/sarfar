//! Abstract syntax tree for the SARFAR grammar.
//!
//! The tree is what the checker, the temporary interpreter, and the formatter share.
//! It is not an intermediate representation for native code generation.

use crate::span::Span;

/// A whole source file: struct and function declarations and exactly one `main` block.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Main(Main),
    Function(Function),
    /// `struct Name { field: type, ... }` (v0.12).
    Struct(StructDecl),
    /// `enum Name { Variant(field: type, ...), Bare, ... }` (v0.13).
    Enum(EnumDecl),
    /// `impl Type { functions }` (v0.14). The type checker rewrites these into
    /// plain functions named `Type.name`, so later passes never see them.
    Impl(ImplBlock),
    /// `trait Name { method(self: &Self) -> T ... }` (v0.23). The type
    /// checker drops it after checking; later passes never see it.
    Trait(TraitDecl),
    /// `import "file.sfr"` (v0.20), or `import "file.sfr" as name` (v0.53).
    /// Loading replaces it with that file's items, so later passes never
    /// see it.
    Import(ImportDecl),
    /// `test "name" { ... }` (v0.24): a block that `sarfar test` runs on its
    /// own, like a small `main`. `check` and `run` check it but never run it.
    Test(TestDecl),
    /// `const NAME := expr` (v0.36): a value known before the program runs.
    Const(ConstDecl),
    /// `@allow(read)`, `@allow(write: "out/")` (v0.52): file access the
    /// code of this file uses; `@allow(env: "HOME")` (v0.67), the
    /// environment variables it reads. Only `crate::capabilities` reads it; the
    /// other passes step over it.
    Allow(AllowDecl),
}

/// What an `@allow` declaration lets a program do (v0.52).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AllowKind {
    /// `read`: `read_file`.
    Read,
    /// `write`: `write_file`.
    Write,
    /// `env` (v0.67): `env`, the environment variables of the process.
    Env,
    /// `args`: `args()`, the program's arguments. Needed only under
    /// strict mode; nothing grants it, since whoever runs the program
    /// passes the arguments.
    Args,
    /// `stdin`: `read_line()`, standard input. As `args`.
    Stdin,
    /// `db_read` (v0.86): `db_query` and the other built-ins of databases,
    /// in transactions that only read. It always names the database.
    DbRead,
    /// `db_write` (v0.86): the same, in transactions that write too.
    DbWrite,
    /// `reveal` (v0.76): the file may take a secret value out with
    /// `reveal(s)`. Not a capability the run grants: a mark a reviewer
    /// reads at the top of the file, required of every file that calls
    /// `reveal`, whether or not the program declares anything else.
    Reveal,
}

impl AllowKind {
    /// Every kind a run grants, in the order they are reported.
    pub const ALL: [AllowKind; 3] = [AllowKind::Read, AllowKind::Write, AllowKind::Env];

    /// Every kind that may be written, `reveal` (v0.76) last.
    pub const WRITTEN: [AllowKind; 8] = [
        AllowKind::Read,
        AllowKind::Write,
        AllowKind::Env,
        AllowKind::DbRead,
        AllowKind::DbWrite,
        AllowKind::Args,
        AllowKind::Stdin,
        AllowKind::Reveal,
    ];

    /// The word written in the declaration: `read`, `write`, `env`,
    /// `args`, `stdin`, or `reveal`.
    pub fn name(self) -> &'static str {
        match self {
            AllowKind::Read => "read",
            AllowKind::Write => "write",
            AllowKind::Env => "env",
            AllowKind::Args => "args",
            AllowKind::Stdin => "stdin",
            AllowKind::DbRead => "db_read",
            AllowKind::DbWrite => "db_write",
            AllowKind::Reveal => "reveal",
        }
    }

    /// The kind a word names.
    pub fn from_name(name: &str) -> Option<AllowKind> {
        AllowKind::WRITTEN
            .into_iter()
            .find(|kind| kind.name() == name)
    }

    /// The built-in that needs it.
    pub fn builtin(self) -> Builtin {
        match self {
            AllowKind::Read => Builtin::ReadFile,
            AllowKind::Write => Builtin::WriteFile,
            AllowKind::Env => Builtin::Env,
            AllowKind::Args => Builtin::Args,
            AllowKind::Stdin => Builtin::ReadLine,
            AllowKind::DbRead => Builtin::DbQuery,
            AllowKind::DbWrite => Builtin::DbExecute,
            AllowKind::Reveal => Builtin::Reveal,
        }
    }

    /// The name of that built-in.
    pub fn function(self) -> &'static str {
        match self {
            AllowKind::Read => "read_file",
            AllowKind::Write => "write_file",
            AllowKind::Env => "env",
            AllowKind::Args => "args",
            AllowKind::Stdin => "read_line",
            AllowKind::DbRead => "db_query",
            AllowKind::DbWrite => "db_execute",
            AllowKind::Reveal => "reveal",
        }
    }

    /// The `sarfar run` flag that grants it. `args` and `stdin` have none:
    /// they are what the command line and standard input give; `reveal`
    /// is never granted.
    pub fn flag(self) -> &'static str {
        match self {
            AllowKind::Read => "--allow-read",
            AllowKind::Write => "--allow-write",
            AllowKind::Env => "--allow-env",
            AllowKind::DbRead => "--allow-db-read",
            AllowKind::DbWrite => "--allow-db-write",
            AllowKind::Args | AllowKind::Stdin | AllowKind::Reveal => "",
        }
    }

    /// The `sarfar mcp` argument that grants it; none for `args`, `stdin`,
    /// and `reveal`, nor for a database, which a tool call cannot grant.
    pub fn mcp_argument(self) -> &'static str {
        match self {
            AllowKind::Read => "allow_read",
            AllowKind::Write => "allow_write",
            AllowKind::Env => "allow_env",
            AllowKind::DbRead
            | AllowKind::DbWrite
            | AllowKind::Args
            | AllowKind::Stdin
            | AllowKind::Reveal => "",
        }
    }

    /// What its argument names, as a placeholder in advice: `DIR` for a
    /// file kind, `NAME` for `env` (v0.67).
    pub fn placeholder(self) -> &'static str {
        match self {
            AllowKind::Read | AllowKind::Write => "DIR",
            AllowKind::Env => "NAME",
            AllowKind::DbRead | AllowKind::DbWrite => "NAME=URL",
            AllowKind::Args | AllowKind::Stdin | AllowKind::Reveal => "",
        }
    }

    /// Whether its argument is a directory (`read`, `write`) rather than
    /// the name of a variable (`env`) or nothing.
    pub fn takes_dir(self) -> bool {
        matches!(self, AllowKind::Read | AllowKind::Write)
    }

    /// Whether it may name something after a `:`: `args`, `stdin`, and
    /// `reveal` take nothing.
    pub fn takes_value(self) -> bool {
        !matches!(self, AllowKind::Args | AllowKind::Stdin | AllowKind::Reveal)
    }

    /// Whether a call of its built-in needs the declaration only under
    /// strict mode: `args` and `stdin`, which programs used without
    /// declarations before strict mode existed.
    pub fn strict_only(self) -> bool {
        matches!(self, AllowKind::Args | AllowKind::Stdin)
    }

    /// Whether it is a capability declaration of v0.52's rules (`read`,
    /// `write`, `env`, `args`, `stdin`), as opposed to `reveal` (v0.76),
    /// which only marks the file, and to the databases (v0.86), which have
    /// rules of their own.
    pub fn is_granted(self) -> bool {
        !matches!(self, AllowKind::Reveal) && !self.is_database()
    }

    /// `db_read` and `db_write` (v0.86).
    pub fn is_database(self) -> bool {
        matches!(self, AllowKind::DbRead | AllowKind::DbWrite)
    }
}

/// `@allow(kind)` or `@allow(kind: "dir")` (v0.52), a top-level item, or
/// `@allow(env: "NAME")` (v0.67).
#[derive(Debug, Clone, PartialEq)]
pub struct AllowDecl {
    pub kind: AllowKind,
    pub kind_span: Span,
    /// The directory, as written (escapes resolved), and the span of its
    /// string; for `env`, the variable's name. `None` for a bare
    /// declaration.
    pub dir: Option<(String, Span)>,
    /// From `@` through `)`.
    pub span: Span,
}

impl AllowDecl {
    /// The declaration as the formatter writes it: `@allow(read: "data/")`.
    pub fn text(&self) -> String {
        match &self.dir {
            Some((dir, _)) => format!(
                "@allow({}: \"{}\")",
                self.kind.name(),
                crate::pretty::escape_source(dir)
            ),
            None => format!("@allow({})", self.kind.name()),
        }
    }
}

/// A top-level constant (v0.36). Its initializer is a constant expression:
/// literals, other constants, operators, interpolation, and arrays,
/// tuples, maps, structs, and variants built from them.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub name: String,
    pub name_span: Span,
    pub ty: Option<Type>,
    pub init: Expr,
    pub span: Span,
    /// `pub const` (v0.53): usable through an import alias.
    pub public: bool,
}

/// The start of every [`const_slot`].
pub const CONST_PREFIX: &str = "$const.";

/// The interpreter slot that holds constant `name`. `$` cannot start a
/// SARFAR name, so no local can shadow it at run time.
pub fn const_slot(name: &str) -> String {
    format!("{CONST_PREFIX}{name}")
}

/// A named test. Its body is checked and run like `main`'s.
#[derive(Debug, Clone, PartialEq)]
pub struct TestDecl {
    pub name: String,
    pub name_span: Span,
    pub body: Block,
    /// From `test` through the name.
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    /// As written, relative to the importing file's directory.
    pub path: String,
    pub span: Span,
    /// `as name` (v0.53): the file's items stay out of the importer's
    /// namespace and are reached as `name.item`. `None` is the v0.20
    /// import, whose items join the program's one shared namespace.
    pub alias: Option<(String, Span)>,
    /// `(area, Circle as Disc)` (v0.60): the `pub` items of the file that
    /// become names of the importing file, each under its own name or the
    /// one after `as`. `None` without a list.
    pub names: Option<Vec<ImportName>>,
    /// `pub import "inner.sfr" (area)` (v0.60): the listed names are also
    /// `pub` items of the importing file, a re-export.
    pub public: bool,
}

impl ImportDecl {
    /// The import as the formatter writes it, on one line:
    /// `pub import "geo/shapes.sfr" as shapes (area, Circle as Disc)`.
    pub fn text(&self) -> String {
        let mut out = format!(
            "{}import \"{}\"",
            if self.public { "pub " } else { "" },
            crate::pretty::escape_source(&self.path)
        );
        if let Some((alias, _)) = &self.alias {
            out.push_str(&format!(" as {alias}"));
        }
        if let Some(names) = &self.names {
            let listed: Vec<String> = names.iter().map(ImportName::text).collect();
            out.push_str(&format!(" ({})", listed.join(", ")));
        }
        out
    }
}

/// One name in the list of an import (v0.60): `area`, or `area as a`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportName {
    /// The item's name in the imported file.
    pub name: String,
    pub span: Span,
    /// `as other`: the name it has in the importing file.
    pub rename: Option<(String, Span)>,
}

impl ImportName {
    /// The name the importing file uses, and where it is written.
    pub fn local(&self) -> (&str, Span) {
        match &self.rename {
            Some((name, span)) => (name, *span),
            None => (&self.name, self.span),
        }
    }

    fn text(&self) -> String {
        match &self.rename {
            Some((rename, _)) => format!("{} as {rename}", self.name),
            None => self.name.clone(),
        }
    }
}

/// A set of method signatures a type can implement (v0.23). Every method
/// takes `self` first, typed `Self`, `&Self`, or `&mut Self`, and has no body.
#[derive(Debug, Clone, PartialEq)]
pub struct TraitDecl {
    pub name: String,
    pub name_span: Span,
    pub methods: Vec<TraitMethod>,
    pub span: Span,
    /// `pub trait` (v0.53): usable through an import alias.
    pub public: bool,
}

/// One method signature in a trait, with a default body when it has one
/// (v0.29). An `impl` of the trait may leave out a method with a default.
#[derive(Debug, Clone, PartialEq)]
pub struct TraitMethod {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub ret: Type,
    /// `requires` and `ensures` clauses (v0.74), which every `impl` of the
    /// method inherits.
    pub contracts: Vec<Contract>,
    pub body: Option<Block>,
    pub span: Span,
}

/// Which rule a [`Contract`] states (v0.74).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContractKind {
    /// `requires cond`: holds when the function is called.
    Requires,
    /// `ensures cond`: holds for the value the function returns.
    Ensures,
    /// `invariant cond`: holds for every value of the struct.
    Invariant,
}

impl ContractKind {
    /// The word written in source.
    pub fn word(self) -> &'static str {
        match self {
            ContractKind::Requires => "requires",
            ContractKind::Ensures => "ensures",
            ContractKind::Invariant => "invariant",
        }
    }
}

/// The name of the returned value inside an `ensures` clause (v0.74).
pub const RESULT: &str = "result";

/// One clause of a contract (v0.74): `requires cond` or `ensures cond`
/// between a function's return type and its body, or `invariant cond`
/// after a struct's fields. `cond` is a `bool` expression that only reads.
/// The words are contextual: anywhere else they are ordinary names.
#[derive(Debug, Clone, PartialEq)]
pub struct Contract {
    pub kind: ContractKind,
    /// The span of the word `requires`, `ensures`, or `invariant`.
    pub word_span: Span,
    pub cond: Expr,
    /// The condition as the formatter writes it, on one line, kept from the parse: the
    /// type checker's rewrite of `cond` spells out method calls and
    /// closure types, and a message shows the rule as its author wrote it.
    pub source: String,
    /// From the word through the condition.
    pub span: Span,
    /// The trait whose method declares the clause, in an `impl` method
    /// that inherits it. Only lowering sets it; the parser leaves `None`.
    pub inherited: Option<String>,
}

impl Contract {
    /// The clause as the formatter writes it: `ensures sum(result) == total`.
    pub fn text(&self) -> String {
        format!("{} {}", self.kind.word(), self.source)
    }
}

/// `T: Trait` in a function's type parameters (v0.23). `T: A + B` is two
/// bounds. The trait may be written `alias.Trait` (v0.53) until loading
/// resolves it.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub param: String,
    pub trait_name: String,
    pub span: Span,
}

/// Functions attached to a struct or enum. One whose first parameter is
/// `self: T`, `self: &T`, or `self: &mut T` is a method, called `value.name()`;
/// any other is an associated function, called `T.name()`. With
/// `trait_name` set (`impl Trait for T`, v0.23) the block implements that
/// trait for `T`. Either name may be written `alias.Name` (v0.53) until
/// loading resolves it.
#[derive(Debug, Clone, PartialEq)]
pub struct ImplBlock {
    pub trait_name: Option<(String, Span)>,
    pub type_name: String,
    pub type_span: Span,
    pub methods: Vec<Function>,
    pub span: Span,
}

/// How a method or associated function is named once it is a plain function.
/// The prefix of the callee of a method called on a `dyn` value (v0.56)
/// in the program the interpreter runs: `<dyn>.area` calls `area` of the
/// receiver's own type, found when the call runs. No name can start so.
pub const DYN_CALL: &str = "<dyn>.";

pub fn method_key(type_name: &str, method: &str) -> String {
    format!("{type_name}.{method}")
}

/// A tagged union. Each variant has its own named fields, possibly none.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub name_span: Span,
    /// `enum Option[T]` (v0.16): names of the type parameters.
    pub type_params: Vec<(String, Span)>,
    pub variants: Vec<VariantDecl>,
    pub span: Span,
    /// `pub enum` (v0.53): usable through an import alias.
    pub public: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariantDecl {
    pub name: String,
    pub name_span: Span,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

/// A named record type. Fields are kept in declaration order, which is also
/// the order `echo` prints them in.
#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub name_span: Span,
    /// `struct Pair[A, B]` (v0.16): names of the type parameters.
    pub type_params: Vec<(String, Span)>,
    pub fields: Vec<FieldDecl>,
    /// `invariant cond` clauses after the fields (v0.74): checked whenever
    /// a value of the struct is built and after one of its fields is
    /// assigned.
    pub invariants: Vec<Contract>,
    pub span: Span,
    /// `pub struct` (v0.53): usable through an import alias, with all its
    /// fields.
    pub public: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub name_span: Span,
    pub ty: Type,
    /// `field: type := value` in a struct (v0.41): the value a literal
    /// gets when it leaves the field out. A constant expression.
    pub default: Option<Expr>,
    pub span: Span,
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
    /// `first[T](...)` (v0.16): names of the type parameters.
    pub type_params: Vec<(String, Span)>,
    /// `first[T: Trait](...)` (v0.23): the traits a type parameter must implement.
    pub bounds: Vec<Bound>,
    pub params: Vec<Param>,
    /// The type after `->`, or [`Type::nothing`] for a function declared
    /// without one (v0.72).
    pub ret: Type,
    /// `requires` and `ensures` clauses between the return type and the
    /// body (v0.74), in the order written.
    pub contracts: Vec<Contract>,
    pub body: Block,
    pub span: Span,
    /// `pub name(...)` (v0.53): a top-level function usable through an
    /// import alias. Always false for a method.
    pub public: bool,
    /// `@entry` on the line before (v0.78): the span of the mark.
    /// A host may call the function with JSON arguments (`sarfar call`,
    /// the `sarfar_call` tool); nothing else can be called that way.
    /// Always `None` for a method.
    pub entry: Option<Span>,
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
    /// A 64-bit binary floating-point number that is always finite (v0.26).
    Float,
    /// An exact base-10 number with up to 18 places (v0.30).
    Decimal,
    /// An exact amount in one currency of a fixed table (v0.46). Written
    /// `money`, a built-in type name that is not a reserved word.
    ///
    /// `money[EUR]` (v0.75) carries the currency's code, one of
    /// [`crate::money::CURRENCIES`]: every value of that type is in that
    /// currency. Plain `money`, `None` here, is an amount whose currency is
    /// known only while the program runs. Two types with different codes,
    /// or one with a code and one without, are different types: `==` on
    /// types never lets one stand for the other. Where one may flow into
    /// the other is decided in one place, `types::currency`.
    Money(Option<&'static str>),
    /// A calendar day, 0001-01-01 to 9999-12-31 (v0.73). Written `date`, a
    /// built-in type name that is not a reserved word. Copied, like an
    /// `int`.
    Date,
    String,
    Bool,
    Array(Box<Type>),
    Ref(Box<Type>),
    RefMut(Box<Type>),
    /// A type written by name in source, with any type arguments
    /// (`Pair[int, string]`). The parser cannot tell a struct from an enum or a
    /// type parameter; the type checker resolves it, or reports `SFR-E0039`.
    /// `shapes.Circle` (v0.53) names a type through an import alias; loading
    /// replaces it with the type's name in the program.
    Named(String, Vec<Type>),
    /// A declared struct (v0.12) and its type arguments (v0.16).
    Struct(String, Vec<Type>),
    /// A declared enum (v0.13) and its type arguments (v0.16).
    Enum(String, Vec<Type>),
    /// `Map[K, V]` (v0.19): keys are `int` or `string`, kept in sorted order.
    Map(Box<Type>, Box<Type>),
    /// `Set[T]` (v0.38): `int` or `string` values, kept in sorted order.
    Set(Box<Type>),
    /// A type parameter inside the generic item that declares it (v0.16).
    /// Nothing is known about it, so values of it are moved, never copied.
    Param(String),
    /// `fn(int, &[string]) -> bool` (v0.25): a function value. A parameter
    /// may be a whole borrow; the result never is.
    Fn(Vec<Type>, Box<Type>),
    /// `(int, string)` (v0.32): two or more values of any types. Moved,
    /// like a struct.
    Tuple(Vec<Type>),
    /// `dyn Shape` or `dyn Shape + Named` (v0.56): a value of any type that
    /// implements every trait named, which a method call dispatches on
    /// while the program runs. Written as the traits are written; the type
    /// checker resolves them and keeps them sorted, so `dyn B + A` and
    /// `dyn A + B` are one type. Moved, never copied, whatever is inside.
    Dyn(Vec<String>),
    /// `range` (v0.58): the value of `a..b` or `a..=b`, with a step.
    /// Written `range`, a built-in type name that is not a reserved word.
    /// Copied, like an `int`.
    Range,
    /// `secret[T]` (v0.76): a `T` that no display, text built-in,
    /// operator other than `==` and `!=`, or write can read. A value
    /// enters with `secret(v)` or `env_secret(name)` and leaves only
    /// through `reveal(s)`, which its file must declare with
    /// `@allow(reveal)`, or partly through `mask(s, keep)`. Copied when `T`
    /// is. Two secret types are equal only when their `T`s are, with no
    /// currency widening inside (see `crate::secrets`).
    Secret(Box<Type>),
    Error,
}

/// The fields of a `range` (v0.58), `r.start`, `r.end`, and `r.step`: all
/// `int`s, and read-only.
pub const RANGE_FIELDS: [&str; 3] = ["start", "end", "step"];

impl Type {
    /// `int`, `float` (v0.26), `decimal` (v0.30), `money` (v0.46), `bool`,
    /// `string` (v0.68), `range` (v0.58), `date` (v0.73), and function
    /// values (v0.25) are
    /// copied. `[T]`, maps, sets, tuples, structs, enums, and `dyn` values
    /// are moved, whatever they hold. The prelude's `Rounding` and
    /// `Leftover` (v0.70) are the exception among enums: each value is one of
    /// a few names and holds nothing, so they are copied like a `bool`.
    pub fn is_copy(&self) -> bool {
        match self {
            Type::Int
            | Type::String
            | Type::Float
            | Type::Decimal
            | Type::Money(_)
            | Type::Date
            | Type::Bool
            | Type::Range
            | Type::Fn(..) => true,
            // v0.76: a secret is copied when what it holds is.
            Type::Secret(inner) => inner.is_copy(),
            Type::Enum(name, args) => args.is_empty() && is_rounding_enum(name),
            // `money` as written, before the type checker resolves it: no
            // declared type can have that name (v0.46), nor `date` (v0.73).
            // The same for `Rounding`, `Leftover`, `MonthEnd`, and
            // `DayCount`: a program cannot declare them, and a file reached
            // through an import alias that does has its own named
            // `alias.Rounding`.
            // `money[EUR]` (v0.75) is `money` with one argument, and copied
            // like it.
            Type::Named(name, args) => {
                name == "money"
                    || (args.is_empty() && (name == "date" || is_rounding_enum(name)))
                    || (name == "secret" && args.len() == 1 && args[0].is_copy())
            }
            _ => false,
        }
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

    /// True when a borrow type appears anywhere inside this type. A borrow
    /// parameter of a function type does not count: a function value holds
    /// no loan, it only takes one while it is called.
    pub fn contains_ref(&self) -> bool {
        match self {
            Type::Ref(_) | Type::RefMut(_) => true,
            Type::Array(inner) => inner.contains_ref(),
            Type::Named(_, args) | Type::Struct(_, args) | Type::Enum(_, args) => {
                args.iter().any(Type::contains_ref)
            }
            Type::Map(key, value) => key.contains_ref() || value.contains_ref(),
            Type::Set(elem) => elem.contains_ref(),
            Type::Tuple(elems) => elems.iter().any(Type::contains_ref),
            Type::Secret(inner) => inner.contains_ref(),
            _ => false,
        }
    }

    /// This type with every `secret[T]` in it written as its `T` (v0.76):
    /// what the type would be without the secrets, by which a rule that
    /// refuses a type tells whether a secret is the reason.
    pub fn without_secrets(&self) -> Type {
        let each = |types: &[Type]| types.iter().map(Type::without_secrets).collect();
        let boxed = |ty: &Type| Box::new(ty.without_secrets());
        match self {
            Type::Secret(inner) => inner.without_secrets(),
            Type::Array(inner) => Type::Array(boxed(inner)),
            Type::Ref(inner) => Type::Ref(boxed(inner)),
            Type::RefMut(inner) => Type::RefMut(boxed(inner)),
            Type::Set(inner) => Type::Set(boxed(inner)),
            Type::Named(name, args) => Type::Named(name.clone(), each(args)),
            Type::Struct(name, args) => Type::Struct(name.clone(), each(args)),
            Type::Enum(name, args) => Type::Enum(name.clone(), each(args)),
            Type::Map(key, value) => Type::Map(boxed(key), boxed(value)),
            Type::Fn(params, ret) => Type::Fn(each(params), boxed(ret)),
            Type::Tuple(elems) => Type::Tuple(each(elems)),
            other => other.clone(),
        }
    }

    /// True when a `secret[T]` appears anywhere inside this type (v0.76),
    /// where a value of it could be shown or read: as the type itself, an
    /// element, a field's type argument, a map's key or value, a tuple's
    /// part, or a borrow's referent. A function type does not count: a
    /// function value holds no secret, it only takes or returns one. A
    /// struct or enum whose declaration has a secret field is found by the
    /// type checker, which knows the declarations
    /// (`Checker::holds_secret`).
    pub fn contains_secret(&self) -> bool {
        match self {
            Type::Secret(_) => true,
            Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                inner.contains_secret()
            }
            Type::Named(name, args) => name == "secret" || args.iter().any(Type::contains_secret),
            Type::Struct(_, args) | Type::Enum(_, args) => args.iter().any(Type::contains_secret),
            Type::Map(key, value) => key.contains_secret() || value.contains_secret(),
            Type::Tuple(elems) => elems.iter().any(Type::contains_secret),
            _ => false,
        }
    }
}

impl Type {
    /// `money` without a currency in its type (v0.75): an amount whose
    /// currency is known only while the program runs.
    pub const MONEY: Type = Type::Money(None);

    /// `money`, with a currency in the type or without one (v0.75).
    pub fn is_money(&self) -> bool {
        matches!(self, Type::Money(_))
    }

    /// True when a `money[X]` appears anywhere inside this type (v0.75).
    pub fn has_currency(&self) -> bool {
        match self {
            Type::Money(code) => code.is_some(),
            Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                inner.has_currency()
            }
            Type::Named(_, args) | Type::Struct(_, args) | Type::Enum(_, args) => {
                args.iter().any(Type::has_currency)
            }
            Type::Map(key, value) => key.has_currency() || value.has_currency(),
            Type::Fn(params, ret) => params.iter().any(Type::has_currency) || ret.has_currency(),
            Type::Tuple(elems) => elems.iter().any(Type::has_currency),
            // v0.76: a secret's type is compared exactly, so no currency
            // inside it is ever widened or checked on its way in.
            Type::Secret(_) => false,
            Type::Int
            | Type::Float
            | Type::Decimal
            | Type::Date
            | Type::String
            | Type::Bool
            | Type::Range
            | Type::Param(_)
            | Type::Dyn(_)
            | Type::Error => false,
        }
    }

    /// This type with every `money[X]` inside it written as plain `money`
    /// (v0.75).
    pub fn without_currency(&self) -> Type {
        let each = |types: &[Type]| types.iter().map(Type::without_currency).collect();
        let boxed = |ty: &Type| Box::new(ty.without_currency());
        match self {
            Type::Money(_) => Type::MONEY,
            Type::Array(inner) => Type::Array(boxed(inner)),
            Type::Ref(inner) => Type::Ref(boxed(inner)),
            Type::RefMut(inner) => Type::RefMut(boxed(inner)),
            Type::Set(inner) => Type::Set(boxed(inner)),
            Type::Named(name, args) => Type::Named(name.clone(), each(args)),
            Type::Struct(name, args) => Type::Struct(name.clone(), each(args)),
            Type::Enum(name, args) => Type::Enum(name.clone(), each(args)),
            Type::Map(key, value) => Type::Map(boxed(key), boxed(value)),
            Type::Fn(params, ret) => Type::Fn(each(params), boxed(ret)),
            Type::Tuple(elems) => Type::Tuple(each(elems)),
            Type::Int
            | Type::Float
            | Type::Decimal
            | Type::Date
            | Type::String
            | Type::Bool
            | Type::Range
            | Type::Param(_)
            | Type::Dyn(_)
            | Type::Secret(_)
            | Type::Error => self.clone(),
        }
    }

    /// How many parts the type has, each name, list, tuple, function, and
    /// argument one (v0.79), counted up to `most + 1` and no further, so
    /// counting a huge type costs no more than counting a small one.
    pub fn parts_up_to(&self, most: usize) -> usize {
        let mut count = 0;
        let mut stack = vec![self];
        while let Some(ty) = stack.pop() {
            count += 1;
            if count > most {
                return count;
            }
            match ty {
                Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                    stack.push(inner)
                }
                Type::Map(key, value) => {
                    stack.push(key);
                    stack.push(value);
                }
                Type::Named(_, args)
                | Type::Struct(_, args)
                | Type::Enum(_, args)
                | Type::Tuple(args) => stack.extend(args.iter()),
                Type::Fn(params, ret) => {
                    stack.extend(params.iter());
                    stack.push(ret);
                }
                _ => {}
            }
        }
        count
    }
}

impl Type {
    /// What a function declared without `-> type` returns (v0.72):
    /// nothing. It is held as the tuple of no elements, which no program
    /// can write as a type or as a value, so a tuple a program names
    /// always has two elements or more. The type checker refuses every use
    /// of such a call's value (`SFR-E0101`), so no binding, element, or
    /// type argument ever has this type.
    pub fn nothing() -> Type {
        Type::Tuple(Vec::new())
    }

    /// Whether this is [`Type::nothing`].
    pub fn is_nothing(&self) -> bool {
        matches!(self, Type::Tuple(elems) if elems.is_empty())
    }

    /// How a function's result is written after its parameters:
    /// ` -> type`, or nothing for a function that returns nothing (v0.72).
    pub fn arrow(&self) -> String {
        if self.is_nothing() {
            String::new()
        } else {
            format!(" -> {self}")
        }
    }

    /// True when the poison type `Error` appears anywhere inside this type.
    pub fn contains_error(&self) -> bool {
        match self {
            Type::Error => true,
            Type::Array(inner) | Type::Ref(inner) | Type::RefMut(inner) | Type::Set(inner) => {
                inner.contains_error()
            }
            Type::Named(_, args) | Type::Struct(_, args) | Type::Enum(_, args) => {
                args.iter().any(Type::contains_error)
            }
            Type::Map(key, value) => key.contains_error() || value.contains_error(),
            Type::Fn(params, ret) => {
                params.iter().any(Type::contains_error) || ret.contains_error()
            }
            Type::Tuple(elems) => elems.iter().any(Type::contains_error),
            Type::Secret(inner) => inner.contains_error(),
            Type::Int
            | Type::Float
            | Type::Decimal
            | Type::Money(_)
            | Type::Date
            | Type::String
            | Type::Bool
            | Type::Range
            | Type::Param(_)
            | Type::Dyn(_) => false,
        }
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Int => write!(f, "int"),
            Type::Float => write!(f, "float"),
            Type::Decimal => write!(f, "decimal"),
            Type::Money(None) => write!(f, "money"),
            Type::Money(Some(code)) => write!(f, "money[{code}]"),
            Type::Date => write!(f, "date"),
            Type::Range => write!(f, "range"),
            Type::String => write!(f, "string"),
            Type::Bool => write!(f, "bool"),
            Type::Array(inner) => write!(f, "[{inner}]"),
            Type::Ref(inner) => write!(f, "&{inner}"),
            Type::RefMut(inner) => write!(f, "&mut {inner}"),
            Type::Named(name, args) | Type::Struct(name, args) | Type::Enum(name, args) => {
                write!(f, "{name}")?;
                if !args.is_empty() {
                    let shown: Vec<String> = args.iter().map(Type::to_string).collect();
                    write!(f, "[{}]", shown.join(", "))?;
                }
                Ok(())
            }
            Type::Param(name) => write!(f, "{name}"),
            Type::Map(key, value) => write!(f, "Map[{key}, {value}]"),
            Type::Set(elem) => write!(f, "Set[{elem}]"),
            Type::Fn(params, ret) => {
                let shown: Vec<String> = params.iter().map(Type::to_string).collect();
                write!(f, "fn({}) -> {ret}", shown.join(", "))
            }
            // What a function without `-> type` returns (v0.72), which has
            // no written form: an editor's hover on its call shows this.
            Type::Tuple(elems) if elems.is_empty() => write!(f, "nothing"),
            Type::Tuple(elems) => {
                let shown: Vec<String> = elems.iter().map(Type::to_string).collect();
                write!(f, "({})", shown.join(", "))
            }
            Type::Dyn(traits) => write!(f, "dyn {}", traits.join(" + ")),
            Type::Secret(inner) => write!(f, "secret[{inner}]"),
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
    /// Assignment into a place: `name[i] = value`, nested `name[i][j]` (v0.8),
    /// or through fields, `p.x`, `line.a.x`, `ps[0].x` (v0.12). `path` is left
    /// to right and never empty.
    PlaceAssign {
        name: String,
        name_span: Span,
        path: Vec<Step>,
        value: Expr,
        span: Span,
    },
    Echo {
        value: Expr,
        span: Span,
    },
    /// `return value`, or since v0.72 a bare `return` in a function that
    /// returns nothing, whose `value` is [`Expr::nothing`].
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
    /// `for x in xs { ... }`. With `index` set, `for i, x in xs`: `i` is
    /// the element's position (v0.28). `iter` may be an [`Expr::Range`].
    /// With `pattern` set, `for (a, b) in xs` (v0.37): each element is bound
    /// to a hidden `name`, spanning the pattern, and taken apart into the
    /// pattern's names.
    For {
        name: String,
        name_span: Span,
        index: Option<(String, Span)>,
        pattern: Option<Pattern>,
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
    /// `(a, b) := tuple` (v0.32): one immutable binding per element, or
    /// mutable ones with `mut (a, b) := ...`. `pattern` is a
    /// [`Pattern::Tuple`]; since v0.37 its elements may be `_` or tuple
    /// patterns themselves, `(a, (b, _)) := t`.
    LetTuple {
        mutable: bool,
        pattern: Pattern,
        init: Expr,
        span: Span,
    },
    /// `match subject { Variant(field) { ... } ... else { ... } }` (v0.13).
    Match {
        subject: Expr,
        arms: Vec<MatchArm>,
        else_arm: Option<Block>,
        span: Span,
    },
}

/// One arm of a `match`: a pattern, an optional guard, and a body.
///
/// On an enum the pattern names variants, `Circle(r) { ... }`; on an `int`,
/// `string`, or `bool` (v0.27) it is a literal, `0 { ... }`, a range
/// (v0.42), or a name that binds the value, `n { ... }`. Any arm may have a
/// guard, `if cond`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    /// `if cond` after the pattern (v0.27). The arm runs only when its
    /// pattern matches and `cond` holds; otherwise the next arm is tried.
    pub guard: Option<Expr>,
    pub body: Block,
    pub span: Span,
}

/// `field` binds the field to a local of the same name, and is held as
/// `Pattern::Name` spanning the field itself. `field: pattern` (v0.31)
/// matches the field against a pattern: a name renames it. Since v0.81
/// `Some(d)`, a name alone in a variant with exactly one field,
/// binds that field whatever its name is (`types/one_field.rs`): `field` is
/// then the name as written, `d`. `_` alone is `Pattern::Wildcard` spanning
/// the field itself.
#[derive(Debug, Clone, PartialEq)]
pub struct PatBinding {
    pub field: String,
    pub field_span: Span,
    pub pattern: Pattern,
}

impl PatBinding {
    /// `field` alone, without `: pattern`.
    pub fn is_shorthand(&self) -> bool {
        matches!(&self.pattern, Pattern::Name { span, .. } if *span == self.field_span)
    }

    /// Written without `field:`: a name, or `_` (v0.81). In a
    /// variant with exactly one field it stands for that field's value.
    pub fn stands_alone(&self) -> bool {
        self.is_shorthand()
            || matches!(&self.pattern, Pattern::Wildcard(span) if *span == self.field_span)
    }
}

/// A pattern: the whole of an arm's, one after `field:`, an element of a
/// tuple pattern (v0.37), or the tuple pattern of `for (a, b) in ...` and
/// `(a, b) := ...`.
///
/// The parser only builds `At` around a whole pattern, and `Or` directly
/// inside it or at the top, so `At` never holds `At` and an alternative is
/// never an `Or` or an `At`. A whole pattern is an arm's, one after
/// `field:`, or an element of a tuple pattern.
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// A name. At the top of an arm on an enum it is a variant matched
    /// whatever its fields hold (`Empty`, `Circle`). After `field:` it is a
    /// unit variant when the field's enum has one of that name (v0.31).
    /// Otherwise it binds a copy of the value. The type checker records
    /// which names are variants, and later passes see those as `Fields`.
    Name { name: String, span: Span },
    /// `0`, `-1`, `"quit"`, `true`.
    Literal(Expr),
    /// `1..=9`, `0..10`, `..=0`, `..0`, `10..` (v0.42): `int` literal
    /// bounds; `inclusive` is `..=`. A missing bound is open.
    Range {
        start: Option<Expr>,
        end: Option<Expr>,
        inclusive: bool,
        span: Span,
    },
    /// `Variant(field: pattern, ...)` of an enum, or `Struct(field: ...)`
    /// of the field's struct. Fields left out match anything.
    Fields {
        name: String,
        span: Span,
        fields: Vec<PatBinding>,
    },
    /// `(p, p, ...)` (v0.37): one pattern per element of a tuple, at
    /// least two.
    Tuple { elems: Vec<Pattern>, span: Span },
    /// `_` (v0.37): matches anything and binds nothing.
    Wildcard(Span),
    /// `a | b | c` (v0.42): matches when one alternative does, tried left
    /// to right. Every alternative binds the same names.
    Or { alts: Vec<Pattern>, span: Span },
    /// `name @ pattern` (v0.42): binds a copy of the whole value `pattern`
    /// matched.
    At {
        name: String,
        name_span: Span,
        pattern: Box<Pattern>,
        span: Span,
    },
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Name { span, .. }
            | Pattern::Range { span, .. }
            | Pattern::Fields { span, .. }
            | Pattern::Tuple { span, .. }
            | Pattern::Wildcard(span)
            | Pattern::Or { span, .. }
            | Pattern::At { span, .. } => *span,
            Pattern::Literal(literal) => literal.span(),
        }
    }

    /// The alternatives of the pattern, or the pattern itself, with any
    /// `name @` in front taken off.
    pub fn alternatives(&self) -> Vec<&Pattern> {
        match self {
            Pattern::At { pattern, .. } => pattern.alternatives(),
            Pattern::Or { alts, .. } => alts.iter().collect(),
            other => vec![other],
        }
    }

    /// Every name the pattern binds, nested ones included, with the span
    /// each was written at. An or-pattern binds the names of its first
    /// alternative; the type checker makes sure the others bind the same.
    pub fn binds(&self) -> Vec<(&str, Span)> {
        let mut out = Vec::new();
        self.collect_binds(&mut out);
        out
    }

    fn collect_binds<'a>(&'a self, out: &mut Vec<(&'a str, Span)>) {
        match self {
            Pattern::Name { name, span } => out.push((name.as_str(), *span)),
            Pattern::Literal(_) | Pattern::Range { .. } | Pattern::Wildcard(_) => {}
            Pattern::Fields { fields, .. } => {
                for field in fields {
                    field.pattern.collect_binds(out);
                }
            }
            Pattern::Tuple { elems, .. } => {
                for elem in elems {
                    elem.collect_binds(out);
                }
            }
            Pattern::Or { alts, .. } => {
                if let Some(first) = alts.first() {
                    first.collect_binds(out);
                }
            }
            Pattern::At {
                name,
                name_span,
                pattern,
                ..
            } => {
                out.push((name.as_str(), *name_span));
                pattern.collect_binds(out);
            }
        }
    }
}

/// The `int` a literal pattern or range bound stands for: `5`, `-5`.
pub fn int_pattern_value(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::Int { value, .. } => Some(*value),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
            ..
        } => match expr.as_ref() {
            Expr::Int { value, .. } => value.checked_neg(),
            _ => None,
        },
        _ => None,
    }
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Let { span, .. }
            | Stmt::Assign { span, .. }
            | Stmt::PlaceAssign { span, .. }
            | Stmt::Echo { span, .. }
            | Stmt::Return { span, .. }
            | Stmt::If { span, .. }
            | Stmt::Repeat { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Expr { span, .. }
            | Stmt::Block { span, .. }
            | Stmt::While { span, .. }
            | Stmt::Break { span }
            | Stmt::Continue { span }
            | Stmt::LetTuple { span, .. }
            | Stmt::Match { span, .. } => *span,
        }
    }
}

/// One step of an assignment target after its root name.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// `[expr]`
    Index(Expr),
    /// `.name`
    Field { name: String, span: Span },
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
    /// A `float` literal (v0.26). Never negative: `-1.5` is a negation.
    Float {
        value: f64,
        span: Span,
    },
    /// A `decimal` literal, `19.99d` (v0.30). Never negative.
    Decimal {
        value: crate::decimal::Dec,
        span: Span,
    },
    Bool {
        value: bool,
        span: Span,
    },
    Str {
        parts: Vec<StrPart>,
        /// Written between `"""` over several lines (v0.92), which only
        /// the formatter asks: the text is in `parts` as any other.
        lines: bool,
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
    /// `(a, b, ...)` with two or more elements (v0.32). Read with `t.0`.
    Tuple {
        elems: Vec<Expr>,
        span: Span,
    },
    /// `recv.field` (v0.12).
    Field {
        recv: Box<Expr>,
        field: String,
        field_span: Span,
        span: Span,
    },
    /// `Name(field: value, ...)` (v0.12), or an enum variant
    /// `Enum.Variant(field: value, ...)` (v0.13) when `enum_name` is set.
    /// Through an import alias (v0.53), `shapes.Circle(...)` is parsed with
    /// `enum_name` `shapes` and `shapes.Shape.Square(...)` with `enum_name`
    /// `shapes.Shape`; loading resolves both.
    /// Fields are evaluated in the order written, which may differ from the
    /// declaration order.
    Struct {
        enum_name: Option<(String, Span)>,
        name: String,
        name_span: Span,
        fields: Vec<FieldInit>,
        /// `Name(field: value, ..base)` (v0.41): the fields not written
        /// come from `base`, a value of the same struct, which is moved.
        /// It runs after the written fields.
        base: Option<Box<Expr>>,
        span: Span,
    },
    /// `expr?` (v0.17): the payload of a `Some` / `Ok`. On `None` / `Err` the
    /// enclosing function returns it; in `main` the program stops.
    Try {
        expr: Box<Expr>,
        span: Span,
    },
    /// `{key: value, ...}` (v0.19). Entries run in the order written; a
    /// repeated key keeps its last value.
    MapLit {
        entries: Vec<(Expr, Expr)>,
        span: Span,
    },
    /// `{a, b, ...}` (v0.38): a `Set` of the values, each kept once. An
    /// empty `{}` is parsed as a map; the type checker turns it into an
    /// empty set where a `Set` is expected.
    SetLit {
        elems: Vec<Expr>,
        span: Span,
    },
    /// A temporary lent as `&T` for exactly one call: the receiver of a
    /// `self: &T` method called on a value with no name (v0.17). Only the
    /// method rewrite creates it, and never for a method that returns a
    /// borrow, which could outlive the temporary. Not written in source.
    TempRef {
        expr: Box<Expr>,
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
    /// `if cond { ... } else { ... }` used as a value (v0.22). Each branch
    /// is a block whose last statement is an expression: the value. `else if`
    /// is an `else` block holding the nested `if` as its only statement, with
    /// the same span as that `if`. A missing `else` is parsed, then rejected
    /// by the type checker (`SFR-E0052`).
    If {
        cond: Box<Expr>,
        then_branch: Block,
        else_branch: Option<Block>,
        span: Span,
    },
    /// `match subject { Variant(field) { ... } ... else { ... } }` used as a
    /// value (v0.22). Arms are blocks whose last statement is the value.
    Match {
        subject: Box<Expr>,
        arms: Vec<MatchArm>,
        else_arm: Option<Block>,
        span: Span,
    },
    /// `fn(params) -> type { ... }` (v0.25): a closure. The body is a block
    /// whose last expression is the result, or that returns on every path.
    /// The parser leaves `captures` empty; the type checker fills in the
    /// outer locals the body uses, which are copied or moved into the
    /// closure when it is made. Parameter types and the result type may be
    /// left out (v0.45): the parser keeps them as written, `None` where
    /// left out, and the type checker's rewrite fills in what it inferred.
    Lambda {
        params: Vec<ClosureParam>,
        ret: Option<Type>,
        body: Block,
        captures: Vec<Capture>,
        span: Span,
    },
    /// A call of a function value (v0.25): a local, a field, an element, or
    /// any expression of a `fn` type. Only the type checker creates it, from
    /// a call that does not name a function.
    Apply {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    /// A declared function used as a value (v0.25). Only the type checker
    /// creates it, from a name that is not a local.
    FuncRef {
        name: String,
        span: Span,
    },
    /// A use of a constant (v0.36): a fresh copy of its value, read from
    /// the slot [`const_slot`] names. Only the type checker creates it.
    ConstRef {
        slot: String,
        span: Span,
    },
    /// `start..end` or `start..=end` (v0.28). The source of a `for` loop,
    /// which counts through the `int`s from `start` to `end`, and since
    /// v0.58 anywhere else a value of type `range`. Binds looser than `+`
    /// and tighter than comparisons, and does not chain.
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
        span: Span,
    },
    /// Placeholder produced when parsing fails. Never executed.
    Error {
        span: Span,
    },
}

impl Expr {
    /// The value of a `return` written without one (v0.72): the tuple of
    /// no elements, of type [`Type::nothing`]. Only the parser creates it,
    /// at the end of the `return` keyword.
    pub fn nothing(span: Span) -> Expr {
        Expr::Tuple {
            elems: Vec::new(),
            span,
        }
    }

    /// Whether this is [`Expr::nothing`].
    pub fn is_nothing(&self) -> bool {
        matches!(self, Expr::Tuple { elems, .. } if elems.is_empty())
    }

    pub fn span(&self) -> Span {
        match self {
            Expr::Int { span, .. }
            | Expr::Float { span, .. }
            | Expr::Decimal { span, .. }
            | Expr::Bool { span, .. }
            | Expr::Str { span, .. }
            | Expr::Name { span, .. }
            | Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Index { span, .. }
            | Expr::Field { span, .. }
            | Expr::Try { span, .. }
            | Expr::TempRef { span, .. }
            | Expr::MapLit { span, .. }
            | Expr::SetLit { span, .. }
            | Expr::Struct { span, .. }
            | Expr::Array { span, .. }
            | Expr::Tuple { span, .. }
            | Expr::Clone { span, .. }
            | Expr::Borrow { span, .. }
            | Expr::If { span, .. }
            | Expr::Match { span, .. }
            | Expr::Lambda { span, .. }
            | Expr::Apply { span, .. }
            | Expr::FuncRef { span, .. }
            | Expr::ConstRef { span, .. }
            | Expr::Range { span, .. }
            | Expr::Error { span } => *span,
        }
    }
}

/// A closure parameter. Its type may be left out, `fn(x) { ... }`, where
/// the closure's expected function type gives it (v0.45).
#[derive(Debug, Clone, PartialEq)]
pub struct ClosureParam {
    pub name: String,
    pub name_span: Span,
    pub ty: Option<Type>,
    pub span: Span,
}

/// An outer local a closure uses (v0.25), with its type there.
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    pub name: String,
    pub ty: Type,
    /// The body assigns it, assigns a part of it, or lends it as `&mut`
    /// (v0.62). Such a capture is not copied into the closure: the closure
    /// holds a `&mut` loan of the local, so it may only be passed straight
    /// to a call that only calls it.
    pub changed: bool,
    /// The receiver of a bound method whose `self` is `&T` (v0.65): the
    /// closure takes a deep copy of the local when it is made, and the
    /// local is read, not moved. The method cannot change the receiver, so
    /// the copy cannot be told apart from a loan while the value is made;
    /// unlike a loan it may outlive the local.
    pub copied: bool,
    /// For the receiver of a bound method (v0.65), the value as written,
    /// `c.bump`, and the call it stands for, `c.bump()`, so that messages
    /// name it rather than a closure.
    pub bound: Option<(String, String)>,
}

/// `name: value` inside a struct literal.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldInit {
    pub name: String,
    pub name_span: Span,
    pub value: Expr,
}

pub use crate::builtins::Builtin;

/// Names of the functions and structs declared in `program`. Either one
/// takes precedence over a built-in with the same name.
pub fn user_functions(program: &Program) -> std::collections::HashSet<String> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(f.name.clone()),
            Item::Struct(s) => Some(s.name.clone()),
            Item::Enum(e) => Some(e.name.clone()),
            Item::Main(_)
            | Item::Impl(_)
            | Item::Trait(_)
            | Item::Import(_)
            | Item::Test(_)
            | Item::Const(_)
            | Item::Allow(_) => None,
        })
        .collect()
}

/// Field names of every struct and every enum variant, in declaration order.
/// A variant is keyed by its qualified name, `Enum.Variant`.
pub fn struct_fields(program: &Program) -> std::collections::HashMap<String, Vec<String>> {
    let names = |fields: &[FieldDecl]| fields.iter().map(|f| f.name.clone()).collect();
    let mut out = std::collections::HashMap::new();
    for item in &program.items {
        match item {
            Item::Struct(s) => {
                out.insert(s.name.clone(), names(&s.fields));
            }
            Item::Enum(e) => {
                for v in &e.variants {
                    out.insert(variant_key(&e.name, &v.name), names(&v.fields));
                }
            }
            _ => {}
        }
    }
    out
}

/// `Enum.Variant`: how a variant is named at run time and printed.
pub fn variant_key(enum_name: &str, variant: &str) -> String {
    format!("{enum_name}.{variant}")
}

/// The prelude's `Rounding` and `Leftover` enums (v0.70), and `MonthEnd`
/// and `DayCount` (v0.73), by the name they have in every file: the enums
/// whose values are copied, and that name a rule a built-in follows.
pub fn is_rounding_enum(name: &str) -> bool {
    matches!(name, "Rounding" | "Leftover" | "MonthEnd" | "DayCount")
}

/// The name an item was declared with. An item of a file reached only
/// through an import alias (v0.53) is named `prefix.name` in the loaded
/// program, where `prefix` is that file's alias; any other item's name is
/// its declared name. Never applied to method or variant keys.
pub fn declared_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The built-in a call targets, unless a user function with that name exists.
/// The prelude always calls the built-ins, so a program's own `push` cannot
/// change what the prelude's `map` does (v0.25).
pub fn builtin_target(
    callee: &Expr,
    user_fns: &std::collections::HashSet<String>,
) -> Option<Builtin> {
    match callee {
        Expr::Name { name, span }
            if crate::prelude::in_prelude(span.start.line) || !user_fns.contains(name) =>
        {
            Builtin::from_name(name)
        }
        _ => None,
    }
}

/// The text of a string literal without interpolation (v0.86): `None` for one
/// that has any.
pub fn literal_text(parts: &[StrPart]) -> Option<String> {
    match parts {
        [] => Some(String::new()),
        [StrPart::Text(text)] => Some(text.clone()),
        _ => None,
    }
}

/// The values of a call of `require_approval` (v0.87), those its text names
/// and then those that follow it, each once and under the name the program
/// gives it. `None` when the text is not a literal, or a value is not a name
/// or a field of one: those have a name a person can read, and give the same
/// value each time they are read.
pub fn approval_values(args: &[Expr]) -> Option<Vec<(String, &Expr)>> {
    let Expr::Str { parts, .. } = args.first()? else {
        return None;
    };
    let named = parts.iter().filter_map(|part| match part {
        StrPart::Expr(value) => Some(value),
        StrPart::Text(_) => None,
    });
    let mut out: Vec<(String, &Expr)> = Vec::new();
    for value in named.chain(&args[1..]) {
        if !has_a_name(value) {
            return None;
        }
        let value = match value {
            Expr::Borrow { expr, .. } => expr,
            value => value,
        };
        let name = crate::pretty::expr_text(value);
        if !out.iter().any(|(there, _)| *there == name) {
            out.push((name, value));
        }
    }
    Some(out)
}

/// Whether `expr` is a name or a field of one, or a loan of either.
pub fn has_a_name(expr: &Expr) -> bool {
    match expr {
        Expr::Borrow {
            expr,
            mutable: false,
            ..
        } => !matches!(**expr, Expr::Borrow { .. }) && has_a_name(expr),
        Expr::Name { .. } | Expr::ConstRef { .. } => true,
        Expr::Field { recv, .. } => has_a_name(recv),
        _ => false,
    }
}

/// One step of a place, borrowed from the expression it came from.
#[derive(Debug, Clone, Copy)]
pub enum PlaceStep<'a> {
    Index(&'a Expr),
    Field(&'a str, Span),
}

/// A borrowable place: a name followed by zero or more indexes and fields
/// (`grid[r][c]`, `p.x`, `ps[0].x`). Returns the root name, its span, and the
/// steps left to right.
pub fn place_parts(expr: &Expr) -> Option<(&str, Span, Vec<PlaceStep<'_>>)> {
    match expr {
        Expr::Name { name, span } => Some((name, *span, Vec::new())),
        // A constant is a place to read and lend (v0.36), never to change.
        Expr::ConstRef { slot, span } => Some((slot, *span, Vec::new())),
        Expr::Index { recv, index, .. } => {
            let (name, span, mut steps) = place_parts(recv)?;
            steps.push(PlaceStep::Index(index));
            Some((name, span, steps))
        }
        Expr::Field {
            recv,
            field,
            field_span,
            ..
        } => {
            let (name, span, mut steps) = place_parts(recv)?;
            steps.push(PlaceStep::Field(field, *field_span));
            Some((name, span, steps))
        }
        _ => None,
    }
}

/// The index expressions of a place, left to right. Field steps carry no
/// expression to evaluate.
pub fn place_indexes<'a>(steps: &[PlaceStep<'a>]) -> Vec<&'a Expr> {
    steps
        .iter()
        .filter_map(|step| match step {
            PlaceStep::Index(index) => Some(*index),
            PlaceStep::Field(..) => None,
        })
        .collect()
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
    /// A range, `a..b`, sits at 5, between comparisons and `+` (v0.58).
    pub fn precedence(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Eq | BinOp::NotEq => 3,
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => 4,
            BinOp::Add | BinOp::Sub => 6,
            BinOp::Mul | BinOp::Div | BinOp::Rem => 7,
        }
    }
}
