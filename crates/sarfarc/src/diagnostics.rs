//! Diagnostics shared by the human renderer and `--output json`.
//!
//! A phase reports at most [`MAX_DIAGNOSTICS`] errors and then stops adding more.
//! Error ids are stable. The registry lives in `docs/diagnostics.md`.

use serde::{Deserialize, Serialize};

use crate::capabilities::Capability;
use crate::lines::LineIndex;
use crate::package::LockNote;
use crate::span::Span;

/// Cap per compiler phase so a broken file cannot emit an unbounded report.
pub const MAX_DIAGNOSTICS: usize = 100;

/// How deeply expressions, blocks, and string interpolations may nest. Deeper
/// input is `SFR-E0046`, not a crash. Every pass recurses over the tree, so the
/// limit bounds their stack use; the pipeline runs on a thread whose stack is
/// sized for it (see `lib.rs`).
pub const MAX_NESTING: u32 = 1000;

/// How long a name may be, in bytes (v0.79): a variable, function, type,
/// field, or any other identifier. A longer one is `SFR-E0005`.
pub const MAX_NAME_BYTES: usize = 255;

/// How many parts the type of one expression may have (v0.79): each name,
/// list, tuple, function, and type argument is one, so `(int, int)` has
/// three. A larger type is `SFR-E0046`. Types are trees, and a type twice as
/// big as the last one takes one line to write (`t1 := (t0, t0)`), so without
/// a cap twenty lines would make the checker build a type of a million parts.
/// A literal nested as deep as [`MAX_NESTING`] allows has a type of about
/// twice that many parts, which fits.
pub const MAX_TYPE_PARTS: usize = 4096;

/// How many type parts the checker may hold for a whole program, its
/// imports included (v0.79): the sum, over every expression, of the parts
/// of its type. A program that passes it gets `SFR-E0046` once. An
/// expression's type has one to three parts in most code, so this is
/// several hundred thousand expressions; at the cap the checker holds
/// about 200 MB (measured).
pub const MAX_PROGRAM_TYPE_PARTS: usize = 1_000_000;

/// Stable SARFAR error identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorId {
    UnexpectedChar,
    UnterminatedString,
    InvalidEscape,
    IntOutOfRange,
    Parse,
    UndefinedName,
    DuplicateDef,
    TypeMismatch,
    Arity,
    NotAFunction,
    NotIndexable,
    ImmutableAssign,
    MissingMain,
    DuplicateMain,
    MissingReturn,
    ReturnOutside,
    Unreachable,
    EmptyArray,
    DivByZero,
    Overflow,
    IndexOob,
    NegativeRepeat,
    RecursionLimit,
    Io,
    Internal,
    ConditionNotBool,
    RepeatNotInt,
    UseAfterMove,
    MoveOutOfIndex,
    MoveInLoop,
    RefOutsideParam,
    BorrowPosition,
    BorrowMutability,
    MoveOutOfBorrow,
    BorrowConflict,
    ReturnedBorrowOrigin,
    EmptyPop,
    LoopControlOutside,
    UnknownType,
    NoSuchField,
    StructLiteral,
    RecursiveStruct,
    MatchPattern,
    MatchNotExhaustive,
    InvalidImpl,
    TooDeep,
    InvalidArgument,
    GenericArgs,
    TryMisuse,
    Unhandled,
    ImportError,
    NoArmValue,
    UnknownTrait,
    MissingTraitMethod,
    ExtraTraitMethod,
    TraitMismatch,
    UnsatisfiedBound,
    TooManyInstances,
    AssertFailed,
    InvalidCapture,
    Panic,
    NotConstant,
    StepLimit,
    /// The alternatives of an or-pattern bind different names (v0.42).
    OrPatternBindings,
    /// A closure parameter's type cannot be inferred (v0.45).
    ClosureInference,
    /// Money in two currencies meets in one operation (v0.46).
    CurrencyMismatch,
    /// Not a valid amount of money (v0.46).
    InvalidMoney,
    /// A method taken from a value without a call (v0.50).
    BoundMethodValue,
    /// `@allow` declarations do not match the code, or are malformed (v0.52).
    CapabilityDeclaration,
    /// A declared capability is not granted by the run (v0.52).
    CapabilityNotGranted,
    /// An item that is not `pub` used through an import alias (v0.53).
    NotPublic,
    /// An import alias that clashes with another name, or is used alone
    /// (v0.53).
    AliasConflict,
    /// A trait used as `dyn` whose methods a `dyn` value could not
    /// dispatch (v0.56).
    NotObjectSafe,
    /// A `match` on a `dyn` value, or a pattern that looks inside one
    /// (v0.56).
    MatchOnDyn,
    /// An open range used as a value, or a step of a literal `0` (v0.58).
    InvalidRange,
    /// `sarfar.toml` is not valid (v0.59).
    Manifest,
    /// A dependency cannot be found or used (v0.59).
    Dependency,
    /// A name brought in by an import list clashes with another name of
    /// the file (v0.60).
    ImportedNameClash,
    /// A re-export that cannot be made: a cycle, or `pub` before an import
    /// without a list (v0.60).
    Reexport,
    /// A literal number of places or base that a formatting built-in
    /// cannot use (v0.61).
    FormatArgument,
    /// A closure that changes a capture is kept, or passed where it could
    /// be kept (v0.62).
    ChangingClosureKept,
    /// Two closures in one call change the same local (v0.62).
    TwoClosuresChange,
    /// `recv.method` without a call whose receiver is not a local or a
    /// field of one (v0.65).
    BoundReceiver,
    /// A pattern in `for` or `:=` that does not match every value: a
    /// literal, a range, or a variant of an enum with more variants (v0.66).
    RefutablePattern,
    /// `env` read a variable the run does not grant (v0.67).
    EnvNotGranted,
    /// `money * decimal`, which would have to round without saying how
    /// (v0.70).
    UnroundedMoney,
    /// A money built-in called without the `Rounding` or `Leftover` it
    /// must name (v0.70), and since v0.73 a date built-in without its
    /// `MonthEnd` or `DayCount`.
    RoundingNotNamed,
    /// `decimal / decimal` whose quotient the checker cannot see is exact
    /// (v0.71).
    InexactDivision,
    /// A `decimal` result whose exact value needs more than 18 places
    /// (v0.71).
    PlacesLost,
    /// The value of a call of a function declared without `-> type`,
    /// which returns nothing, or such a function named as a value (v0.72).
    NoValue,
    /// A `return` that disagrees with its function about having a value:
    /// `return value` in a function that returns nothing, or a bare
    /// `return` in one that returns a value (v0.72).
    ReturnValue,
    /// A date the calendar does not have, or one outside 0001-01-01 to
    /// 9999-12-31 (v0.73).
    InvalidDate,
    /// `+`, `-`, `*`, `/`, or `%` on a date (v0.73), which names the
    /// function to call.
    DateArithmetic,
    /// A `requires`, `ensures`, or `invariant` clause does not hold while
    /// the program runs (v0.74).
    ContractBroken,
    /// A clause that would change something, or code that would get
    /// around a contract (v0.74).
    ContractNotAllowed,
    /// Money in two currencies that the types name meets in one operation,
    /// or `money[X]` goes where `money[Y]` is wanted (v0.75).
    CurrencyTypes,
    /// An amount whose currency is known only while the program runs
    /// enters a `money[X]` place in another currency (v0.75).
    WrongCurrency,
    /// A value that holds a secret would be shown or read (v0.76): by
    /// `echo`, interpolation, a text built-in, an operator, an ordered
    /// comparison. Before the run, and while it runs for a secret that a
    /// type parameter or a `dyn` hid from the checker.
    SecretShown,
    /// A call of `reveal` in a file that does not declare
    /// `@allow(reveal)`, or such a declaration that is unused, repeated,
    /// or not covered by the file you run (v0.76).
    RevealNotDeclared,
    /// `mask(s, keep)` would show more than half of the secret, or a
    /// negative `keep` (v0.76).
    MaskTooMuch,
    /// A type that JSON cannot carry is decoded or encoded (v0.77): a
    /// function, a `dyn` value, a type parameter, a map whose keys are
    /// not strings or dates, an `Option` directly inside an `Option`.
    JsonType,
    /// The program's values passed the memory budget of the run (v0.79).
    MemoryLimit,
    /// The program's output passed the output cap of the run (v0.79).
    OutputLimit,
    /// The audit log of the run cannot go on (v0.79): it could not be
    /// written, or under strict mode it reached its record cap.
    AuditLog,
    /// An `@entry` mark that is not allowed (v0.78): on anything
    /// but a top-level function, on a generic function, with a `&mut`
    /// parameter, or twice.
    EntryMark,
    /// `sarfar call` or `sarfar_call` names a function that is not an
    /// entry of the file (v0.78): the caller's mistake.
    NotAnEntry,
    /// The arguments of a call of an entry are refused (v0.78):
    /// not an object of the parameters, a value that does not decode
    /// into its parameter's type, or a `requires` of the function that
    /// they do not meet. The caller's mistake, found before the body runs.
    EntryArguments,
    /// A hard limit stopped the worker process of a command or of a
    /// `sarfar mcp` call: memory, CPU time, the wall clock, or output.
    /// Reported by the process that started the worker, never by the
    /// interpreter.
    HardLimit,
    /// Under strict mode, the dependencies of the package are not the ones
    /// its `sarfar.lock` records, or it has no lock: nothing runs.
    NotLocked,
    /// A call of a database whose name or SQL is not a literal, or whose SQL
    /// is not one statement with a parameter for each value (v0.86).
    DatabaseCall,
    /// A type no row is read into, or no parameter carries (v0.86).
    DatabaseType,
    /// A database the run does not grant, met while a test runs (v0.86).
    DatabaseNotGranted,
    /// A transaction begun inside another (v0.86).
    NestedTransaction,
    /// The run is at a step that a person has to approve, and nobody did
    /// (v0.87).
    ApprovalNeeded,
    /// A person said no to a step of the run (v0.87).
    ApprovalDenied,
    /// A call of `require_approval` whose text is not a literal or whose
    /// values have no name, a request that is too long for a person to read,
    /// or a test's answer outside a test (v0.87).
    ApprovalCall,
    /// A sandbox that is required and that the system does not have (v0.88).
    Sandbox,
    /// The worker process of a command or of a `sarfar mcp` call ended
    /// abnormally: a signal, a panic, an exit code no command gives, or it
    /// could not be started. Reported by the process that started it.
    WorkerEnded,
    /// A database that does not take a statement of the program (v0.91): found
    /// by `sarfar db check`, as are the four after it.
    StatementRefused,
    /// The rows of a statement are not what the program reads (v0.91).
    RowsDoNotFit,
    /// A column that may hold `NULL`, read into what cannot be missing
    /// (v0.91). A warning.
    MayBeNull,
    /// A statement that changes a database, in a file that declares that it
    /// only reads it (v0.91).
    StatementWrites,
    /// A database that could not be asked about a statement (v0.91).
    DatabaseNotAsked,
    /// A text between `"""` that begins on their line (v0.92).
    TextLines,
    /// A statement whose value nothing uses (v0.92).
    UnusedValue,
    /// A doc comment that nobody is told, or not as it is written (v0.94).
    /// Always a warning.
    DocComment,
}

impl ErrorId {
    pub const ALL: &'static [ErrorId] = &[
        ErrorId::UnexpectedChar,
        ErrorId::UnterminatedString,
        ErrorId::InvalidEscape,
        ErrorId::IntOutOfRange,
        ErrorId::Parse,
        ErrorId::UndefinedName,
        ErrorId::DuplicateDef,
        ErrorId::TypeMismatch,
        ErrorId::Arity,
        ErrorId::NotAFunction,
        ErrorId::NotIndexable,
        ErrorId::ImmutableAssign,
        ErrorId::MissingMain,
        ErrorId::DuplicateMain,
        ErrorId::MissingReturn,
        ErrorId::ReturnOutside,
        ErrorId::Unreachable,
        ErrorId::EmptyArray,
        ErrorId::DivByZero,
        ErrorId::Overflow,
        ErrorId::IndexOob,
        ErrorId::NegativeRepeat,
        ErrorId::RecursionLimit,
        ErrorId::Io,
        ErrorId::Internal,
        ErrorId::ConditionNotBool,
        ErrorId::RepeatNotInt,
        ErrorId::UseAfterMove,
        ErrorId::MoveOutOfIndex,
        ErrorId::MoveInLoop,
        ErrorId::RefOutsideParam,
        ErrorId::BorrowPosition,
        ErrorId::BorrowMutability,
        ErrorId::MoveOutOfBorrow,
        ErrorId::BorrowConflict,
        ErrorId::ReturnedBorrowOrigin,
        ErrorId::EmptyPop,
        ErrorId::LoopControlOutside,
        ErrorId::UnknownType,
        ErrorId::NoSuchField,
        ErrorId::StructLiteral,
        ErrorId::RecursiveStruct,
        ErrorId::MatchPattern,
        ErrorId::MatchNotExhaustive,
        ErrorId::InvalidImpl,
        ErrorId::TooDeep,
        ErrorId::InvalidArgument,
        ErrorId::GenericArgs,
        ErrorId::TryMisuse,
        ErrorId::Unhandled,
        ErrorId::ImportError,
        ErrorId::NoArmValue,
        ErrorId::UnknownTrait,
        ErrorId::MissingTraitMethod,
        ErrorId::ExtraTraitMethod,
        ErrorId::TraitMismatch,
        ErrorId::UnsatisfiedBound,
        ErrorId::TooManyInstances,
        ErrorId::AssertFailed,
        ErrorId::InvalidCapture,
        ErrorId::Panic,
        ErrorId::NotConstant,
        ErrorId::StepLimit,
        ErrorId::OrPatternBindings,
        ErrorId::ClosureInference,
        ErrorId::CurrencyMismatch,
        ErrorId::InvalidMoney,
        ErrorId::BoundMethodValue,
        ErrorId::CapabilityDeclaration,
        ErrorId::CapabilityNotGranted,
        ErrorId::NotPublic,
        ErrorId::AliasConflict,
        ErrorId::NotObjectSafe,
        ErrorId::MatchOnDyn,
        ErrorId::InvalidRange,
        ErrorId::Manifest,
        ErrorId::Dependency,
        ErrorId::ImportedNameClash,
        ErrorId::Reexport,
        ErrorId::FormatArgument,
        ErrorId::ChangingClosureKept,
        ErrorId::TwoClosuresChange,
        ErrorId::BoundReceiver,
        ErrorId::RefutablePattern,
        ErrorId::EnvNotGranted,
        ErrorId::UnroundedMoney,
        ErrorId::RoundingNotNamed,
        ErrorId::InexactDivision,
        ErrorId::PlacesLost,
        ErrorId::NoValue,
        ErrorId::ReturnValue,
        ErrorId::InvalidDate,
        ErrorId::DateArithmetic,
        ErrorId::ContractBroken,
        ErrorId::ContractNotAllowed,
        ErrorId::CurrencyTypes,
        ErrorId::WrongCurrency,
        ErrorId::SecretShown,
        ErrorId::RevealNotDeclared,
        ErrorId::MaskTooMuch,
        ErrorId::JsonType,
        ErrorId::MemoryLimit,
        ErrorId::OutputLimit,
        ErrorId::AuditLog,
        ErrorId::EntryMark,
        ErrorId::NotAnEntry,
        ErrorId::EntryArguments,
        ErrorId::HardLimit,
        ErrorId::WorkerEnded,
        ErrorId::NotLocked,
        ErrorId::DatabaseCall,
        ErrorId::DatabaseType,
        ErrorId::DatabaseNotGranted,
        ErrorId::NestedTransaction,
        ErrorId::ApprovalNeeded,
        ErrorId::ApprovalDenied,
        ErrorId::ApprovalCall,
        ErrorId::Sandbox,
        ErrorId::StatementRefused,
        ErrorId::RowsDoNotFit,
        ErrorId::MayBeNull,
        ErrorId::StatementWrites,
        ErrorId::DatabaseNotAsked,
        ErrorId::TextLines,
        ErrorId::UnusedValue,
        ErrorId::DocComment,
    ];

    pub fn code(self) -> &'static str {
        match self {
            ErrorId::UnexpectedChar => "SFR-E0001",
            ErrorId::UnterminatedString => "SFR-E0002",
            ErrorId::InvalidEscape => "SFR-E0003",
            ErrorId::IntOutOfRange => "SFR-E0004",
            ErrorId::Parse => "SFR-E0005",
            ErrorId::UndefinedName => "SFR-E0006",
            ErrorId::DuplicateDef => "SFR-E0007",
            ErrorId::TypeMismatch => "SFR-E0008",
            ErrorId::Arity => "SFR-E0009",
            ErrorId::NotAFunction => "SFR-E0010",
            ErrorId::NotIndexable => "SFR-E0011",
            ErrorId::ImmutableAssign => "SFR-E0012",
            ErrorId::MissingMain => "SFR-E0013",
            ErrorId::DuplicateMain => "SFR-E0014",
            ErrorId::MissingReturn => "SFR-E0015",
            ErrorId::ReturnOutside => "SFR-E0016",
            ErrorId::Unreachable => "SFR-E0017",
            ErrorId::EmptyArray => "SFR-E0018",
            ErrorId::DivByZero => "SFR-E0019",
            ErrorId::Overflow => "SFR-E0020",
            ErrorId::IndexOob => "SFR-E0021",
            ErrorId::NegativeRepeat => "SFR-E0022",
            ErrorId::RecursionLimit => "SFR-E0023",
            ErrorId::Io => "SFR-E0024",
            ErrorId::Internal => "SFR-E0025",
            ErrorId::ConditionNotBool => "SFR-E0026",
            ErrorId::RepeatNotInt => "SFR-E0027",
            ErrorId::UseAfterMove => "SFR-E0028",
            ErrorId::MoveOutOfIndex => "SFR-E0029",
            ErrorId::MoveInLoop => "SFR-E0030",
            ErrorId::RefOutsideParam => "SFR-E0031",
            ErrorId::BorrowPosition => "SFR-E0032",
            ErrorId::BorrowMutability => "SFR-E0033",
            ErrorId::MoveOutOfBorrow => "SFR-E0034",
            ErrorId::BorrowConflict => "SFR-E0035",
            ErrorId::ReturnedBorrowOrigin => "SFR-E0036",
            ErrorId::EmptyPop => "SFR-E0037",
            ErrorId::LoopControlOutside => "SFR-E0038",
            ErrorId::UnknownType => "SFR-E0039",
            ErrorId::NoSuchField => "SFR-E0040",
            ErrorId::StructLiteral => "SFR-E0041",
            ErrorId::RecursiveStruct => "SFR-E0042",
            ErrorId::MatchPattern => "SFR-E0043",
            ErrorId::MatchNotExhaustive => "SFR-E0044",
            ErrorId::InvalidImpl => "SFR-E0045",
            ErrorId::TooDeep => "SFR-E0046",
            ErrorId::InvalidArgument => "SFR-E0047",
            ErrorId::GenericArgs => "SFR-E0048",
            ErrorId::TryMisuse => "SFR-E0049",
            ErrorId::Unhandled => "SFR-E0050",
            ErrorId::ImportError => "SFR-E0051",
            ErrorId::NoArmValue => "SFR-E0052",
            ErrorId::UnknownTrait => "SFR-E0053",
            ErrorId::MissingTraitMethod => "SFR-E0054",
            ErrorId::ExtraTraitMethod => "SFR-E0055",
            ErrorId::TraitMismatch => "SFR-E0056",
            ErrorId::UnsatisfiedBound => "SFR-E0057",
            ErrorId::TooManyInstances => "SFR-E0058",
            ErrorId::AssertFailed => "SFR-E0059",
            ErrorId::InvalidCapture => "SFR-E0060",
            ErrorId::Panic => "SFR-E0061",
            ErrorId::NotConstant => "SFR-E0062",
            ErrorId::StepLimit => "SFR-E0064",
            ErrorId::OrPatternBindings => "SFR-E0065",
            ErrorId::ClosureInference => "SFR-E0069",
            ErrorId::CurrencyMismatch => "SFR-E0070",
            ErrorId::InvalidMoney => "SFR-E0071",
            ErrorId::BoundMethodValue => "SFR-E0073",
            ErrorId::CapabilityDeclaration => "SFR-E0075",
            ErrorId::CapabilityNotGranted => "SFR-E0076",
            ErrorId::NotPublic => "SFR-E0077",
            ErrorId::AliasConflict => "SFR-E0078",
            ErrorId::NotObjectSafe => "SFR-E0079",
            ErrorId::MatchOnDyn => "SFR-E0080",
            ErrorId::InvalidRange => "SFR-E0082",
            ErrorId::Manifest => "SFR-E0083",
            ErrorId::Dependency => "SFR-E0084",
            ErrorId::ImportedNameClash => "SFR-E0085",
            ErrorId::Reexport => "SFR-E0086",
            ErrorId::FormatArgument => "SFR-E0087",
            ErrorId::ChangingClosureKept => "SFR-E0088",
            ErrorId::TwoClosuresChange => "SFR-E0089",
            ErrorId::BoundReceiver => "SFR-E0091",
            ErrorId::RefutablePattern => "SFR-E0092",
            ErrorId::EnvNotGranted => "SFR-E0094",
            ErrorId::UnroundedMoney => "SFR-E0097",
            ErrorId::RoundingNotNamed => "SFR-E0098",
            ErrorId::InexactDivision => "SFR-E0099",
            ErrorId::PlacesLost => "SFR-E0100",
            ErrorId::NoValue => "SFR-E0101",
            ErrorId::ReturnValue => "SFR-E0102",
            ErrorId::InvalidDate => "SFR-E0103",
            ErrorId::DateArithmetic => "SFR-E0104",
            ErrorId::ContractBroken => "SFR-E0105",
            ErrorId::ContractNotAllowed => "SFR-E0106",
            ErrorId::CurrencyTypes => "SFR-E0107",
            ErrorId::WrongCurrency => "SFR-E0108",
            ErrorId::SecretShown => "SFR-E0117",
            ErrorId::RevealNotDeclared => "SFR-E0118",
            ErrorId::MaskTooMuch => "SFR-E0119",
            ErrorId::JsonType => "SFR-E0114",
            ErrorId::MemoryLimit => "SFR-E0109",
            ErrorId::OutputLimit => "SFR-E0110",
            ErrorId::AuditLog => "SFR-E0111",
            ErrorId::EntryMark => "SFR-E0120",
            ErrorId::NotAnEntry => "SFR-E0121",
            ErrorId::EntryArguments => "SFR-E0122",
            ErrorId::HardLimit => "SFR-E0112",
            ErrorId::WorkerEnded => "SFR-E0113",
            ErrorId::NotLocked => "SFR-E0123",
            ErrorId::DatabaseCall => "SFR-E0124",
            ErrorId::DatabaseType => "SFR-E0125",
            ErrorId::DatabaseNotGranted => "SFR-E0126",
            ErrorId::NestedTransaction => "SFR-E0127",
            ErrorId::ApprovalNeeded => "SFR-E0128",
            ErrorId::ApprovalDenied => "SFR-E0129",
            ErrorId::ApprovalCall => "SFR-E0130",
            ErrorId::Sandbox => "SFR-E0132",
            ErrorId::StatementRefused => "SFR-E0133",
            ErrorId::RowsDoNotFit => "SFR-E0134",
            ErrorId::MayBeNull => "SFR-E0135",
            ErrorId::StatementWrites => "SFR-E0136",
            ErrorId::DatabaseNotAsked => "SFR-E0137",
            ErrorId::TextLines => "SFR-E0138",
            ErrorId::UnusedValue => "SFR-E0139",
            ErrorId::DocComment => "SFR-E0145",
        }
    }

    pub fn anchor(self) -> &'static str {
        match self {
            ErrorId::UnexpectedChar => "sfr-e0001",
            ErrorId::UnterminatedString => "sfr-e0002",
            ErrorId::InvalidEscape => "sfr-e0003",
            ErrorId::IntOutOfRange => "sfr-e0004",
            ErrorId::Parse => "sfr-e0005",
            ErrorId::UndefinedName => "sfr-e0006",
            ErrorId::DuplicateDef => "sfr-e0007",
            ErrorId::TypeMismatch => "sfr-e0008",
            ErrorId::Arity => "sfr-e0009",
            ErrorId::NotAFunction => "sfr-e0010",
            ErrorId::NotIndexable => "sfr-e0011",
            ErrorId::ImmutableAssign => "sfr-e0012",
            ErrorId::MissingMain => "sfr-e0013",
            ErrorId::DuplicateMain => "sfr-e0014",
            ErrorId::MissingReturn => "sfr-e0015",
            ErrorId::ReturnOutside => "sfr-e0016",
            ErrorId::Unreachable => "sfr-e0017",
            ErrorId::EmptyArray => "sfr-e0018",
            ErrorId::DivByZero => "sfr-e0019",
            ErrorId::Overflow => "sfr-e0020",
            ErrorId::IndexOob => "sfr-e0021",
            ErrorId::NegativeRepeat => "sfr-e0022",
            ErrorId::RecursionLimit => "sfr-e0023",
            ErrorId::Io => "sfr-e0024",
            ErrorId::Internal => "sfr-e0025",
            ErrorId::ConditionNotBool => "sfr-e0026",
            ErrorId::RepeatNotInt => "sfr-e0027",
            ErrorId::UseAfterMove => "sfr-e0028",
            ErrorId::MoveOutOfIndex => "sfr-e0029",
            ErrorId::MoveInLoop => "sfr-e0030",
            ErrorId::RefOutsideParam => "sfr-e0031",
            ErrorId::BorrowPosition => "sfr-e0032",
            ErrorId::BorrowMutability => "sfr-e0033",
            ErrorId::MoveOutOfBorrow => "sfr-e0034",
            ErrorId::BorrowConflict => "sfr-e0035",
            ErrorId::ReturnedBorrowOrigin => "sfr-e0036",
            ErrorId::EmptyPop => "sfr-e0037",
            ErrorId::LoopControlOutside => "sfr-e0038",
            ErrorId::UnknownType => "sfr-e0039",
            ErrorId::NoSuchField => "sfr-e0040",
            ErrorId::StructLiteral => "sfr-e0041",
            ErrorId::RecursiveStruct => "sfr-e0042",
            ErrorId::MatchPattern => "sfr-e0043",
            ErrorId::MatchNotExhaustive => "sfr-e0044",
            ErrorId::InvalidImpl => "sfr-e0045",
            ErrorId::TooDeep => "sfr-e0046",
            ErrorId::InvalidArgument => "sfr-e0047",
            ErrorId::GenericArgs => "sfr-e0048",
            ErrorId::TryMisuse => "sfr-e0049",
            ErrorId::Unhandled => "sfr-e0050",
            ErrorId::ImportError => "sfr-e0051",
            ErrorId::NoArmValue => "sfr-e0052",
            ErrorId::UnknownTrait => "sfr-e0053",
            ErrorId::MissingTraitMethod => "sfr-e0054",
            ErrorId::ExtraTraitMethod => "sfr-e0055",
            ErrorId::TraitMismatch => "sfr-e0056",
            ErrorId::UnsatisfiedBound => "sfr-e0057",
            ErrorId::TooManyInstances => "sfr-e0058",
            ErrorId::AssertFailed => "sfr-e0059",
            ErrorId::InvalidCapture => "sfr-e0060",
            ErrorId::Panic => "sfr-e0061",
            ErrorId::NotConstant => "sfr-e0062",
            ErrorId::StepLimit => "sfr-e0064",
            ErrorId::OrPatternBindings => "sfr-e0065",
            ErrorId::ClosureInference => "sfr-e0069",
            ErrorId::CurrencyMismatch => "sfr-e0070",
            ErrorId::InvalidMoney => "sfr-e0071",
            ErrorId::BoundMethodValue => "sfr-e0073",
            ErrorId::CapabilityDeclaration => "sfr-e0075",
            ErrorId::CapabilityNotGranted => "sfr-e0076",
            ErrorId::NotPublic => "sfr-e0077",
            ErrorId::AliasConflict => "sfr-e0078",
            ErrorId::NotObjectSafe => "sfr-e0079",
            ErrorId::MatchOnDyn => "sfr-e0080",
            ErrorId::InvalidRange => "sfr-e0082",
            ErrorId::Manifest => "sfr-e0083",
            ErrorId::Dependency => "sfr-e0084",
            ErrorId::ImportedNameClash => "sfr-e0085",
            ErrorId::Reexport => "sfr-e0086",
            ErrorId::FormatArgument => "sfr-e0087",
            ErrorId::ChangingClosureKept => "sfr-e0088",
            ErrorId::TwoClosuresChange => "sfr-e0089",
            ErrorId::BoundReceiver => "sfr-e0091",
            ErrorId::RefutablePattern => "sfr-e0092",
            ErrorId::EnvNotGranted => "sfr-e0094",
            ErrorId::UnroundedMoney => "sfr-e0097",
            ErrorId::RoundingNotNamed => "sfr-e0098",
            ErrorId::InexactDivision => "sfr-e0099",
            ErrorId::PlacesLost => "sfr-e0100",
            ErrorId::NoValue => "sfr-e0101",
            ErrorId::ReturnValue => "sfr-e0102",
            ErrorId::InvalidDate => "sfr-e0103",
            ErrorId::DateArithmetic => "sfr-e0104",
            ErrorId::ContractBroken => "sfr-e0105",
            ErrorId::ContractNotAllowed => "sfr-e0106",
            ErrorId::CurrencyTypes => "sfr-e0107",
            ErrorId::WrongCurrency => "sfr-e0108",
            ErrorId::SecretShown => "sfr-e0117",
            ErrorId::RevealNotDeclared => "sfr-e0118",
            ErrorId::MaskTooMuch => "sfr-e0119",
            ErrorId::JsonType => "sfr-e0114",
            ErrorId::MemoryLimit => "sfr-e0109",
            ErrorId::OutputLimit => "sfr-e0110",
            ErrorId::AuditLog => "sfr-e0111",
            ErrorId::EntryMark => "sfr-e0120",
            ErrorId::NotAnEntry => "sfr-e0121",
            ErrorId::EntryArguments => "sfr-e0122",
            ErrorId::HardLimit => "sfr-e0112",
            ErrorId::WorkerEnded => "sfr-e0113",
            ErrorId::NotLocked => "sfr-e0123",
            ErrorId::DatabaseCall => "sfr-e0124",
            ErrorId::DatabaseType => "sfr-e0125",
            ErrorId::DatabaseNotGranted => "sfr-e0126",
            ErrorId::NestedTransaction => "sfr-e0127",
            ErrorId::ApprovalNeeded => "sfr-e0128",
            ErrorId::ApprovalDenied => "sfr-e0129",
            ErrorId::ApprovalCall => "sfr-e0130",
            ErrorId::Sandbox => "sfr-e0132",
            ErrorId::StatementRefused => "sfr-e0133",
            ErrorId::RowsDoNotFit => "sfr-e0134",
            ErrorId::MayBeNull => "sfr-e0135",
            ErrorId::StatementWrites => "sfr-e0136",
            ErrorId::DatabaseNotAsked => "sfr-e0137",
            ErrorId::TextLines => "sfr-e0138",
            ErrorId::UnusedValue => "sfr-e0139",
            ErrorId::DocComment => "sfr-e0145",
        }
    }

    pub fn category(self) -> Category {
        match self {
            ErrorId::UnexpectedChar
            | ErrorId::UnterminatedString
            | ErrorId::TextLines
            | ErrorId::InvalidEscape
            | ErrorId::IntOutOfRange => Category::Lex,
            ErrorId::Parse | ErrorId::TooDeep => Category::Parse,
            ErrorId::UndefinedName
            | ErrorId::DuplicateDef
            | ErrorId::OrPatternBindings
            | ErrorId::NotPublic
            | ErrorId::AliasConflict
            | ErrorId::ImportedNameClash
            | ErrorId::Reexport => Category::Name,
            ErrorId::TypeMismatch
            | ErrorId::Arity
            | ErrorId::NotAFunction
            | ErrorId::NotIndexable
            | ErrorId::EmptyArray
            | ErrorId::ConditionNotBool
            | ErrorId::RepeatNotInt
            | ErrorId::NoSuchField
            | ErrorId::StructLiteral
            | ErrorId::MatchPattern
            | ErrorId::RefutablePattern
            | ErrorId::GenericArgs
            | ErrorId::TryMisuse
            | ErrorId::NoArmValue
            | ErrorId::UnsatisfiedBound
            | ErrorId::ClosureInference
            | ErrorId::BoundMethodValue
            | ErrorId::BoundReceiver
            | ErrorId::UnroundedMoney
            | ErrorId::RoundingNotNamed
            | ErrorId::InexactDivision
            | ErrorId::NoValue
            | ErrorId::ReturnValue
            | ErrorId::UnusedValue
            | ErrorId::DateArithmetic
            | ErrorId::CurrencyTypes
            | ErrorId::JsonType
            | ErrorId::NotObjectSafe
            | ErrorId::MatchOnDyn
            | ErrorId::InvalidRange
            | ErrorId::FormatArgument => Category::Type,
            ErrorId::UnknownType | ErrorId::UnknownTrait => Category::Name,
            ErrorId::RecursiveStruct
            | ErrorId::MatchNotExhaustive
            | ErrorId::InvalidImpl
            | ErrorId::MissingTraitMethod
            | ErrorId::ExtraTraitMethod
            | ErrorId::TraitMismatch
            | ErrorId::TooManyInstances
            | ErrorId::NotConstant => Category::Structure,
            ErrorId::ImmutableAssign => Category::Assignment,
            ErrorId::RefOutsideParam => Category::Type,
            ErrorId::UseAfterMove
            | ErrorId::MoveOutOfIndex
            | ErrorId::MoveInLoop
            | ErrorId::BorrowPosition
            | ErrorId::BorrowMutability
            | ErrorId::MoveOutOfBorrow
            | ErrorId::BorrowConflict
            | ErrorId::ReturnedBorrowOrigin
            | ErrorId::InvalidCapture
            | ErrorId::ChangingClosureKept
            | ErrorId::TwoClosuresChange => Category::Ownership,
            ErrorId::MissingMain
            | ErrorId::DuplicateMain
            | ErrorId::MissingReturn
            | ErrorId::ReturnOutside
            | ErrorId::Unreachable
            | ErrorId::LoopControlOutside
            | ErrorId::ImportError => Category::Structure,
            ErrorId::DivByZero
            | ErrorId::Overflow
            | ErrorId::IndexOob
            | ErrorId::NegativeRepeat
            | ErrorId::RecursionLimit
            | ErrorId::EmptyPop
            | ErrorId::InvalidArgument
            | ErrorId::Unhandled
            | ErrorId::AssertFailed
            | ErrorId::Panic
            | ErrorId::StepLimit
            | ErrorId::CurrencyMismatch
            | ErrorId::InvalidMoney
            | ErrorId::PlacesLost
            | ErrorId::InvalidDate
            | ErrorId::WrongCurrency
            | ErrorId::Internal => Category::Runtime,
            ErrorId::Io => Category::Io,
            ErrorId::CapabilityDeclaration
            | ErrorId::CapabilityNotGranted
            | ErrorId::EnvNotGranted
            | ErrorId::RevealNotDeclared => Category::Capability,
            ErrorId::SecretShown | ErrorId::MaskTooMuch => Category::Secret,
            ErrorId::Manifest | ErrorId::Dependency | ErrorId::NotLocked => Category::Package,
            ErrorId::ContractBroken | ErrorId::ContractNotAllowed => Category::Contract,
            ErrorId::MemoryLimit | ErrorId::OutputLimit | ErrorId::HardLimit => Category::Limit,
            ErrorId::AuditLog => Category::Audit,
            ErrorId::EntryMark | ErrorId::DocComment => Category::Structure,
            ErrorId::NotAnEntry | ErrorId::EntryArguments => Category::Call,
            ErrorId::WorkerEnded => Category::Internal,
            ErrorId::DatabaseCall
            | ErrorId::DatabaseType
            | ErrorId::NestedTransaction
            | ErrorId::StatementRefused
            | ErrorId::RowsDoNotFit
            | ErrorId::MayBeNull
            | ErrorId::StatementWrites
            | ErrorId::DatabaseNotAsked => Category::Database,
            ErrorId::DatabaseNotGranted | ErrorId::Sandbox => Category::Capability,
            ErrorId::ApprovalNeeded | ErrorId::ApprovalDenied | ErrorId::ApprovalCall => {
                Category::Approval
            }
        }
    }

    pub fn docs_ref(self) -> String {
        format!("docs/diagnostics.md#{}", self.anchor())
    }
}

/// Diagnostic severity. Every id is an error but for `SFR-E0135`, which
/// `sarfar db check` gives as a warning (v0.91), as it can `SFR-E0137`, and
/// `SFR-E0145` (v0.94), which is about a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// Machine-readable grouping. Serialized as a lowercase string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Lex,
    Parse,
    Name,
    Type,
    Assignment,
    Structure,
    Runtime,
    Io,
    Ownership,
    /// `@allow` declarations and the run's grant (v0.52).
    Capability,
    /// `sarfar.toml` and dependencies (v0.59).
    Package,
    /// `requires`, `ensures`, and `invariant` clauses (v0.74): one that
    /// does not hold when the program runs, or one the checker refuses.
    Contract,
    /// Secret values (v0.76): one that would be shown or read, or a
    /// `mask` that would show too much of one.
    Secret,
    /// The memory budget and the output cap of a run (v0.79).
    Limit,
    /// The audit log of a run (v0.79).
    Audit,
    /// A call of an entry refused for what the caller passed (this
    /// version): a function that is not an entry, or arguments that are
    /// not what its parameters and its `requires` clauses accept.
    Call,
    /// The worker process of a command ended abnormally (`SFR-E0113`):
    /// not a finding about the program.
    Internal,
    /// Databases (v0.86): a statement or a type one cannot take, or a
    /// transaction inside another.
    Database,
    /// Approvals by a person (v0.87).
    Approval,
}

/// One diagnostic. Human text and JSON are renderings of this struct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub id: String,
    pub severity: Severity,
    pub category: Category,
    /// Cut at [`MAX_TEXT_CHARS`] wherever it is built, rendered, or
    /// written as JSON (v0.79), as are the types, the missing case, and
    /// the fix.
    #[serde(serialize_with = "bounded_text")]
    pub message: String,
    pub file: String,
    pub span: Span,
    /// The source line containing `span.start` (without the trailing
    /// newline). A line of more than [`SNIPPET_CHARS`] characters is
    /// shown as that many around the place, with `…` where it was cut
    /// (v0.79).
    #[serde(serialize_with = "bounded_snippet")]
    pub snippet: String,
    /// Expected type, or a short expectation phrase. Null when this is not a type diagnostic.
    #[serde(serialize_with = "bounded_option")]
    pub expected_type: Option<String>,
    /// Actual type, or a short description of the value that was found. Null when not applicable.
    #[serde(serialize_with = "bounded_option")]
    pub actual_type: Option<String>,
    /// For `SFR-E0044` on a tuple (v0.64): one value no arm matches,
    /// written as a pattern, such as `(false, _)`. Human output shows it as
    /// `missing case:` in place of `actual type:`; `actual_type` still holds
    /// it, as in v0.37 to v0.63. Left out of the JSON otherwise.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "bounded_option"
    )]
    pub missing_case: Option<String>,
    #[serde(serialize_with = "bounded_option")]
    pub suggested_fix: Option<String>,
    /// Repository-relative documentation reference.
    pub docs: String,
}

impl Diagnostic {
    pub fn new(
        file: &str,
        source: &str,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggested_fix: Option<String>,
    ) -> Self {
        Self {
            id: id.code().to_string(),
            severity: Severity::Error,
            category: id.category(),
            message: cut_owned(message.into()),
            file: file.to_string(),
            span,
            snippet: snippet_line(source, span),
            expected_type: None,
            actual_type: None,
            missing_case: None,
            suggested_fix: suggested_fix.map(cut_owned),
            docs: id.docs_ref(),
        }
    }

    pub fn with_types(mut self, expected: Option<String>, actual: Option<String>) -> Self {
        self.expected_type = expected.map(cut_owned);
        self.actual_type = actual.map(cut_owned);
        self
    }
}

/// How many characters a diagnostic's message, fix, types, or missing
/// case may have (v0.79). A longer one is cut where the diagnostic is
/// built, and again where it is rendered or written as JSON, so no
/// diagnostic, built now or by code written later, can carry more:
/// whatever value of the program it quotes, its text is bounded.
pub const MAX_TEXT_CHARS: usize = 4096;

/// How many characters of the source line a diagnostic shows (v0.79):
/// 80 before the place it points at, the rest after.
pub const SNIPPET_CHARS: usize = 240;
const SNIPPET_BEFORE: usize = 80;

/// `text`, or its first [`MAX_TEXT_CHARS`] characters and how long it was.
pub fn cut_text(text: &str) -> std::borrow::Cow<'_, str> {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        None => std::borrow::Cow::Borrowed(text),
        Some((at, _)) => {
            let total = text.chars().count();
            std::borrow::Cow::Owned(format!("{}… [cut: {total} characters in all]", &text[..at]))
        }
    }
}

fn cut_owned(text: String) -> String {
    match cut_text(&text) {
        std::borrow::Cow::Borrowed(_) => text,
        std::borrow::Cow::Owned(cut) => cut,
    }
}

/// The part of a source line a diagnostic shows for a place at `column`,
/// and how many characters of the line come before it.
fn snippet_window(line: &str, column: u32) -> (std::borrow::Cow<'_, str>, usize) {
    if line.chars().nth(SNIPPET_CHARS).is_none() {
        return (std::borrow::Cow::Borrowed(line), 0);
    }
    let start = (column.max(1) as usize - 1).saturating_sub(SNIPPET_BEFORE);
    let mut shown: String = line.chars().skip(start).take(SNIPPET_CHARS).collect();
    if line.chars().nth(start + SNIPPET_CHARS).is_some() {
        shown.push('…');
    }
    if start > 0 {
        shown.insert(0, '…');
    }
    (std::borrow::Cow::Owned(shown), start)
}

fn bounded_text<S: serde::Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&cut_text(text))
}

fn bounded_option<S: serde::Serializer>(
    text: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match text {
        Some(text) => serializer.serialize_some(cut_text(text).as_ref()),
        None => serializer.serialize_none(),
    }
}

fn bounded_snippet<S: serde::Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
    // A snippet built by `snippet_line` is short already; one written
    // some other way is cut like any text.
    serializer.serialize_str(&cut_text(text))
}

/// Result of `check` or `run`. `stdout` is program output (empty for `check`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub stdout: String,
    pub diagnostics: Vec<Diagnostic>,
    /// The `@allow` declarations of the file that was checked or run
    /// (v0.52), in source order. Left out of the JSON when there are none,
    /// so a program without declarations reports exactly what it did
    /// before.
    #[serde(default, skip_serializing_if = "<[_]>::is_empty")]
    pub capabilities: Box<[Capability]>,
    /// What the command found about `sarfar.lock` (v0.59), when it ran in
    /// a package and the lock was not current. Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Box<LockNote>>,
    /// The audit records of a run that asked for them in the report
    /// (v0.79, [`crate::AuditTo::Report`]). Left out when there are none.
    #[serde(default, skip_serializing_if = "<[_]>::is_empty")]
    pub audit: Box<[crate::chain::ChainedRecord]>,
    /// The hash of the last record of the run's audit log, its seal, for
    /// the host to keep away from the log. Left out without a log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_seal: Option<Box<String>>,
    /// What a person is asked, or said no to, when the run stopped at a call
    /// of `require_approval` (v0.87). Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<Box<crate::approvals::Pending>>,
    /// What a reviewer reads before running the program (v0.79): given by
    /// a strict check of a program that checks. Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Box<crate::review::Review>>,
}

impl Report {
    pub fn success(stdout: impl Into<String>) -> Self {
        Self {
            ok: true,
            stdout: stdout.into(),
            diagnostics: Vec::new(),
            capabilities: Box::default(),
            lock: None,
            audit: Box::default(),
            audit_seal: None,
            approval: None,
            review: None,
        }
    }

    pub fn failure(stdout: impl Into<String>, diagnostics: Vec<Diagnostic>) -> Self {
        Self {
            ok: false,
            stdout: stdout.into(),
            diagnostics,
            capabilities: Box::default(),
            lock: None,
            audit: Box::default(),
            audit_seal: None,
            approval: None,
            review: None,
        }
    }

    /// The same report, listing `capabilities` (v0.52).
    pub fn with_capabilities(mut self, capabilities: Vec<Capability>) -> Self {
        self.capabilities = capabilities.into();
        self
    }
}

/// Process exit code for a report.
///
/// `0` success, `1` language diagnostics, `3` I/O (`SFR-E0024`), `6` when
/// the worker process was stopped by a hard limit or ended abnormally
/// (`SFR-E0112`, `SFR-E0113`).
/// Usage errors and unimplemented commands are exit `2` and are produced by the CLI.
pub fn report_exit_code(report: &Report) -> i32 {
    let outside = [ErrorId::HardLimit.code(), ErrorId::WorkerEnded.code()];
    if report.ok {
        0
    } else if report
        .diagnostics
        .iter()
        .any(|d| outside.contains(&d.id.as_str()))
    {
        6
    } else if report
        .diagnostics
        .iter()
        .any(|d| d.id == ErrorId::Io.code())
    {
        3
    } else {
        report
            .diagnostics
            .iter()
            .find_map(|d| approval_exit_code(&d.id))
            .unwrap_or(1)
    }
}

/// The exit code of a run that ended at a step a person has to approve
/// (v0.87): 7 when nobody did yet, so that it may be started again later, and
/// 8 when a person said no.
pub(crate) fn approval_exit_code(id: &str) -> Option<i32> {
    match id {
        id if id == ErrorId::ApprovalNeeded.code() => Some(7),
        id if id == ErrorId::ApprovalDenied.code() => Some(8),
        _ => None,
    }
}

/// The line of `source` that holds `span.start`, without its line break;
/// empty when there is no such line. `\n`, `\r\n`, and a lone `\r` end
/// lines (v0.47), as in the lexer.
pub fn snippet_line(source: &str, span: Span) -> String {
    let line = LineIndex::new(source)
        .line(span.start.line)
        .unwrap_or_default();
    snippet_window(line, span.start.column).0.into_owned()
}

/// Render diagnostics for a terminal. Program stdout is not included.
pub fn render_human(diagnostics: &[Diagnostic]) -> String {
    let mut out = String::new();
    for (i, d) in diagnostics.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&render_one(d));
    }
    out
}

fn render_one(d: &Diagnostic) -> String {
    let sev = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let mut out = format!("{sev}[{}]: {}\n", d.id, cut_text(&d.message));
    out.push_str(&format!(
        "  --> {}:{}:{}\n",
        d.file, d.span.start.line, d.span.start.column
    ));
    // One gutter width for the whole diagnostic (v0.63): that of the line
    // number it shows, the one in `-->` when it shows no line.
    let line_no = d.span.start.line.to_string();
    let blank = " ".repeat(line_no.len());
    if !d.snippet.is_empty() {
        // A snippet `snippet_line` cut (v0.79) starts with `…` and the
        // characters before the window are not shown: the carets move
        // left by as many, and stop at the window's end.
        let windowed =
            d.snippet.starts_with('…') && d.span.start.column.max(1) as usize - 1 > SNIPPET_BEFORE;
        let (snippet, skipped) = if windowed {
            let skipped = d.span.start.column.max(1) as usize - 1 - SNIPPET_BEFORE;
            (std::borrow::Cow::Borrowed(d.snippet.as_str()), skipped)
        } else {
            snippet_window(&d.snippet, d.span.start.column)
        };
        // The `…` before the window takes one column.
        let marker = usize::from(skipped > 0);
        let shown = snippet.chars().count();
        out.push_str(&format!("{blank} |\n"));
        // One character for one, so that the carets stay below theirs, and
        // none that moves the cursor or turns the line.
        let snippet: String = snippet
            .chars()
            .map(|c| match c {
                '\t' => c,
                c if crate::json::unprintable(c) => '\u{fffd}',
                c => c,
            })
            .collect();
        out.push_str(&format!("{line_no} | {snippet}\n"));
        let start_col = d.span.start.column.max(1) as usize - skipped + marker;
        let mut len = if d.span.end.line > d.span.start.line {
            shown.saturating_sub(start_col - 1).max(1)
        } else {
            d.span.end.column.saturating_sub(d.span.start.column) as usize
        };
        len = len.min(shown.saturating_sub(start_col - 1).max(1));
        if len == 0 {
            len = 1;
        }
        let spaces = " ".repeat(start_col - 1);
        let carets = "^".repeat(len);
        out.push_str(&format!("{blank} | {spaces}{carets}\n"));
    }
    out.push_str(&format!("{blank} |\n"));
    if let Some(expected) = &d.expected_type {
        out.push_str(&format!(
            "{blank} = expected type: {}\n",
            cut_text(expected)
        ));
    }
    // A missing case (v0.64) is not a type: it takes the place of
    // `actual type`, which holds the same text.
    if let Some(case) = &d.missing_case {
        out.push_str(&format!("{blank} = missing case: {}\n", cut_text(case)));
    } else if let Some(actual) = &d.actual_type {
        out.push_str(&format!("{blank} = actual type: {}\n", cut_text(actual)));
    }
    if let Some(fix) = &d.suggested_fix {
        out.push_str(&format!("{blank} = suggested fix: {}\n", cut_text(fix)));
    }
    out.push_str(&format!("{blank} = docs: {}\n", d.docs));
    out
}

/// Read-error diagnostic used by the CLI when the source file cannot be loaded.
pub fn io_diagnostic(path: &str, detail: &str) -> Diagnostic {
    Diagnostic::new(
        path,
        "",
        ErrorId::Io,
        Span::point(1, 1),
        format!("cannot read `{path}`: {detail}"),
        Some(
            "Check that the path exists and is a readable UTF-8 text file ending in .sfr."
                .to_string(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::Pos;

    #[test]
    fn ids_are_unique_and_documented() {
        let docs = include_str!("../../../docs/diagnostics.md");
        let mut seen = std::collections::BTreeSet::new();
        for id in ErrorId::ALL {
            assert!(seen.insert(id.code()), "duplicate {}", id.code());
            assert!(docs.contains(id.code()), "docs missing {}", id.code());
            assert!(
                docs.contains(id.anchor()),
                "docs missing anchor {}",
                id.anchor()
            );
        }
        assert_eq!(seen.len(), 126);
    }

    #[test]
    fn diagnostic_json_round_trip() {
        let d = Diagnostic::new(
            "broken.sfr",
            "main {\n    echo(nope)\n}\n",
            ErrorId::UndefinedName,
            Span::new(Pos::new(2, 10), Pos::new(2, 14)),
            "undefined name `nope`",
            Some("Bind `nope` before using it, for example `nope := ...`.".into()),
        );
        let json = serde_json::to_string(&d).unwrap();
        let back: Diagnostic = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
        assert!(back.expected_type.is_none());
        assert!(back.actual_type.is_none());
        assert_eq!(back.snippet, "    echo(nope)");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(value["expected_type"].is_null());
        assert!(value["actual_type"].is_null());
        assert_eq!(value["id"], "SFR-E0006");
        assert_eq!(value["severity"], "error");
        assert_eq!(value["category"], "name");
    }

    #[test]
    fn human_renderer_includes_caret_and_docs() {
        let d = Diagnostic::new(
            "broken.sfr",
            "main {\n    echo(nope)\n}\n",
            ErrorId::UndefinedName,
            Span::new(Pos::new(2, 10), Pos::new(2, 14)),
            "undefined name `nope`",
            Some("Bind it first.".into()),
        );
        let text = render_human(&[d]);
        assert!(text.contains("error[SFR-E0006]: undefined name `nope`"));
        assert!(text.contains("--> broken.sfr:2:10"));
        assert!(text.contains("^^^^"));
        assert!(text.contains("docs/diagnostics.md#sfr-e0006"));
        assert!(text.contains("suggested fix:"));
    }
}
