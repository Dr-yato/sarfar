//! Move checker for SARFAR v0.3.
//!
//! Runs after a clean typecheck and before the interpreter. `int` and `bool`
//! are copied. `string` and `[T]` are moved. `clone(expr)` is an explicit deep
//! copy. Borrows are not in this pass. See `docs/memory-safety.md`.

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
}

impl Checker<'_> {
    fn block(&mut self, block: &Block) {
        self.scopes.push(HashMap::new());
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { name, init, .. } => {
                self.expr(init, Mode::Move);
                self.define(name, self.ty(init.span()));
            }
            Stmt::Assign { name, value, .. } => {
                self.expr(value, Mode::Move);
                self.reinit(name);
            }
            Stmt::IndexAssign {
                name,
                name_span,
                index,
                value,
                ..
            } => {
                self.use_name(name, *name_span, Mode::Read);
                self.expr(index, Mode::Move);
                self.expr(value, Mode::Move);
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
                self.expr(iter, Mode::Move);
                let elem = match self.ty(iter.span()) {
                    Type::Array(inner) => *inner,
                    other => other,
                };
                self.loop_depth += 1;
                self.scopes.push(HashMap::new());
                self.define(name, elem);
                for stmt in &body.stmts {
                    self.stmt(stmt);
                }
                self.scopes.pop();
                self.loop_depth -= 1;
            }
            Stmt::Expr { expr, .. } => self.expr(expr, Mode::Move),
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
            Expr::Call { args, .. } => {
                for arg in args {
                    self.expr(arg, Mode::Move);
                }
            }
            Expr::Index { recv, index, span } => self.index(recv, index, *span, false),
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
            self.expr(recv, Mode::Move);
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
                    "Clone it before the move with `clone({name})`, or borrow it once borrows exist."
                )),
                Some(ty.to_string()),
                Some("moved".into()),
            );
            return;
        }
        if ty.is_copy() || mode == Mode::Read {
            return;
        }
        if intro < depth {
            self.emit(
                ErrorId::MoveInLoop,
                span,
                format!("cannot move `{name}` inside a loop; it was declared outside the loop"),
                Some(format!(
                    "Clone it on each use with `clone({name})`, or move it once before the loop."
                )),
                Some(ty.to_string()),
                Some("moved inside a loop".into()),
            );
        }
        self.mark_moved(name);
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
