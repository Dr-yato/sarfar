//! Move and borrow checker for SARFAR v0.8.
//!
//! Runs after a clean typecheck and before the interpreter. `int` and `bool`
//! are copied. `string` and `[T]` are moved. `clone(expr)` is an explicit deep
//! copy. See `docs/memory-safety.md`.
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

use std::collections::HashMap;

use crate::ast::*;
use crate::diagnostics::{Diagnostic, ErrorId, MAX_DIAGNOSTICS};
use crate::span::Span;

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
}

struct Mention {
    /// Scope index that owns the binding, so a shadowing name is a different binding.
    scope: usize,
    name: String,
    arg: usize,
    touch: Touch,
    span: Span,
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
}

/// Mentions collected while checking one call's arguments.
struct CallCx {
    arg: usize,
    mentions: Vec<Mention>,
}

struct Slot {
    ty: Type,
    live: bool,
    /// `loop_depth` of the block that introduced this binding.
    intro_depth: u32,
}

pub fn check_moves(
    file: &str,
    source: &str,
    program: &Program,
    types: &HashMap<Span, Type>,
) -> Vec<Diagnostic> {
    let mut cx = Checker {
        file: file.to_string(),
        source: source.to_string(),
        types,
        diagnostics: Vec::new(),
        scopes: Vec::new(),
        loop_depth: 0,
        calls: Vec::new(),
        loop_borrows: Vec::new(),
        builtin_len: len_is_builtin(program),
        borrow_fns: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(func) if func.ret.is_ref() => Some(func.name.clone()),
                _ => None,
            })
            .collect(),
    };
    for item in &program.items {
        match item {
            Item::Function(func) => {
                cx.scopes.push(HashMap::new());
                for param in &func.params {
                    cx.define(&param.name, param.ty.clone());
                }
                cx.block(&func.body);
                cx.scopes.pop();
            }
            Item::Main(main) => cx.block(&main.body),
        }
    }
    cx.diagnostics
}

struct Checker<'a> {
    file: String,
    source: String,
    types: &'a HashMap<Span, Type>,
    diagnostics: Vec<Diagnostic>,
    scopes: Vec<HashMap<String, Slot>>,
    loop_depth: u32,
    /// One entry per call whose arguments are being checked, innermost last.
    calls: Vec<CallCx>,
    /// Live loans from enclosing `for` loops and borrow locals.
    loop_borrows: Vec<Loan>,
    /// `len(...)` is the built-in, which reads its argument.
    builtin_len: bool,
    /// Functions that return `&T` / `&mut T`.
    borrow_fns: std::collections::HashSet<String>,
}

impl Checker<'_> {
    fn block(&mut self, block: &Block) {
        self.scopes.push(HashMap::new());
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.pop_scope();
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
            Stmt::Let { name, init, .. } => {
                self.expr(init, Mode::Move);
                let ty = self.ty(init.span());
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
                    });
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
                self.reinit(name);
            }
            Stmt::IndexAssign {
                name,
                name_span,
                indexes,
                value,
                ..
            } => {
                // Same order as the interpreter: indexes, value, then the array.
                // A move of `name` inside an index or the value is then a use
                // after move here, not a moved slot at run time.
                for index in indexes {
                    self.expr(index, Mode::Move);
                }
                self.expr(value, Mode::Move);
                self.use_name(name, *name_span, Mode::Read);
                self.forbid_loop_borrowed(name, *name_span, "assign into");
            }
            Stmt::Echo { value, .. } => self.expr(value, Mode::Read),
            Stmt::Return { value, .. } => self.expr(value, Mode::Move),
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
                self.merge(&then_state, &else_state);
            }
            Stmt::Repeat { count, body, .. } => {
                self.expr(count, Mode::Read);
                self.loop_depth += 1;
                self.block(body);
                self.loop_depth -= 1;
            }
            Stmt::For {
                name, iter, body, ..
            } => {
                // `for v in &xs` lends `xs` to the loop; `for v in xs` moves it.
                let lent = match iter {
                    Expr::Borrow { mutable, expr, .. } => match place_parts(expr) {
                        Some((name, span, indexes)) => {
                            for index in indexes {
                                self.expr(index, Mode::Move);
                            }
                            self.use_name(name, span, Mode::Borrow { mutable: *mutable });
                            self.resolve(name).map(|scope| Loan {
                                scope,
                                name: name.to_string(),
                                exclusive: *mutable,
                                holder: "a `for` loop".into(),
                                region: None,
                            })
                        }
                        None => {
                            self.expr(expr, Mode::Read);
                            None
                        }
                    },
                    _ => {
                        self.expr(iter, Mode::Move);
                        None
                    }
                };
                let elem = match self.ty(iter.span()).referent().clone() {
                    Type::Array(inner) if matches!(iter, Expr::Borrow { mutable: true, .. }) => {
                        Type::RefMut(inner)
                    }
                    Type::Array(inner) if matches!(iter, Expr::Borrow { .. }) => Type::Ref(inner),
                    Type::Array(inner) => *inner,
                    other => other,
                };
                let pushed = lent.is_some();
                if let Some(entry) = lent {
                    self.loop_borrows.push(entry);
                }
                self.loop_depth += 1;
                self.scopes.push(HashMap::new());
                self.define(name, elem);
                for stmt in &body.stmts {
                    self.stmt(stmt);
                }
                self.pop_scope();
                self.loop_depth -= 1;
                if pushed {
                    self.loop_borrows.pop();
                }
            }
            // Discarding a returned borrow does not move anything.
            Stmt::Expr { expr, .. } if self.returns_borrow(expr) => self.expr(expr, Mode::Read),
            Stmt::Expr { expr, .. } => self.expr(expr, Mode::Move),
            Stmt::Block { body, .. } => self.block(body),
        }
    }

    fn expr(&mut self, expr: &Expr, mode: Mode) {
        match expr {
            Expr::Error { .. } | Expr::Int { .. } | Expr::Bool { .. } => {}
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner, Mode::Read);
                    }
                }
            }
            Expr::Name { name, span } => self.use_name(name, *span, mode),
            Expr::Clone { expr, .. } => {
                if let Expr::Index { recv, index, span } = expr.as_ref() {
                    self.index(recv, index, *span, true);
                } else {
                    self.expr(expr, Mode::Read);
                }
            }
            Expr::Unary { expr, .. } => self.expr(expr, Mode::Read),
            Expr::Binary { left, right, .. } => {
                // Both sides, including `&&` and `||`. Execution may skip the
                // right side; rejecting that move is conservative.
                self.expr(left, Mode::Read);
                self.expr(right, Mode::Read);
            }
            Expr::Call { callee, args, .. }
                if self.builtin_len
                    && matches!(callee.as_ref(), Expr::Name { name, .. } if name == BUILTIN_LEN) =>
            {
                for arg in args {
                    self.expr(arg, Mode::Read);
                }
            }
            Expr::Call { callee, args, span } => {
                self.calls.push(CallCx {
                    arg: 0,
                    mentions: Vec::new(),
                });
                for (i, arg) in args.iter().enumerate() {
                    if let Some(cx) = self.calls.last_mut() {
                        cx.arg = i;
                    }
                    self.expr(arg, Mode::Move);
                }
                if let Some(cx) = self.calls.pop() {
                    self.call_conflicts(&cx.mentions);
                }
                self.borrowed_result(callee, *span, mode);
            }
            // Lending `xs[i]` lends `xs`: an element loan is checked as a loan of
            // the whole array, so `f(&mut xs[0], &xs[1])` is a conflict.
            Expr::Borrow { mutable, expr, .. } => match place_parts(expr) {
                // Indexes run before the loan is taken, so check them first.
                Some((name, span, indexes)) => {
                    for index in indexes {
                        self.expr(index, Mode::Move);
                    }
                    self.use_name(name, span, Mode::Borrow { mutable: *mutable });
                }
                None => self.expr(expr, Mode::Read),
            },
            // A read of a stored element copies it and leaves the array whole.
            Expr::Index { recv, index, span } => self.index(recv, index, *span, mode == Mode::Read),
            Expr::Array { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Mode::Move);
                }
            }
        }
    }

    fn index(&mut self, recv: &Expr, index: &Expr, span: Span, allow_non_copy: bool) {
        if is_place(recv) {
            self.expr(recv, Mode::Read);
            self.expr(index, Mode::Move);
            let elem = self.ty(span);
            if !allow_non_copy && !elem.is_copy() && elem != Type::Error {
                let root = root_name(recv).unwrap_or("the array");
                self.emit(
                    ErrorId::MoveOutOfIndex,
                    span,
                    format!("cannot move a value of type `{elem}` out of `{root}`"),
                    Some(format!(
                        "Copy the element with `clone({root}[...])`. Indexing a stored array moves out only `int` and `bool`."
                    )),
                    Some("int or bool".into()),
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
            self.expr(index, Mode::Move);
        }
    }

    fn use_name(&mut self, name: &str, span: Span, mode: Mode) {
        let depth = self.loop_depth;
        let Some((ty, live, intro)) = self
            .lookup(name)
            .map(|slot| (slot.ty.clone(), slot.live, slot.intro_depth))
        else {
            return;
        };
        if !live {
            self.emit(
                ErrorId::UseAfterMove,
                span,
                format!("use of moved value `{name}`"),
                Some(format!(
                    "Clone it before the move with `clone({name})`, or pass `&{name}` to a function that borrows it."
                )),
                Some(ty.to_string()),
                Some("moved".into()),
            );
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
            _ => Touch::Read,
        };
        self.mention(name, touch, span);
        if let Mode::Borrow { mutable: true } = mode {
            self.forbid_loop_borrowed(name, span, "mutably borrow");
        }
        if touch != Touch::Move {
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
            return;
        }
        if ty.is_ref() {
            self.emit(
                ErrorId::MoveOutOfBorrow,
                span,
                format!("cannot move `{name}` because it is borrowed, not owned"),
                Some(format!(
                    "Use `clone({name})` for an owned copy, or pass it on as `&{name}`."
                )),
                Some(ty.referent().to_string()),
                Some(ty.to_string()),
            );
            return;
        }
        if intro < depth {
            self.emit(
                ErrorId::MoveInLoop,
                span,
                format!("cannot move `{name}` inside a loop; it was declared outside the loop"),
                Some(format!(
                    "Clone it on each use with `clone({name})`, borrow it with `&{name}`, or move it once before the loop."
                )),
                Some(ty.to_string()),
                Some("moved inside a loop".into()),
            );
        }
        self.mark_moved(name);
    }

    /// Record how the current call arguments touch `name`.
    fn mention(&mut self, name: &str, touch: Touch, span: Span) {
        if self.calls.is_empty() {
            return;
        }
        let Some(scope) = self.resolve(name) else {
            return;
        };
        for cx in &mut self.calls {
            cx.mentions.push(Mention {
                scope,
                name: name.to_string(),
                arg: cx.arg,
                touch,
                span,
            });
        }
    }

    /// Two arguments of one call conflict when one lends `x` exclusively and the
    /// other mentions `x` at all, or one lends `x` and the other moves it.
    fn call_conflicts(&mut self, mentions: &[Mention]) {
        let mut reported: Vec<(usize, &str)> = Vec::new();
        for (i, a) in mentions.iter().enumerate() {
            for b in &mentions[i + 1..] {
                if a.scope != b.scope || a.name != b.name || a.arg == b.arg {
                    continue;
                }
                let exclusive = a.touch == Touch::Exclusive || b.touch == Touch::Exclusive;
                let lent_and_moved = matches!(
                    (a.touch, b.touch),
                    (Touch::Shared, Touch::Move) | (Touch::Move, Touch::Shared)
                );
                if !(exclusive || lent_and_moved) || reported.contains(&(a.scope, a.name.as_str()))
                {
                    continue;
                }
                reported.push((a.scope, a.name.as_str()));
                let name = &a.name;
                let (message, fix) = if exclusive {
                    (
                        format!("`{name}` is lent as `&mut {name}` and used again in the same call"),
                        format!("A `&mut` borrow must be the only use of `{name}` in a call. Copy what you need into a local first, for example `first := {name}[0]`."),
                    )
                } else {
                    (
                        format!("`{name}` is moved in the same call that borrows it"),
                        format!("Pass `clone({name})` instead of moving it, or make the call in two steps."),
                    )
                };
                self.emit(
                    ErrorId::BorrowConflict,
                    b.span,
                    message,
                    Some(fix),
                    None,
                    Some("borrowed".into()),
                );
            }
        }
    }

    fn forbid_loop_borrowed(&mut self, name: &str, span: Span, action: &str) {
        let Some(holder) = self.loan_on(name, false) else {
            return;
        };
        self.emit(
            ErrorId::BorrowConflict,
            span,
            format!("cannot {action} `{name}` while {holder} borrows it"),
            Some(format!(
                "Change `{name}` after the loan ends, or work on `clone({name})` while it is borrowed."
            )),
            None,
            Some("borrowed".into()),
        );
    }

    /// Who holds a live loan of `name` (only `&mut` loans when `exclusive_only`).
    fn loan_on(&self, name: &str, exclusive_only: bool) -> Option<String> {
        let scope = self.resolve(name)?;
        self.loop_borrows
            .iter()
            .rev()
            .find(|loan| {
                loan.scope == scope && loan.name == name && (loan.exclusive || !exclusive_only)
            })
            .map(|loan| loan.holder.clone())
    }

    /// The bindings a borrow expression lends, with whether the loan is `&mut`:
    /// the root of `&place`, or every loan passed into a borrow-returning call.
    fn loan_roots(&self, expr: &Expr) -> Vec<(String, bool)> {
        match expr {
            Expr::Borrow { mutable, expr, .. } => place_parts(expr)
                .map(|(name, _, _)| vec![(name.to_string(), *mutable)])
                .unwrap_or_default(),
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::Name { name, .. } if self.borrow_fns.contains(name) => {
                    args.iter().flat_map(|arg| self.loan_roots(arg)).collect()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// A call that returns a borrow may be read or passed on to a borrow
    /// parameter, but a non-copy result cannot be moved out of it.
    fn borrowed_result(&mut self, callee: &Expr, span: Span, mode: Mode) {
        let Expr::Name { name, .. } = callee else {
            return;
        };
        if mode != Mode::Move || !self.borrow_fns.contains(name) {
            return;
        }
        let ty = self.ty(span);
        if ty.is_ref() || ty.is_copy() || ty == Type::Error {
            return;
        }
        self.emit(
            ErrorId::MoveOutOfBorrow,
            span,
            format!("cannot move the value that `{name}` returns, because it is borrowed"),
            Some("Read it in place, pass it straight to a `&` parameter, or wrap the call in `clone(...)` for an owned copy.".into()),
            Some(ty.to_string()),
            Some(format!("&{ty}")),
        );
    }

    fn returns_borrow(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { name, .. } => self.borrow_fns.contains(name),
                _ => false,
            },
            _ => false,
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
                name.to_string(),
                Slot {
                    ty,
                    live: true,
                    intro_depth,
                },
            );
        }
    }

    fn reinit(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(slot) = scope.get_mut(name) {
                slot.live = true;
                return;
            }
        }
    }

    fn mark_moved(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(slot) = scope.get_mut(name) {
                slot.live = false;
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

    fn snapshot(&self) -> Vec<HashMap<String, bool>> {
        self.scopes
            .iter()
            .map(|scope| {
                scope
                    .iter()
                    .map(|(name, slot)| (name.clone(), slot.live))
                    .collect()
            })
            .collect()
    }

    fn restore(&mut self, snap: &[HashMap<String, bool>]) {
        for (scope, saved) in self.scopes.iter_mut().zip(snap) {
            for (name, live) in saved {
                if let Some(slot) = scope.get_mut(name) {
                    slot.live = *live;
                }
            }
        }
    }

    fn merge(
        &mut self,
        then_state: &[HashMap<String, bool>],
        else_state: &[HashMap<String, bool>],
    ) {
        for (scope, (then_scope, else_scope)) in self
            .scopes
            .iter_mut()
            .zip(then_state.iter().zip(else_state))
        {
            for (name, slot) in scope.iter_mut() {
                let then_live = then_scope.get(name).copied().unwrap_or(false);
                let else_live = else_scope.get(name).copied().unwrap_or(false);
                slot.live = then_live && else_live;
            }
        }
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
        if self.diagnostics.len() >= MAX_DIAGNOSTICS {
            return;
        }
        self.diagnostics.push(
            Diagnostic::new(&self.file, &self.source, id, span, message, suggestion)
                .with_types(expected, actual),
        );
    }
}

fn is_place(expr: &Expr) -> bool {
    match expr {
        Expr::Name { .. } => true,
        Expr::Index { recv, .. } => is_place(recv),
        _ => false,
    }
}

fn root_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Name { name, .. } => Some(name),
        Expr::Index { recv, .. } => root_name(recv),
        _ => None,
    }
}
