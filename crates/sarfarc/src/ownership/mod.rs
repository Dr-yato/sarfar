//! Move and borrow checker for SARFAR v0.25.
//!
//! Runs after a clean typecheck and before the interpreter. Scalars, `string`
//! (v0.68), ranges, and function values are copied (`Type::is_copy`). `[T]`,
//! maps, sets, tuples, structs, enums, and `dyn` values are moved.
//! `clone(expr)` is an explicit deep copy. See `docs/memory-safety.md`.
//!
//! Borrows are second-class. The type checker only lets `&x` / `&mut x` appear
//! as a call argument or a `for` source, and `&T` only as a parameter type. So a
//! loan lives exactly as long as one call or one loop, and this pass only has to
//! check three things:
//!
//! - nothing is moved out of a borrow (`SFR-E0034`),
//! - within one call, a `&mut x` is the only mention of `x`, and a `&x` is not
//!   next to a move of `x` (`SFR-E0035`),
//! - inside `for v in &xs`, `xs` is not assigned or mutably borrowed (`SFR-E0035`).
//!
//! A closure that changes a capture (v0.62) lends it as `&mut` where it is
//! made, and must be written straight as an argument for a parameter that
//! only calls it (`escapes.rs`, `SFR-E0088`), so that loan, too, lasts one
//! call; two such closures changing one local in a call are `SFR-E0089`.
//!
//! Moves are followed path by path (v0.69): a path ends at `return`,
//! `panic`, `break`, or `continue`, and an ended path adds nothing where
//! branches meet. A move of an outer value inside a loop waits on its path
//! and is `SFR-E0030` only if the path reaches the next iteration.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::span::Span;

mod escapes;
mod last_use;
mod loans;

use last_use::last_use;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Consume a non-copy place. Copy places stay.
    Move,
    /// Deep-copy a place and leave it in place.
    Read,
    /// Lend the place to a call or a loop. Nothing moves.
    Borrow { mutable: bool },
}

/// How a call argument touches a binding.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Touch {
    Read,
    Move,
    Shared,
    Exclusive,
    /// Assigned, or assigned into, by a statement inside the argument
    /// (v0.72), such as `xs = [1]` in a branch of an `if` used as a value.
    Write,
}

struct Mention {
    /// Scope index that owns the binding, so a shadowing name is a different binding.
    scope: usize,
    name: String,
    arg: usize,
    touch: Touch,
    span: Span,
    /// The loan of a closure that changes the binding (v0.62).
    by_closure: bool,
    /// The mention was made inside a call, nested in the argument, that
    /// returns an owned value (v0.72). A loan made there is over before
    /// the call this mention is recorded for begins: nothing owned holds
    /// a borrow.
    ended: bool,
    /// What a move of the binding goes into (v0.91.1).
    to: Taker,
}

/// What a non-copy part of a stored value is moved into (v0.72), for the
/// fix of `SFR-E0029`.
enum MoveSite {
    /// `name := place`, without `mut` or a type: a borrow local compiles.
    Let(String),
    /// `for pattern in place`: a loop over `&place` compiles.
    For(String),
}

/// Where a closure that changes a capture (v0.62) is written.
enum Site<'a> {
    /// Straight as argument `index` of a call of `callee`, a declared
    /// function, or of a function value when `callee` is `None`.
    Arg {
        callee: Option<&'a str>,
        index: usize,
    },
    /// Anywhere else: bound, returned, stored, or called where it is written.
    Kept,
}

/// A live loan of a binding: lent to a `for` loop over `&xs` / `&mut xs`, or
/// held by a borrow local (`r := &xs`) until the end of its block.
struct Loan {
    scope: usize,
    name: String,
    exclusive: bool,
    /// Who holds the loan, for messages: "a `for` loop" or "`r`".
    holder: String,
    /// Scope index whose end releases the loan. `None` for a loop, which
    /// releases it explicitly when the loop ends.
    region: Option<usize>,
    /// For a borrow local: index, in its block, of the last statement that uses
    /// it or anything borrowed from it. The loan ends after that statement (v0.9).
    until: Option<usize>,
}

/// Mentions collected while checking one call's arguments.
struct CallCx {
    /// Number of scopes open when the call began. A binding declared later,
    /// inside an `if` / `match` argument, is not shared between arguments.
    floor: usize,
    arg: usize,
    mentions: Vec<Mention>,
    /// The call returns `&T` or `&mut T`, which carries the loans of its
    /// arguments into the call around it (rule 12).
    returns_borrow: bool,
}

/// A move of a binding declared outside the innermost loop (v0.69). It is
/// `SFR-E0030` only if the path it is on reaches that loop's next
/// iteration, so it waits until the path ends: a `return` or a `panic`
/// drops it, the end of the body or a `continue` reports it, and a `break`
/// carries it to the loops further out.
#[derive(Clone)]
struct LoopMove {
    name: String,
    ty: Type,
    span: Span,
    /// `loop_depth` of the binding.
    intro: u32,
    /// The innermost loop level it would cross. A `break` lowers it.
    depth: u32,
    /// Where it goes among the diagnostics, so they stay in source order.
    order: usize,
    /// What took the value, for the fix.
    to: Taker,
}

/// What a value was moved into, for the fixes of `SFR-E0028` and
/// `SFR-E0030` (v0.81).
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Taker {
    /// Argument `index` of a call of the declared function `callee`,
    /// written as the name alone.
    Param { callee: String, index: usize },
    /// A closure that uses it.
    Closure,
    /// Anything else: a field, an element, another local, a loop.
    Other,
}

/// One move of a value: where, and into what.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) span: Span,
    pub(crate) to: Taker,
}

/// The moves behind one `SFR-E0028` or `SFR-E0030` (v0.81), for
/// `moved_fix.rs`, which writes the fix.
#[derive(Clone)]
pub(crate) struct Blame {
    /// The local or parameter that was moved.
    pub(crate) name: String,
    /// Every move that may have happened before the use, or the one move
    /// in a loop.
    pub(crate) moves: Vec<Taken>,
    /// A name for a copy that nothing in scope has.
    pub(crate) copy: String,
}

/// A function that takes a value which is used again, or which is not the
/// caller's to give (v0.91.1): `lend.rs` lends it instead when the function
/// only reads it.
#[derive(Clone)]
pub(crate) struct Want {
    /// The diagnostic it is about.
    pub(crate) at: Span,
    /// The argument that hands the value over.
    pub(crate) call: Span,
    pub(crate) func: String,
    pub(crate) index: usize,
}

/// What [`check_moves`] found.
pub(crate) struct Moves {
    /// The diagnostics in source order, each with the moves behind it when
    /// it is about a moved value.
    pub(crate) found: Vec<(Diagnostic, Option<Blame>)>,
    /// For the diagnostics that would not be there if functions only
    /// borrowed what they take: these functions.
    pub(crate) wants: Vec<Want>,
    /// Parameters that may as well be lent then: the ones that a value
    /// which was moved already goes to, and the ones that a body uses again
    /// after it took them itself.
    pub(crate) hints: Vec<Want>,
    /// For a `SFR-E0035` between two arguments, the parameters they go to.
    pub(crate) blocked: Vec<Want>,
    /// Where each diagnostic is, also those past the cap.
    pub(crate) spans: HashSet<Span>,
    /// Every parameter that a function hands on, whole, to another one.
    pub(crate) hands: Vec<Hand>,
    /// The borrow that a `SFR-E0034` is about, by the span of the
    /// diagnostic.
    pub(crate) borrowed: HashMap<Span, String>,
}

/// `func` hands its own parameter `param` to the function that `to` names
/// (v0.91.1).
pub(crate) struct Hand {
    pub(crate) func: String,
    pub(crate) param: String,
    pub(crate) to: Want,
}

/// Moves remembered for one binding, at most: a use after more of them
/// names the first few.
const MAX_TAKEN: usize = 8;

/// Whether a binding is live, `None`, or else the moves that took its
/// value. Shared between the states of the paths, so that a state costs no
/// more than one that only knew whether the value is there.
type Moved = Option<Rc<[Taken]>>;

/// The state of one path through a function body (v0.69): which bindings
/// are live, the moves in loops still waiting, and whether the path has
/// ended (`return`, `panic`, `break`, `continue`) before the point checked.
#[derive(Clone)]
struct PathState {
    live: Vec<HashMap<Rc<str>, Moved>>,
    pending: Vec<LoopMove>,
    ended: bool,
}

/// One loop being checked: the states of the paths that leave it by
/// `break`, or go round again by `continue` or the end of the body, which
/// meet after the loop.
struct LoopCx {
    exits: Vec<PathState>,
    /// Number of scopes open outside the loop.
    floor: usize,
}

struct Slot {
    ty: Type,
    moved: Moved,
    /// `loop_depth` of the block that introduced this binding.
    intro_depth: u32,
}

pub(crate) fn check_moves(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
) -> Moves {
    let mut cx = Checker {
        wants: Vec::new(),
        hints: Vec::new(),
        blocked: Vec::new(),
        spans: HashSet::new(),
        hands: Vec::new(),
        func: None,
        borrowed: HashMap::new(),
        looked_ahead: 0,
        file: file.to_string(),
        source: source.to_string(),
        types,
        diagnostics: Vec::new(),
        scopes: Vec::new(),
        loop_depth: 0,
        calls: Vec::new(),
        loop_borrows: Vec::new(),
        user_fns: user_functions(program),
        borrow_fns: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(func) if func.ret.is_ref() => Some(func.name.clone()),
                _ => None,
            })
            .collect(),
        in_guard: false,
        call_only: escapes::call_only_params(program),
        trait_methods: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(func) if func.body.stmts.is_empty() => Some(func.name.clone()),
                _ => None,
            })
            .collect(),
        closure_loan: false,
        pending: Vec::new(),
        into: Taker::Other,
        ended: false,
        loops: Vec::new(),
        order: 0,
        reported: HashSet::new(),
        move_site: None,
        writing: false,
        name_site: None,
        in_contract: None,
        capturing: false,
        guarded: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(decl) if !decl.invariants.is_empty() => Some(decl.name.clone()),
                _ => None,
            })
            .collect(),
    };
    for item in &program.items {
        match item {
            Item::Function(func) => {
                cx.ended = false;
                cx.scopes.push(HashMap::new());
                for param in &func.params {
                    cx.define(&param.name, param.ty.clone());
                }
                // The clauses read the parameters as the caller passed
                // them (v0.74), so they are checked before the body moves
                // anything; a clause itself moves nothing.
                cx.contracts(&func.contracts, Some(&func.ret));
                cx.func = Some(func);
                cx.block(&func.body);
                cx.func = None;
                cx.scopes.pop();
            }
            // An invariant reads the struct's fields (v0.74).
            Item::Struct(decl) if !decl.invariants.is_empty() => {
                cx.ended = false;
                cx.scopes.push(HashMap::new());
                for field in &decl.fields {
                    cx.define(&field.name, field.ty.clone());
                }
                cx.contracts(&decl.invariants, None);
                cx.scopes.pop();
            }
            Item::Const(_) => {}
            Item::Main(main) => {
                cx.ended = false;
                cx.block(&main.body)
            }
            Item::Test(test) => {
                cx.ended = false;
                cx.block(&test.body)
            }
            // `impl` blocks were rewritten into functions by the type checker.
            Item::Struct(_)
            | Item::Enum(_)
            | Item::Impl(_)
            | Item::Trait(_)
            | Item::Import(_)
            | Item::Allow(_) => {}
        }
    }
    // A move in a loop is reported when its path is known, but in the
    // place it has among the others.
    let mut diagnostics = cx.diagnostics;
    diagnostics.sort_by_key(|(order, ..)| *order);
    Moves {
        found: diagnostics
            .into_iter()
            .take(MAX_DIAGNOSTICS)
            .map(|(_, d, blame)| (d, blame))
            .collect(),
        wants: cx.wants,
        hints: cx.hints,
        blocked: cx.blocked,
        spans: cx.spans,
        hands: cx.hands,
        borrowed: cx.borrowed,
    }
}

/// How many statements the search for the last use of loans may look at
/// in one program (limits).
const MAX_LOOKAHEAD: u64 = 50_000_000;

struct Checker<'a> {
    /// See [`Moves`] (v0.91.1).
    wants: Vec<Want>,
    hints: Vec<Want>,
    blocked: Vec<Want>,
    spans: HashSet<Span>,
    hands: Vec<Hand>,
    borrowed: HashMap<Span, String>,
    /// The function whose body is checked, while its parameters are the
    /// outermost scope: not in `main`, a test, or a closure (v0.91.1).
    func: Option<&'a Function>,
    /// Statements looked at so far for the last use of loans (limits).
    looked_ahead: u64,
    file: String,
    source: String,
    types: &'a HashMap<Span, Type>,
    /// Each with its place in source order (v0.69).
    diagnostics: Vec<(usize, Diagnostic, Option<Blame>)>,
    scopes: Vec<HashMap<Rc<str>, Slot>>,
    loop_depth: u32,
    /// One entry per call whose arguments are being checked, innermost last.
    calls: Vec<CallCx>,
    /// Live loans from enclosing `for` loops and borrow locals.
    loop_borrows: Vec<Loan>,
    /// Declared functions; a call to another built-in name is the built-in.
    user_fns: HashSet<String>,
    /// Functions that return `&T` / `&mut T`.
    borrow_fns: HashSet<String>,
    /// Checking a `match` guard, which may not move anything (v0.27).
    in_guard: bool,
    /// For each declared function, which parameters only call the function
    /// value they are given (v0.62, `escapes.rs`).
    call_only: HashMap<String, Vec<bool>>,
    /// Trait methods, which are functions without a body here.
    trait_methods: HashSet<String>,
    /// Set while a closure takes its `&mut` loans of the captures it
    /// changes, so the mentions say who holds them (v0.62).
    closure_loan: bool,
    /// Moves in loops on the current path, not yet known to reach the next
    /// iteration (v0.69).
    pending: Vec<LoopMove>,
    /// Set right before checking a place written as an argument of a
    /// declared function (v0.81; a name alone until v0.91); `expr` consumes
    /// it.
    into: Taker,
    /// The current path has ended: it left the function, or the loop's
    /// iteration (v0.69).
    ended: bool,
    /// The loops around the code being checked, innermost last (v0.69).
    loops: Vec<LoopCx>,
    /// The next diagnostic's place in source order.
    order: usize,
    /// The `order` of each move in a loop already reported as `SFR-E0030`,
    /// so a move that goes round by several paths is reported once.
    reported: HashSet<usize>,
    /// Set right before checking the initializer of a `:=` or the source
    /// of a `for` loop (v0.72); `expr` consumes it.
    move_site: Option<MoveSite>,
    /// Set while the root of an assignment into a place is used (v0.72).
    writing: bool,
    /// What the name being used is moved into, when it is the whole
    /// initializer of a `:=` or the whole source of a `for` loop (v0.72),
    /// for the fix of `SFR-E0034`.
    name_site: Option<MoveSite>,
    /// The kind of contract clause being checked, if any (v0.74): a clause
    /// only reads, so a move or a `&mut` loan in it is `SFR-E0106`. Not
    /// set inside a closure's body, whose locals are its own.
    in_contract: Option<ContractKind>,
    /// The structs that have an invariant (v0.74). A part of one cannot be
    /// lent as `&mut`: a change through the loan would not be checked.
    guarded: HashSet<String>,
    /// Set while a closure takes the values it captures by move, so a
    /// contract clause can say that the closure is what moves one (v0.74).
    capturing: bool,
}

impl Checker<'_> {
    /// The clauses of a contract (v0.74), with the parameters or fields
    /// they read as the innermost scope. `ret` is the function's return
    /// type as written; an `ensures` also reads `result`, the returned
    /// value, or the value inside `Ok`.
    fn contracts(&mut self, contracts: &[Contract], ret: Option<&Type>) {
        for clause in contracts {
            let result = match (clause.kind, ret) {
                (ContractKind::Ensures, Some(ret)) => Some(match ret {
                    Type::Named(name, args) | Type::Enum(name, args)
                        if name == "Result" && args.len() == 2 =>
                    {
                        args[0].clone()
                    }
                    other => other.clone(),
                }),
                _ => None,
            };
            self.scopes.push(HashMap::new());
            if let Some(ty) = result {
                self.define(RESULT, ty);
            }
            let outer = self.in_contract.replace(clause.kind);
            self.expr(&clause.cond, Mode::Read);
            self.in_contract = outer;
            self.pop_scope();
            self.ended = false;
        }
    }

    /// `SFR-E0106` for a function value read out of a field or an element
    /// in a contract clause (v0.74), called there or passed on: as for one
    /// in a parameter, what it does is not known where the rule is written.
    fn outside_function_value(&mut self, place: &Expr) {
        let Some(kind) = self.in_contract else {
            return;
        };
        // `Type.method` and `Enum.Variant` as values root in a type, not in
        // a binding: they are declared code, which the checks read.
        let bound = root_name(place).is_some_and(|name| self.resolve(name).is_some());
        if !matches!(self.ty(place.span()), Type::Fn(..)) || !is_place(place) || !bound {
            return;
        }
        let word = kind.word();
        let text = crate::pretty::expr_text(place);
        self.emit(
            ErrorId::ContractNotAllowed,
            place.span(),
            format!("a contract cannot use the function value `{text}`: `{word}` is checked on every call, and what `{text}` does is not known where the rule is written"),
            Some(format!("Name a declared function in the clause instead, which the checker can read, or state the rule about plain values. To check what `{text}` returns, do it in the body and return an error.")),
            None,
            None,
        );
    }

    /// `SFR-E0106` for `&mut place` when `place` is inside a struct that
    /// has an invariant (v0.74): the invariant is checked when a value is
    /// built and when a field is assigned, and a write through the loan
    /// would be neither. The whole struct may be lent, since every write
    /// through that loan is a field assignment.
    fn guard_invariants(&mut self, place: &Expr, span: Span) {
        if self.guarded.is_empty() {
            return;
        }
        // The outermost field that belongs to such a struct.
        let mut found: Option<(&Expr, &str, String)> = None;
        let mut at = place;
        loop {
            match at {
                Expr::Field { recv, field, .. } => {
                    if let Type::Struct(name, _) | Type::Named(name, _) =
                        self.ty(recv.span()).referent()
                    {
                        if self.guarded.contains(name) {
                            found = Some((recv, field, declared_name(name).to_string()));
                        }
                    }
                    at = recv;
                }
                Expr::Index { recv, .. } => at = recv,
                _ => break,
            }
        }
        let Some((owner, field, name)) = found else {
            return;
        };
        let whole = crate::pretty::expr_text(place);
        let owner = crate::pretty::expr_text(owner);
        self.emit(
            ErrorId::ContractNotAllowed,
            span,
            format!("cannot lend `{whole}` as `&mut`: `{name}` has an invariant, which is checked when a field is assigned, not when a loan changes one"),
            Some(format!("Change a copy and assign the field whole, `{owner}.{field} = <new value>`, or build a new value with `{owner} = {name}({field}: <new value>, ..{owner})`. Both check the invariant.")),
            None,
            None,
        );
    }

    fn block(&mut self, block: &Block) {
        self.scopes.push(HashMap::new());
        self.stmts(&block.stmts);
        self.pop_scope();
    }

    /// Check the statements of one block. A borrow local declared here keeps
    /// its loan until the last statement of this block that uses it (or a
    /// borrow made from it), then the loan is released.
    fn stmts(&mut self, stmts: &[Stmt]) {
        self.stmts_mode(stmts, None);
    }

    /// `stmts`, where `tail` is how the value of the last statement is used
    /// when this block is a branch of an `if` / `match` used as a value
    /// (v0.22): a move out of its place, or a read of it.
    fn stmts_mode(&mut self, stmts: &[Stmt], tail: Option<Mode>) {
        let depth = self.scopes.len() - 1;
        // The first statement after which a loan of this block ends: the
        // loans are only looked through then (limits, third review: looking
        // through every loan after every statement was quadratic in a block
        // of 88,903 `let`s that each lend, 30 s).
        let ends = |loans: &[Loan]| {
            loans
                .iter()
                .filter(|loan| loan.region == Some(depth))
                .filter_map(|loan| loan.until)
                .min()
                .unwrap_or(usize::MAX)
        };
        let mut soonest = ends(&self.loop_borrows);
        for (i, stmt) in stmts.iter().enumerate() {
            // A `return` or a `panic(...)` after every path has already
            // ended (v0.72) never runs, and the type checker accepts it:
            // there is nothing to check, and a value an earlier `return`
            // moved is not used again.
            if self.ended && self.is_closing(stmt) {
                continue;
            }
            let before = self.loop_borrows.len();
            match (tail, stmt) {
                (Some(mode), Stmt::Expr { expr, .. }) if i + 1 == stmts.len() => {
                    self.expr(expr, mode)
                }
                _ => self.stmt(stmt),
            }
            // `panic(...)` never returns (v0.35): its path ends here, as
            // after `return` (v0.69), also as the value of a branch.
            if let Stmt::Expr { expr, .. } = stmt {
                if self.is_panic(expr) {
                    self.leave_function();
                }
            }
            if let Stmt::Let { name, .. } = stmt {
                // Only a `let` that made a loan looks ahead for its last use
                // (v0.79, second review): looking ahead from every `let`
                // made checking a block quadratic in its length, 27 s for
                // 40,000 lines.
                let open = self.loop_borrows[before..]
                    .iter()
                    .any(|loan| loan.region == Some(depth) && loan.until.is_none());
                if open {
                    // Looking ahead is the block's length for each loan:
                    // past `MAX_LOOKAHEAD` statements looked at in a
                    // program, a loan lasts to the end of its block
                    // (limits), which may refuse a program that lends a
                    // value that often, never accept a wrong one.
                    let left = (stmts.len() - i) as u64;
                    self.looked_ahead = self.looked_ahead.saturating_add(left);
                    let until = if self.looked_ahead > MAX_LOOKAHEAD {
                        stmts.len() - 1
                    } else {
                        last_use(stmts, i, name, &self.borrow_fns)
                    };
                    for loan in &mut self.loop_borrows[before..] {
                        if loan.region == Some(depth) && loan.until.is_none() {
                            loan.until = Some(until);
                        }
                    }
                    soonest = soonest.min(until);
                }
            }
            if soonest <= i {
                self.loop_borrows.retain(|loan| {
                    !(loan.region == Some(depth) && loan.until.is_some_and(|until| until <= i))
                });
                soonest = ends(&self.loop_borrows);
            }
        }
    }

    /// Leave a scope and release the loans of the borrow locals declared in it.
    fn pop_scope(&mut self) {
        self.scopes.pop();
        let depth = self.scopes.len();
        self.loop_borrows
            .retain(|loan| loan.region.is_none_or(|region| region < depth));
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                mutable,
                ..
            } => {
                if ty.is_none() && !mutable {
                    self.move_site = Some(MoveSite::Let(name.clone()));
                }
                self.expr(init, Mode::Move);
                // A value converted to a `dyn` (v0.56) keeps its own type
                // where it is written, so `s: dyn Label := n` copies the
                // `int` `n`; the local has the declared type and moves.
                let ty = match ty {
                    Some(declared) if matches!(declared.referent(), Type::Dyn(_)) => {
                        declared.clone()
                    }
                    _ => self.ty(init.span()),
                };
                // A borrow local lends its owners until the end of this block.
                let roots = if ty.is_ref() {
                    self.loan_roots(init)
                } else {
                    Vec::new()
                };
                // Resolve the owners before defining `name`: a borrow local may
                // shadow its own owner (`xs := &mut xs`).
                let owners: Vec<(usize, String, bool)> = roots
                    .into_iter()
                    .filter_map(|(owner, exclusive)| {
                        self.resolve(&owner).map(|scope| (scope, owner, exclusive))
                    })
                    .collect();
                self.define(name, ty);
                let region = self.scopes.len() - 1;
                for (scope, owner, exclusive) in owners {
                    self.loop_borrows.push(Loan {
                        scope,
                        name: owner,
                        exclusive,
                        holder: format!("`{name}`"),
                        region: Some(region),
                        until: None,
                    });
                }
            }
            // `(a, b) := t` (v0.32): the tuple moves, each name owns its part,
            // nested ones included (v0.37).
            Stmt::LetTuple { pattern, init, .. } => {
                self.expr(init, Mode::Move);
                for (name, span) in pattern.binds() {
                    let ty = self.ty(span);
                    self.define(name, ty);
                }
            }
            Stmt::Assign {
                name,
                name_span,
                value,
                ..
            } => {
                self.expr(value, Mode::Move);
                self.forbid_loop_borrowed(name, *name_span, "assign to");
                // Inside a call argument, the assignment is a use of the
                // binding the other arguments must not hold a loan of
                // (v0.72).
                self.mention(name, Touch::Write, *name_span);
                self.reinit(name);
            }
            Stmt::PlaceAssign {
                name,
                name_span,
                path,
                value,
                ..
            } => {
                // Same order as the interpreter: indexes, value, then the place.
                // A move of `name` inside an index or the value is then a use
                // after move here, not a moved slot at run time.
                for step in path {
                    if let Step::Index(index) = step {
                        self.expr(index, Mode::Move);
                    }
                }
                self.expr(value, Mode::Move);
                self.writing = true;
                self.use_name(name, *name_span, Mode::Read);
                self.writing = false;
                self.forbid_loop_borrowed(name, *name_span, "assign into");
            }
            Stmt::Echo { value, .. } => self.expr(value, Mode::Read),
            // The value moves out, and the path ends (v0.69).
            Stmt::Return { value, .. } => {
                self.expr(value, Mode::Move);
                self.leave_function();
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond, Mode::Read);
                let before = self.snapshot();
                self.block(then_branch);
                let then_state = self.snapshot();
                self.restore(&before);
                match else_branch {
                    None => {}
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                }
                let else_state = self.snapshot();
                self.restore(&join(then_state, else_state));
            }
            Stmt::Repeat { count, body, .. } => {
                self.expr(count, Mode::Read);
                let before = self.enter_loop();
                self.block(body);
                self.leave_loop(before);
            }
            Stmt::For {
                name,
                name_span,
                index,
                pattern,
                iter,
                body,
                ..
            } => {
                // `for v in &xs` lends `xs` to the loop; `for v in xs` moves it.
                let lent = match iter {
                    Expr::Borrow { mutable, expr, .. } => match place_parts(expr) {
                        Some((name, span, steps)) => {
                            for index in place_indexes(&steps) {
                                self.expr(index, Mode::Move);
                            }
                            if *mutable {
                                self.guard_invariants(expr, iter.span());
                            }
                            self.use_name(name, span, Mode::Borrow { mutable: *mutable });
                            self.resolve(name).map(|scope| Loan {
                                scope,
                                name: name.to_string(),
                                exclusive: *mutable,
                                holder: "a `for` loop".into(),
                                region: None,
                                until: None,
                            })
                        }
                        None => {
                            self.expr(expr, Mode::Read);
                            None
                        }
                    },
                    _ => {
                        let names = match pattern {
                            Some(pattern) => crate::pretty::pattern_text(pattern),
                            None => name.clone(),
                        };
                        self.move_site = Some(MoveSite::For(match index {
                            Some((index, _)) => format!("{index}, {names}"),
                            None => names,
                        }));
                        self.expr(iter, Mode::Move);
                        None
                    }
                };
                // A map's key, or its value, as the type checker recorded (v0.33):
                // a `&mut` loan of it over `&mut m` (v0.51). And a set's value (v0.38).
                let map_iter = matches!(
                    self.ty(iter.span()).referent(),
                    Type::Map(..) | Type::Set(..)
                );
                let elem = match self.ty(iter.span()).referent().clone() {
                    _ if map_iter => self.ty(*name_span),
                    Type::Array(inner) if matches!(iter, Expr::Borrow { mutable: true, .. }) => {
                        Type::RefMut(inner)
                    }
                    Type::Array(inner) if matches!(iter, Expr::Borrow { .. }) => Type::Ref(inner),
                    Type::Array(inner) => *inner,
                    // `for i in a..b` (v0.28), and over a `range` value (v0.58).
                    _ if matches!(iter, Expr::Range { .. }) => Type::Int,
                    Type::Range => Type::Int,
                    other => other,
                };
                let pushed = lent.is_some();
                if let Some(entry) = lent {
                    self.loop_borrows.push(entry);
                }
                let before = self.enter_loop();
                self.scopes.push(HashMap::new());
                if let Some((index, index_span)) = index {
                    let ty = self.ty(*index_span);
                    self.define(index, ty);
                }
                self.define(name, elem);
                // `for (a, b) in ...` (v0.37): each name owns a copy of its
                // part of the element, even when the loop borrows.
                if let Some(pattern) = pattern {
                    for (name, span) in pattern.binds() {
                        let ty = self.ty(span);
                        self.define(name, ty);
                    }
                }
                self.stmts(&body.stmts);
                self.pop_scope();
                self.leave_loop(before);
                if pushed {
                    self.loop_borrows.pop();
                }
            }
            // Discarding a returned borrow does not move anything.
            Stmt::Expr { expr, .. } if self.returns_borrow(expr) => self.expr(expr, Mode::Read),
            Stmt::Expr { expr, .. } => self.expr(expr, Mode::Move),
            Stmt::Block { body, .. } => self.block(body),
            // The condition runs on every iteration, so it is inside the loop
            // for the move rules: moving an outer value there is SFR-E0030,
            // whatever the body does after it. The loop is left after the
            // condition, so the state after the loop starts from there.
            Stmt::While { cond, body, .. } => {
                self.loop_depth += 1;
                self.expr(cond, Mode::Read);
                self.report_loop_moves();
                self.loop_depth -= 1;
                let before = self.enter_loop();
                self.block(body);
                self.leave_loop(before);
            }
            // Loans end with their block, so leaving a loop early needs no
            // loan checking. A move before `break` leaves the loop with it
            // and is moved after the loop; one before `continue` reaches
            // the next iteration (v0.69).
            Stmt::Break { .. } => {
                let depth = self.loop_depth;
                let mut state = self.snapshot();
                state.pending.retain_mut(|pending| {
                    if pending.depth >= depth {
                        pending.depth = depth - 1;
                    }
                    pending.depth > pending.intro
                });
                self.loop_exit(state);
            }
            Stmt::Continue { .. } => {
                self.report_loop_moves();
                let state = self.snapshot();
                self.loop_exit(state);
            }
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.match_branches(subject, arms, else_arm, None),
        }
    }

    /// A branch of an `if` used as a value: its own scope, and its last
    /// expression is used as `mode`.
    fn value_branch(&mut self, block: &Block, mode: Mode) {
        self.scopes.push(HashMap::new());
        self.stmts_mode(&block.stmts, Some(mode));
        self.pop_scope();
    }

    /// `if` as a value: the condition is read, then each branch starts from
    /// the same state and a binding is live afterwards only if it is live at
    /// the end of both, exactly as for the statement.
    fn if_value(
        &mut self,
        cond: &Expr,
        then_branch: &Block,
        else_branch: &Option<Block>,
        mode: Mode,
    ) {
        self.expr(cond, Mode::Read);
        let before = self.snapshot();
        self.value_branch(then_branch, mode);
        let then_state = self.snapshot();
        self.restore(&before);
        if let Some(block) = else_branch {
            self.value_branch(block, mode);
        }
        let else_state = self.snapshot();
        self.restore(&join(then_state, else_state));
    }

    /// A `match` subject: read, and a tuple written in place read part by
    /// part, since the arms bind copies (v0.37).
    fn read_subject(&mut self, subject: &Expr) {
        match subject {
            Expr::Tuple { elems, .. } => {
                for elem in elems {
                    self.read_subject(elem);
                }
            }
            _ => self.expr(subject, Mode::Read),
        }
    }

    /// `match` reads its subject, like an `if` condition. Each arm is a branch
    /// that starts from the same state; afterwards a binding is live only if
    /// it is live at the end of every arm. Bindings are owned copies, so
    /// `whole @ Some(value: s)` (v0.42) gives two values that move apart.
    /// A tuple written as the subject, `match (a, b)`, reads each part
    /// (v0.37).
    ///
    /// With `tail` set (a `match` used as a value, v0.22) the last expression
    /// of each arm is used as that mode.
    fn match_branches(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        tail: Option<Mode>,
    ) {
        self.read_subject(subject);
        let before = self.snapshot();
        let mut merged: Option<PathState> = None;
        let branches = arms
            .iter()
            .map(Some)
            .zip(arms.iter().map(|arm| &arm.body))
            .chain(else_arm.iter().map(|block| (None, block)));
        for (arm, body) in branches {
            self.restore(&before);
            self.scopes.push(HashMap::new());
            if let Some(arm) = arm {
                // Every name the pattern binds, nested ones (v0.31) and `@`
                // ones (v0.42) included, each an owned copy: a name arm on an
                // `int`, `string`, or `bool` (v0.27), a field, or with `@` the
                // whole value, and the elements of a tuple (v0.37). An
                // or-pattern binds the same names in every alternative, so
                // those of the first stand for all.
                for (name, span) in arm.pattern.binds() {
                    let ty = self.ty(span);
                    self.define(name, ty);
                }
                // A guard only reads (v0.27): it runs before the arm is chosen,
                // so a move in it would happen even when the arm is not taken.
                if let Some(guard) = &arm.guard {
                    let outer = std::mem::replace(&mut self.in_guard, true);
                    self.expr(guard, Mode::Read);
                    self.in_guard = outer;
                }
            }
            self.stmts_mode(&body.stmts, tail);
            self.pop_scope();
            let state = self.snapshot();
            merged = Some(match merged {
                None => state,
                Some(prev) => join(prev, state),
            });
        }
        if let Some(state) = merged {
            self.restore(&state);
        }
    }

    fn expr(&mut self, expr: &Expr, mode: Mode) {
        let site = self.move_site.take();
        let into = std::mem::replace(&mut self.into, Taker::Other);
        match expr {
            Expr::Error { .. }
            | Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::FuncRef { .. }
            // A constant is a fresh copy each time (v0.36): nothing moves.
            | Expr::ConstRef { .. } => {}
            Expr::Lambda {
                params,
                body,
                captures,
                span,
                ..
            } => self.lambda(params, body, captures, *span, Site::Kept),
            // The function value is read (it is copied), then the arguments
            // are checked like any call's.
            Expr::Apply { callee, args, .. } => {
                self.expr(callee, Mode::Read);
                self.call_args(args, None);
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner, Mode::Read);
                    }
                }
            }
            Expr::Name { name, span } => {
                self.name_site = site;
                self.into = into;
                self.use_name(name, *span, mode);
                self.into = Taker::Other;
                self.name_site = None;
            }
            Expr::Clone { expr, .. } => match expr.as_ref() {
                Expr::Index { recv, index, .. } => self.part(expr, recv, Some(index), true, None),
                Expr::Field { recv, .. } => self.part(expr, recv, None, true, None),
                _ => self.expr(expr, Mode::Read),
            },
            Expr::Unary { expr, .. } => self.expr(expr, Mode::Read),
            // `x?` takes `x` as the surrounding use does: a read copies, a
            // move moves. Its early return releases nothing a statement-level
            // `return` would not.
            Expr::Try { expr, .. } => self.expr(expr, mode),
            // The chosen branch's value is used as the whole expression is.
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => self.if_value(cond, then_branch, else_branch, mode),
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.match_branches(subject, arms, else_arm, Some(mode)),
            // Keys and values move into the new map, in the order written.
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key, Mode::Move);
                    self.expr(value, Mode::Move);
                }
            }
            // The temporary is consumed by the call that borrows it.
            Expr::TempRef { expr, .. } => self.expr(expr, Mode::Move),
            // The bounds of `for i in a..b` (v0.28) are read once.
            Expr::Range { start, end, .. } => {
                self.expr(start, Mode::Read);
                self.expr(end, Mode::Read);
            }
            Expr::Binary {
                op, left, right, ..
            } => {
                // Both sides, including `&&` and `||`. Execution may skip the
                // right side; rejecting that move is conservative.
                self.expr(left, Mode::Read);
                if matches!(op, BinOp::And | BinOp::Or) {
                    // The right side may be skipped, so a path that ends in
                    // it (`a || (if c { return 1 } else { panic(..) })`)
                    // does not end the code after it (v0.69): join the
                    // state after the left side with the state after both.
                    let skipped = self.snapshot();
                    self.expr(right, Mode::Read);
                    let ran = self.snapshot();
                    self.restore(&join(skipped, ran));
                } else {
                    self.expr(right, Mode::Read);
                }
            }
            // Reading built-ins (`len`, `contains`, `slice`) read every argument.
            // `push` and `pop` take `&mut` and are checked like any call.
            // The call returns an owned value: a loan made inside it is
            // over when it returns (v0.72).
            Expr::Call { callee, args, .. }
                if builtin_target(callee, &self.user_fns).is_some_and(Builtin::reads_only) =>
            {
                self.calls.push(CallCx {
                    floor: self.scopes.len(),
                    arg: 0,
                    mentions: Vec::new(),
                    returns_borrow: false,
                });
                for (i, arg) in args.iter().enumerate() {
                    if let Some(cx) = self.calls.last_mut() {
                        cx.arg = i;
                    }
                    self.expr(arg, Mode::Read);
                }
                // Each argument is read into a value of its own, left to
                // right, so a later argument that changes what an earlier
                // one read (`contains(xs, pop(&mut xs))`) would leave the
                // built-in working on the value as it was: the arguments
                // are checked against each other as any call's are.
                if let Some(cx) = self.calls.pop() {
                    self.call_conflicts(&cx.mentions, args, None);
                }
            }
            Expr::Call { callee, args, span } => {
                let name = match callee.as_ref() {
                    Expr::Name { name, .. } => Some(name.as_str()),
                    _ => None,
                };
                self.call_args(args, name);
                self.borrowed_result(callee, *span, mode);
            }
            // Lending `xs[i]` lends `xs`: an element loan is checked as a loan of
            // the whole array, so `f(&mut xs[0], &xs[1])` is a conflict.
            Expr::Borrow {
                mutable,
                expr: place,
                ..
            } => match place_parts(place) {
                // Indexes run before the loan is taken, so check them first.
                Some((name, span, steps)) => {
                    for index in place_indexes(&steps) {
                        self.expr(index, Mode::Move);
                    }
                    if *mutable {
                        self.guard_invariants(place, expr.span());
                    }
                    self.use_name(name, span, Mode::Borrow { mutable: *mutable });
                }
                None => self.expr(place, Mode::Read),
            },
            // A read of a stored element or field copies it and leaves the
            // owner whole.
            Expr::Index { recv, index, .. } => {
                self.outside_function_value(expr);
                self.part(expr, recv, Some(index), mode == Mode::Read, site);
                self.want_part(expr, into);
            }
            Expr::Field { recv, .. } => {
                self.outside_function_value(expr);
                self.part(expr, recv, None, mode == Mode::Read, site);
                self.want_part(expr, into);
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Mode::Move);
                }
            }
            // Fields move in, in the order they are written.
            Expr::Struct { fields, base, .. } => {
                for field in fields {
                    self.expr(&field.value, Mode::Move);
                }
                // `..base` (v0.41) runs last and is moved whole.
                if let Some(base) = base {
                    self.expr(base, Mode::Move);
                }
            }
        }
    }

    /// The arguments of one call: each is moved, or lent if it is a borrow,
    /// and no two may conflict (`SFR-E0035`). `callee` names the declared
    /// function called; `None` is a call of a function value.
    fn call_args(&mut self, args: &[Expr], callee: Option<&str>) {
        self.calls.push(CallCx {
            floor: self.scopes.len(),
            arg: 0,
            mentions: Vec::new(),
            returns_borrow: callee.is_some_and(|name| self.borrow_fns.contains(name)),
        });
        for (i, arg) in args.iter().enumerate() {
            if let Some(cx) = self.calls.last_mut() {
                cx.arg = i;
            }
            match arg {
                // A closure written straight as an argument (v0.62).
                Expr::Lambda {
                    params,
                    body,
                    captures,
                    span,
                    ..
                } => self.lambda(
                    params,
                    body,
                    captures,
                    *span,
                    Site::Arg { callee, index: i },
                ),
                _ => {
                    if let (true, Some(callee)) = (is_place(arg), callee) {
                        self.into = Taker::Param {
                            callee: callee.to_string(),
                            index: i,
                        };
                    }
                    self.expr(arg, Mode::Move)
                }
            }
        }
        if let Some(cx) = self.calls.pop() {
            self.call_conflicts(&cx.mentions, args, callee);
        }
    }

    /// A closure (v0.25). Making it moves each non-copy capture in, so the
    /// captures are used where the closure is written. The body is checked
    /// like a function's, on its own: its captures and parameters are owned
    /// locals, since each call gets its own copy of the captures.
    ///
    /// A capture the body changes (v0.62) is lent to the closure as `&mut`
    /// instead, and is a `&mut` loan inside the body. That is only sound
    /// while the closure cannot outlive the call it is passed to, so the
    /// closure must be written straight as an argument for a call-only
    /// parameter of a declared function (`SFR-E0088`), and the loan is a
    /// mention of the call like `&mut total` would be (`SFR-E0035`, and
    /// `SFR-E0089` for two closures).
    fn lambda(
        &mut self,
        params: &[ClosureParam],
        body: &Block,
        captures: &[Capture],
        span: Span,
        site: Site,
    ) {
        if let Some(changed) = captures.iter().find(|c| c.changed) {
            self.check_site(&changed.name, changed.bound.as_ref(), span, site);
        }
        for capture in captures {
            if capture.changed {
                self.closure_loan = true;
                self.use_name(&capture.name, span, Mode::Borrow { mutable: true });
                self.closure_loan = false;
            } else if capture.copied {
                // A bound `&self` method's receiver (v0.65) is copied.
                self.use_name(&capture.name, span, Mode::Read);
            } else {
                self.capturing = true;
                self.use_name(&capture.name, span, Mode::Move);
                self.capturing = false;
            }
        }
        let scopes = std::mem::take(&mut self.scopes);
        let loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        let calls = std::mem::take(&mut self.calls);
        let loans = std::mem::take(&mut self.loop_borrows);
        // A `return` in the body ends the closure's paths, not the ones
        // around it (v0.69).
        let pending = std::mem::take(&mut self.pending);
        let ended = std::mem::replace(&mut self.ended, false);
        let loops = std::mem::take(&mut self.loops);
        // A closure in a contract clause (v0.74) owns its locals.
        let in_contract = self.in_contract.take();
        let func = self.func.take();
        self.scopes.push(HashMap::new());
        for capture in captures {
            let ty = if capture.changed {
                Type::RefMut(Box::new(capture.ty.clone()))
            } else {
                capture.ty.clone()
            };
            self.define(&capture.name, ty);
        }
        // The type checker's rewrite gives every parameter its type, the
        // inferred ones included (v0.45), so a borrow parameter is one here.
        for param in params {
            self.define(&param.name, param.ty.clone().unwrap_or(Type::Error));
        }
        self.scopes.push(HashMap::new());
        self.stmts_mode(&body.stmts, Some(Mode::Move));
        self.pop_scope();
        self.scopes = scopes;
        self.loop_depth = loop_depth;
        self.calls = calls;
        self.loop_borrows = loans;
        self.pending = pending;
        self.ended = ended;
        self.loops = loops;
        self.in_contract = in_contract;
        self.func = func;
    }

    /// `SFR-E0088` unless a closure that changes `name` is written where it
    /// cannot outlive one call: straight as an argument for a call-only
    /// parameter of a declared function (v0.62).
    fn check_site(&mut self, name: &str, bound: Option<&(String, String)>, span: Span, site: Site) {
        // A bound `&mut self` method (v0.65) is named as written.
        let what = match bound {
            Some((text, _)) => format!("the bound method `{text}`"),
            None => "this closure".to_string(),
        };
        let message = match site {
            Site::Arg {
                callee: Some(callee),
                index,
            } => match self.call_only.get(callee) {
                Some(params) if params.get(index).copied().unwrap_or(false) => return,
                Some(_) if self.trait_methods.contains(callee) => format!(
                    "{what} changes `{name}`, but `{callee}` is a trait's method, and the implementation that runs may keep the function it is given"
                ),
                Some(_) => format!(
                    "{what} changes `{name}`, but `{callee}` may keep the function it is given here, so the closure could outlive the call"
                ),
                None => format!(
                    "{what} changes `{name}`, but `{callee}` is not a declared function that only calls the function it is given"
                ),
            },
            Site::Arg { callee: None, .. } => format!(
                "{what} changes `{name}`, but it is passed to a function value, which may keep it"
            ),
            Site::Kept => format!(
                "{what} changes `{name}`, so it cannot be kept: it may only be passed straight to a function that only calls it"
            ),
        };
        self.emit(
            ErrorId::ChangingClosureKept,
            span,
            message,
            Some(match bound {
                Some((_, call)) => format!(
                    "A bound method whose `self` is `&mut` holds a `&mut` loan of `{name}` for one call, so it may only be written as an argument of a function that only calls it. Call `{call}` where it is needed instead, or give the function a `&mut` parameter and pass `&mut {name}`."
                ),
                None => format!(
                    "A closure that changes `{name}` holds a `&mut` loan of it for one call. Change `{name}` in a `for` loop instead, or give the function a `&mut` parameter and pass `&mut {name}`."
                ),
            }),
            Some("closure passed straight to a call".into()),
            Some("kept closure".into()),
        );
    }

    /// An element (`recv[index]`) or a field (`recv.f`, no index) of `recv`.
    /// Moving a non-copy part out of a stored value is `SFR-E0029`.
    fn part(
        &mut self,
        whole: &Expr,
        recv: &Expr,
        index: Option<&Expr>,
        allow_non_copy: bool,
        site: Option<MoveSite>,
    ) {
        // `Enum.Variant` has a type name, not a binding, as its receiver: it is
        // a fresh value.
        let bound = root_name(recv).is_some_and(|name| self.resolve(name).is_some());
        if is_place(recv) && bound {
            self.expr(recv, Mode::Read);
            if let Some(index) = index {
                self.expr(index, Mode::Move);
            }
            let elem = self.ty(whole.span());
            if !allow_non_copy && !elem.is_copy() && elem != Type::Error {
                let root = root_name(recv).unwrap_or("the value");
                let text = crate::pretty::expr_text(whole);
                // Where a borrow compiles, it is offered first (v0.72):
                // it reads the part in place and copies nothing.
                let how = match site {
                    Some(MoveSite::Let(name)) => format!(
                        "Borrow it with `{name} := &{text}` to read it in place (`{root}` cannot be changed while `{name}` is in use), or copy it with `{name} := clone({text})`."
                    ),
                    Some(MoveSite::For(names)) => format!(
                        "Loop over a borrow with `for {names} in &{text}`, or over a copy with `for {names} in clone({text})`."
                    ),
                    None => format!("Copy it with `clone({text})`."),
                };
                self.emit(
                    ErrorId::MoveOutOfIndex,
                    whole.span(),
                    format!("cannot move a value of type `{elem}` out of `{root}`"),
                    Some(format!(
                        "{how} Only parts of a copied type (`int`, `float`, `decimal`, `money`, `date`, `bool`, `string`, `range`, or a function) are copied out of a stored array or struct implicitly."
                    )),
                    Some("a copied type".into()),
                    Some(elem.to_string()),
                );
            }
        } else {
            // An element of a temporary is taken from that temporary. A returned
            // borrow is copied when read, so reading its element is a read.
            let recv_mode = if self.returns_borrow(recv) {
                Mode::Read
            } else {
                Mode::Move
            };
            self.expr(recv, recv_mode);
            if let Some(index) = index {
                self.expr(index, Mode::Move);
            }
        }
    }

    /// The diagnostic at `at` is about moves that `moves` made: ask for
    /// each of them to be a loan, when all are arguments of functions.
    fn want(&mut self, at: Span, moves: &[Taken]) {
        let asked: Option<Vec<Want>> = moves
            .iter()
            .map(|taken| match &taken.to {
                Taker::Param { callee, index } => Some(Want {
                    at,
                    call: taken.span,
                    func: callee.clone(),
                    index: *index,
                }),
                _ => None,
            })
            .collect();
        self.wants.extend(asked.into_iter().flatten());
    }

    /// The diagnostic at `at` is about `name`. When that is a parameter of
    /// the function being checked, it may be the function's own use of it
    /// that a loan would not mind: a loop over a list takes the list, and
    /// one over a borrowed list does not.
    fn hint_own(&mut self, at: Span, name: &str) {
        let Some(func) = self.func else {
            return;
        };
        if self.resolve(name) != Some(0) {
            return;
        }
        if let Some(index) = func.params.iter().position(|param| param.name == name) {
            self.hints.push(Want {
                at,
                call: at,
                func: func.name.clone(),
                index,
            });
        }
    }

    /// `part`, just checked, may have been refused as moved out of a stored
    /// value (`SFR-E0029`) where it goes `into` a function.
    fn want_part(&mut self, part: &Expr, to: Taker) {
        let span = part.span();
        let refused = self
            .diagnostics
            .last()
            .is_some_and(|(_, d, _)| d.span == span && d.id == ErrorId::MoveOutOfIndex.code());
        if refused {
            self.want(span, &[Taken { span, to }]);
            if let Some(name) = root_name(part) {
                self.hint_own(span, name);
            }
        }
    }

    fn use_name(&mut self, name: &str, span: Span, mode: Mode) {
        let depth = self.loop_depth;
        let Some((ty, moved, intro)) = self
            .lookup(name)
            .map(|slot| (slot.ty.clone(), slot.moved.clone(), slot.intro_depth))
        else {
            return;
        };
        if let Some(moves) = moved {
            // `moved_fix.rs` writes the fix.
            self.emit(
                ErrorId::UseAfterMove,
                span,
                format!("use of moved value `{name}`"),
                None,
                Some(ty.to_string()),
                Some("moved".into()),
            );
            self.blame(name, moves.to_vec());
            self.want(span, &moves);
            // Where it would go now takes it no more than the first did,
            // perhaps: it is asked at once, not after the first is lent to.
            if let (Taker::Param { callee, index }, Mode::Move) = (&self.into, mode) {
                self.hints.push(Want {
                    at: span,
                    call: span,
                    func: callee.clone(),
                    index: *index,
                });
            }
            self.hint_own(span, name);
            return;
        }
        if let Some(holder) = self.loan_on(name, true) {
            self.emit(
                ErrorId::BorrowConflict,
                span,
                format!("cannot use `{name}` while {holder} borrows it with `&mut`"),
                Some(format!("Reach `{name}` only through {holder} until that loan ends: the end of the loop, or the end of the block that declares the borrow local. Copy anything else you need before the borrow.")),
                None,
                Some("mutably borrowed".into()),
            );
            return;
        }
        let copy = ty.referent().is_copy();
        let touch = match mode {
            Mode::Borrow { mutable: true } => Touch::Exclusive,
            Mode::Borrow { mutable: false } => Touch::Shared,
            Mode::Move if !copy => Touch::Move,
            // The root of `name[i] = v` or `name.f = v` (v0.72).
            _ if self.writing => Touch::Write,
            _ => Touch::Read,
        };
        // A contract clause only reads (v0.74).
        if let Some(kind) = self.in_contract {
            let word = kind.word();
            // A function value from outside the clause may be a closure
            // that changes a local of its caller, or one that prints.
            if matches!(ty.referent(), Type::Fn(..)) {
                self.emit(
                    ErrorId::ContractNotAllowed,
                    span,
                    format!("a contract cannot use the function value `{name}`: `{word}` is checked on every call, and what `{name}` does is not known where the rule is written"),
                    Some(format!("Name a declared function in the clause instead, which the checker can read, or state the rule about plain values. To check what `{name}` returns, do it in the body and return an error.")),
                    None,
                    None,
                );
                return;
            }
            let problem = match touch {
                // A closure takes every moved-type value it uses.
                Touch::Move if self.capturing => Some((
                    format!("a contract only reads: `{word}` cannot move `{name}` into a closure"),
                    format!("A closure takes each value of a moved type that it uses, here `{name}`. Declare a function that takes `&{name}` and makes this check, and call it in the clause with `&{name}`; a closure in a clause may use copied values (`int`, `money`, `string`) freely."),
                )),
                Touch::Move => Some((
                    format!("a contract only reads: `{word}` cannot move `{name}`"),
                    format!("Lend it instead: `&{name}`, to a function whose parameter is a borrow, such as `total(xs: &[money])`. Or read a part of it: `len({name})`, `{name}[0]`, a field. Checking a clause must leave `{name}` where it is."),
                )),
                Touch::Exclusive => Some((
                    format!("a contract only reads: `{word}` cannot lend `{name}` as `&mut`"),
                    format!("Call a function that takes `&{name}` and only reads it. Checking a clause must leave `{name}` as it found it, so it cannot call anything that takes `&mut`."),
                )),
                _ => None,
            };
            if let Some((message, fix)) = problem {
                self.emit(
                    ErrorId::ContractNotAllowed,
                    span,
                    message,
                    Some(fix),
                    None,
                    None,
                );
                return;
            }
        }
        self.mention(name, touch, span);
        if let Mode::Borrow { mutable: true } = mode {
            self.forbid_loop_borrowed(name, span, "mutably borrow");
        }
        if touch != Touch::Move {
            return;
        }
        if self.in_guard {
            self.emit(
                ErrorId::MoveOutOfBorrow,
                span,
                format!("cannot move `{name}` in a `match` guard; a guard only reads"),
                Some(format!("Read it instead: pass `&{name}` or `clone({name})`, or move it in the arm's body.")),
                Some(ty.referent().to_string()),
                Some("moved in a guard".into()),
            );
            return;
        }
        if let Some(holder) = self.loan_on(name, false) {
            self.emit(
                ErrorId::BorrowConflict,
                span,
                format!("cannot move `{name}` while {holder} borrows it"),
                Some(format!(
                    "Move `{name}` after the loan ends, or pass `clone({name})`."
                )),
                None,
                Some("borrowed".into()),
            );
            let to = self.into.clone();
            self.want(span, &[Taken { span, to }]);
            return;
        }
        if ty.is_ref() {
            // Where the value goes decides what can be written instead
            // (v0.72): a borrow only where one is taken.
            let fix = match self.name_site.take() {
                Some(MoveSite::Let(local)) => format!(
                    "Keep borrowing it with `{local} := &{name}`, or take an owned copy with `{local} := clone({name})`."
                ),
                Some(MoveSite::For(names)) => format!(
                    "Loop over the borrow with `for {names} in &{name}`, or over an owned copy with `for {names} in clone({name})`."
                ),
                None => format!(
                    "Use `clone({name})` for an owned copy. The value is taken here, so a borrow of it cannot go in its place."
                ),
            };
            self.emit(
                ErrorId::MoveOutOfBorrow,
                span,
                format!("cannot move `{name}` because it is borrowed, not owned"),
                Some(fix),
                Some(ty.referent().to_string()),
                Some(ty.to_string()),
            );
            self.borrowed.insert(span, name.to_string());
            if !self.capturing {
                let to = self.into.clone();
                self.want(span, &[Taken { span, to }]);
            }
            return;
        }
        // SFR-E0030 once the path is known to reach the next iteration
        // (v0.69).
        let to = if self.capturing {
            Taker::Closure
        } else {
            self.into.clone()
        };
        if let (Taker::Param { callee, index }, Some(func)) = (&to, self.func) {
            if self.resolve(name) == Some(0) {
                self.hands.push(Hand {
                    func: func.name.clone(),
                    param: name.to_string(),
                    to: Want {
                        at: span,
                        call: span,
                        func: callee.clone(),
                        index: *index,
                    },
                });
            }
        }
        if intro < depth {
            let order = self.next_order();
            self.pending.push(LoopMove {
                name: name.to_string(),
                ty,
                span,
                intro,
                depth,
                order,
                to: to.clone(),
            });
        }
        self.set_moved(name, Some(Rc::new([Taken { span, to }])));
    }

    /// Attach what moved `name` to the diagnostic just emitted.
    fn blame(&mut self, name: &str, moves: Vec<Taken>) {
        let mut copy = format!("{name}_copy");
        while self.resolve(&copy).is_some() || self.user_fns.contains(&copy) {
            copy.push('_');
        }
        // Past the cap on diagnostics nothing was added, and the last one
        // keeps the moves it has.
        if let Some((_, diagnostic, blame @ None)) = self.diagnostics.last_mut() {
            if diagnostic.id != ErrorId::UseAfterMove.code()
                && diagnostic.id != ErrorId::MoveInLoop.code()
            {
                return;
            }
            *blame = Some(Blame {
                name: name.to_string(),
                moves,
                copy,
            });
        }
    }

    /// Index of the scope that holds `name`.
    fn resolve(&self, name: &str) -> Option<usize> {
        (0..self.scopes.len())
            .rev()
            .find(|&i| self.scopes[i].contains_key(name))
    }

    fn define(&mut self, name: &str, ty: Type) {
        let intro_depth = self.loop_depth;
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.into(),
                Slot {
                    ty,
                    moved: None,
                    intro_depth,
                },
            );
        }
    }

    fn reinit(&mut self, name: &str) {
        self.set_moved(name, None);
    }

    fn set_moved(&mut self, name: &str, moved: Moved) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(slot) = scope.get_mut(name) {
                slot.moved = moved;
                return;
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&Slot> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Some(slot);
            }
        }
        None
    }

    fn ty(&self, span: Span) -> Type {
        self.types.get(&span).cloned().unwrap_or(Type::Error)
    }

    fn snapshot(&self) -> PathState {
        PathState {
            live: self
                .scopes
                .iter()
                .map(|scope| {
                    scope
                        .iter()
                        .map(|(name, slot)| (name.clone(), slot.moved.clone()))
                        .collect()
                })
                .collect(),
            pending: self.pending.clone(),
            ended: self.ended,
        }
    }

    /// Go back to `snap`. Scopes opened since keep their state; scopes it
    /// has and the checker no longer has are ignored.
    fn restore(&mut self, snap: &PathState) {
        for (scope, saved) in self.scopes.iter_mut().zip(&snap.live) {
            for (name, moved) in saved {
                if let Some(slot) = scope.get_mut(name) {
                    slot.moved.clone_from(moved);
                }
            }
        }
        self.pending = snap.pending.clone();
        self.ended = snap.ended;
    }

    /// The path leaves the function, by `return` or `panic` (v0.69): its
    /// moves in loops never reach another iteration, and it adds nothing
    /// to the state after the `if`, `match`, or loop it is in.
    fn leave_function(&mut self) {
        self.pending.clear();
        self.ended = true;
    }

    /// A statement that only leaves the function: a `return`, or a call
    /// of the built-in `panic` (v0.72).
    fn is_closing(&self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Return { .. } => true,
            Stmt::Expr { expr, .. } => self.is_panic(expr),
            _ => false,
        }
    }

    /// A `panic(...)` call of the built-in, not a function or local of
    /// that name.
    fn is_panic(&self, expr: &Expr) -> bool {
        let Expr::Call { callee, .. } = expr else {
            return false;
        };
        builtin_target(callee, &self.user_fns) == Some(Builtin::Panic)
            && self.resolve("panic").is_none()
    }

    /// Start a loop body: returns the state before it, which is also the
    /// state after a loop that runs zero times.
    fn enter_loop(&mut self) -> PathState {
        let before = self.snapshot();
        self.loops.push(LoopCx {
            exits: Vec::new(),
            floor: self.scopes.len(),
        });
        self.loop_depth += 1;
        before
    }

    /// End a loop body. The end of the body goes round again, so its moves
    /// of outer values are `SFR-E0030`. After the loop, a binding is live
    /// only if it is live before the loop and on every path that leaves
    /// it, by `break`, by `continue` or the end of the body and then the
    /// loop's end (v0.69).
    fn leave_loop(&mut self, before: PathState) {
        if !self.ended {
            self.report_loop_moves();
            let state = self.snapshot();
            self.loop_exit(state);
        }
        self.loop_depth -= 1;
        let cx = self.loops.pop();
        let mut after = before;
        for exit in cx.map(|cx| cx.exits).unwrap_or_default() {
            after = join(after, exit);
        }
        self.restore(&after);
    }

    /// Record the current path as leaving the innermost loop's body with
    /// `state`, and end it.
    fn loop_exit(&mut self, mut state: PathState) {
        if let Some(cx) = self.loops.last_mut() {
            state.live.truncate(cx.floor);
            cx.exits.push(state);
        }
        self.ended = true;
    }

    /// The current path goes round the innermost loop again: its waiting
    /// moves at that level are `SFR-E0030`.
    fn report_loop_moves(&mut self) {
        let depth = self.loop_depth;
        let (now, later): (Vec<LoopMove>, Vec<LoopMove>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| pending.depth >= depth);
        self.pending = later;
        for pending in now {
            if !self.reported.insert(pending.order) {
                continue;
            }
            let name = &pending.name;
            self.emit_at(
                pending.order,
                ErrorId::MoveInLoop,
                pending.span,
                format!("cannot move `{name}` inside a loop; it was declared outside the loop"),
                None,
                Some(pending.ty.to_string()),
                Some("moved inside a loop".into()),
            );
            let moves = vec![Taken {
                span: pending.span,
                to: pending.to.clone(),
            }];
            self.want(pending.span, &moves);
            self.hint_own(pending.span, name);
            self.blame(name, moves);
        }
    }

    fn next_order(&mut self) -> usize {
        self.order += 1;
        self.order
    }

    fn emit(
        &mut self,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
        expected: Option<String>,
        actual: Option<String>,
    ) {
        let order = self.next_order();
        self.emit_at(order, id, span, message, suggestion, expected, actual);
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_at(
        &mut self,
        order: usize,
        id: ErrorId,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
        expected: Option<String>,
        actual: Option<String>,
    ) {
        self.spans.insert(span);
        // A diagnostic that waited may sort ahead of others, so keep a
        // few more than the cap until they are sorted.
        if self.diagnostics.len() >= 2 * MAX_DIAGNOSTICS {
            return;
        }
        self.diagnostics.push((
            order,
            Diagnostic::new(&self.file, &self.source, id, span, message, suggestion)
                .with_types(expected, actual),
            None,
        ));
    }
}

/// The state where two paths meet. A path that has ended adds nothing
/// (v0.69); otherwise a binding is live only where both are live, and the
/// moves in loops of both still wait. Where both have ended, so has the
/// result.
fn join(a: PathState, b: PathState) -> PathState {
    match (a.ended, b.ended) {
        (true, false) => return b,
        (false, true) => return a,
        _ => {}
    }
    let live = a
        .live
        .iter()
        .zip(&b.live)
        .map(|(sa, sb)| {
            sa.iter()
                .map(|(name, moved)| (name.clone(), join_moved(moved, sb.get(name))))
                .collect()
        })
        .collect();
    let mut pending = a.pending;
    for other in b.pending {
        if !pending.iter().any(|p| p.order == other.order) {
            pending.push(other);
        }
    }
    PathState {
        live,
        pending,
        ended: a.ended,
    }
}

/// Live only where both paths left it live; else the moves of both.
fn join_moved(a: &Moved, b: Option<&Moved>) -> Moved {
    match (a, b) {
        (Some(a), Some(Some(b))) if !Rc::ptr_eq(a, b) => {
            let new = b.iter().filter(|one| !a.contains(one));
            Some(a.iter().chain(new).take(MAX_TAKEN).cloned().collect())
        }
        (Some(a), _) => Some(a.clone()),
        (None, Some(b)) => b.clone(),
        (None, None) => Some(Rc::new([])),
    }
}

fn is_place(expr: &Expr) -> bool {
    place_parts(expr).is_some()
}

fn root_name(expr: &Expr) -> Option<&str> {
    place_parts(expr).map(|(name, _, _)| name)
}
