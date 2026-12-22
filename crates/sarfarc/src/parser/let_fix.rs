//! The fix of a binding written with `=`, `mut x = 1` or `x: int = x + 1`
//! (`SFR-E0005`, v0.81).
//!
//! The obvious text, the same statement with `:=`, is right only where the
//! name is new. In a block inside the one that binds `total`,
//! `total: money[EUR] := total + f` compiles, reads the outer `total`, and
//! adds to a second one that ends with the block: the sum outside stays
//! what it was, without a word. So a name that any block around the
//! statement binds, or a parameter, is never bound again under that name
//! here: the fix assigns to it, with the `mut` its declaration needs. Where
//! `mut x = x` could mean the outer one or a copy, the fix says how to
//! write each, the copy under a name of its own.
//!
//! The fixes are written after the file is parsed, from the tree, which
//! knows the blocks.

use std::collections::HashSet;

use crate::ast::*;
use crate::diagnostics::Diagnostic;
use crate::sources::local_line;
use crate::span::Span;

/// A statement whose fix is to be written: the span of the name it binds,
/// and the place of its diagnostic.
pub(super) struct Pending {
    pub(super) name: Span,
    pub(super) diagnostic: usize,
}

/// How a name is bound.
#[derive(Clone)]
enum Kind {
    Let {
        mutable: bool,
    },
    /// A `&mut` borrow: assigning to it changes what it was made from.
    Lent,
    /// A parameter, of a function or a closure, that is not a `&mut`.
    /// `lent` is a `&T`, which has to be cloned.
    Param {
        lent: bool,
    },
    /// By the pattern of an arm, or by a loop.
    Head,
}

struct Bound<'a> {
    name: &'a str,
    span: Span,
    kind: Kind,
}

/// Write the fix of every statement in `pending`.
pub(super) fn write_fixes(
    source: &str,
    program: &Program,
    pending: &[Pending],
    diagnostics: &mut [Diagnostic],
) {
    let mut finder = Finder {
        source,
        pending,
        scopes: Vec::new(),
        top: HashSet::new(),
        consts: HashSet::new(),
        fixes: Vec::new(),
    };
    for item in &program.items {
        match item {
            Item::Function(f) => {
                finder.top.insert(&f.name);
            }
            Item::Const(c) => {
                finder.top.insert(&c.name);
                finder.consts.insert(&c.name);
            }
            _ => {}
        }
    }
    for item in &program.items {
        match item {
            Item::Function(f) => finder.function(&f.params, &f.body),
            Item::Impl(block) => {
                for method in &block.methods {
                    finder.function(&method.params, &method.body);
                }
            }
            Item::Trait(decl) => {
                for method in &decl.methods {
                    if let Some(body) = &method.body {
                        finder.function(&method.params, body);
                    }
                }
            }
            Item::Main(main) => finder.block(Vec::new(), &main.body),
            Item::Test(test) => finder.block(Vec::new(), &test.body),
            _ => {}
        }
    }
    for (at, fix) in finder.fixes {
        diagnostics[at].suggested_fix = Some(fix);
    }
}

struct Finder<'a> {
    source: &'a str,
    pending: &'a [Pending],
    /// The names bound so far, by block, innermost last. The parameters of
    /// a function or a closure are a scope outside its body's.
    scopes: Vec<Vec<Bound<'a>>>,
    top: HashSet<&'a str>,
    consts: HashSet<&'a str>,
    fixes: Vec<(usize, String)>,
}

impl<'a> Finder<'a> {
    fn function(&mut self, params: &'a [Param], body: &'a Block) {
        let bound = params.iter().map(|p| Bound {
            name: &p.name,
            span: p.name_span,
            kind: param_kind(Some(&p.ty)),
        });
        self.scopes.push(bound.collect());
        self.block(Vec::new(), body);
        self.scopes.pop();
    }

    /// A block, whose own scope starts with the names of `head`.
    fn block(&mut self, head: Vec<Bound<'a>>, block: &'a Block) {
        self.scopes.push(head);
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.scopes.pop();
    }

    fn bind(&mut self, name: &'a str, span: Span, kind: Kind) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(Bound { name, span, kind });
        }
    }

    fn stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Let {
                mutable,
                name,
                name_span,
                ty,
                init,
                ..
            } => {
                self.expr(init);
                if let Some(pending) = self.pending.iter().find(|p| p.name == *name_span) {
                    let fix = self.fix(*mutable, name, ty.as_ref(), init);
                    self.fixes.push((pending.diagnostic, fix));
                }
                let kind = match init {
                    Expr::Borrow { mutable: true, .. } => Kind::Lent,
                    _ => Kind::Let { mutable: *mutable },
                };
                self.bind(name, *name_span, kind);
            }
            Stmt::LetTuple {
                mutable,
                pattern,
                init,
                ..
            } => {
                self.expr(init);
                for (name, span) in pattern.binds() {
                    self.bind(name, span, Kind::Let { mutable: *mutable });
                }
            }
            Stmt::Assign { value, .. }
            | Stmt::Echo { value, .. }
            | Stmt::Return { value, .. }
            | Stmt::Expr { expr: value, .. } => self.expr(value),
            Stmt::PlaceAssign { path, value, .. } => {
                for step in path {
                    if let Step::Index(index) = step {
                        self.expr(index);
                    }
                }
                self.expr(value);
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(Vec::new(), then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(Vec::new(), block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                    None => {}
                }
            }
            Stmt::Repeat { count, body, .. } => {
                self.expr(count);
                self.block(Vec::new(), body);
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.block(Vec::new(), body);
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
                self.expr(iter);
                let mut head = Vec::new();
                if let Some((name, span)) = index {
                    head.push(Bound {
                        name,
                        span: *span,
                        kind: Kind::Head,
                    });
                }
                match pattern {
                    Some(pattern) => head.extend(pattern_names(pattern)),
                    None => head.push(Bound {
                        name,
                        span: *name_span,
                        kind: match iter {
                            Expr::Borrow { mutable: true, .. } => Kind::Lent,
                            _ => Kind::Head,
                        },
                    }),
                }
                self.block(head, body);
            }
            Stmt::Block { body, .. } => self.block(Vec::new(), body),
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn arms(&mut self, subject: &'a Expr, arms: &'a [MatchArm], else_arm: Option<&'a Block>) {
        self.expr(subject);
        for arm in arms {
            if let Some(guard) = &arm.guard {
                self.expr(guard);
            }
            self.block(pattern_names(&arm.pattern), &arm.body);
        }
        if let Some(block) = else_arm {
            self.block(Vec::new(), block);
        }
    }

    /// Expressions hold blocks: closures, and `if` and `match` as values.
    fn expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        self.expr(inner);
                    }
                }
            }
            Expr::Unary { expr, .. }
            | Expr::Try { expr, .. }
            | Expr::TempRef { expr, .. }
            | Expr::Clone { expr, .. }
            | Expr::Borrow { expr, .. }
            | Expr::Field { recv: expr, .. } => self.expr(expr),
            Expr::Binary { left, right, .. }
            | Expr::Index {
                recv: left,
                index: right,
                ..
            }
            | Expr::Range {
                start: left,
                end: right,
                ..
            } => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Call { callee, args, .. } | Expr::Apply { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::Struct { fields, base, .. } => {
                for field in fields {
                    self.expr(&field.value);
                }
                if let Some(base) = base {
                    self.expr(base);
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(Vec::new(), then_branch);
                if let Some(block) = else_branch {
                    self.block(Vec::new(), block);
                }
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Expr::Lambda { params, body, .. } => {
                let bound = params.iter().map(|p| Bound {
                    name: &p.name,
                    span: p.name_span,
                    kind: param_kind(p.ty.as_ref()),
                });
                self.scopes.push(bound.collect());
                self.block(Vec::new(), body);
                self.scopes.pop();
            }
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Name { .. }
            | Expr::FuncRef { .. }
            | Expr::ConstRef { .. }
            | Expr::Error { .. } => {}
        }
    }

    /// `name2`, `name3`, ...: the first that nothing around has.
    fn fresh(&self, name: &str) -> String {
        (2..)
            .map(|n| format!("{name}{n}"))
            .find(|new| {
                !self.top.contains(new.as_str())
                    && !self.scopes.iter().flatten().any(|b| b.name == new)
            })
            .unwrap_or_default()
    }

    /// The edit for `mut name: ty = init`, given what is bound before it.
    fn fix(&self, mutable: bool, name: &str, ty: Option<&Type>, init: &Expr) -> String {
        let value = crate::pretty::expr_text(init);
        let value = if value.contains('\n') {
            "...".to_string()
        } else {
            value
        };
        let word = if mutable { "mut " } else { "" };
        let ty = ty.map(|ty| format!(": {ty}")).unwrap_or_default();
        let itself = matches!(init, Expr::Name { name: other, .. } if other == name);
        let reads = crate::contracts::names_in(init).iter().any(|n| n == name);
        let new = self.fresh(name);
        let depth = self
            .scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, scope)| {
                let bound = scope.iter().rev().find(|b| b.name == name)?;
                Some((at, bound))
            });
        let Some((at, bound)) = depth else {
            // A constant, or nothing at all, has the name.
            if reads || self.consts.contains(name) {
                let init = if itself {
                    format!("clone({name})")
                } else {
                    value
                };
                return format!("A binding is written with `:=`, and a new one needs a name of its own: `{word}{new}{ty} := {init}`. Use `{new}` in place of `{name}` from here on.");
            }
            return format!("A binding is written with `:=`: `{word}{name}{ty} := {value}`. Use `=` only to update a `mut` binding.");
        };
        let innermost = self.scopes.len() - 1;
        let here = at == innermost;
        let line = local_line(bound.span.start.line);
        let copy = format!("`{word}{new}{ty} := clone({name})`");
        match bound.kind {
            Kind::Let { mutable: is_mut } => {
                let wher = if here {
                    format!("on line {line}")
                } else {
                    format!("on line {line}, outside this block")
                };
                let declare = if is_mut {
                    format!("`{name}` is declared `mut` {wher}.")
                } else {
                    let how =
                        crate::declared::add_mut(self.source, line, bound.span.start.column, name);
                    format!("`{name}` is declared {wher}. Declare it with `mut` there: {how}.")
                };
                match (itself, here) {
                    (true, true) => format!("{declare} Then remove this line."),
                    (true, false) => format!("{declare} Then remove this line, and `{name}` is changed for the code after this block too. To change a copy for this block only, write {copy} instead, and use `{new}` in this block."),
                    (false, _) => format!("{declare} To give it a new value, write `{name} = {value}` here."),
                }
            }
            Kind::Lent if itself => format!("`{name}` is a `&mut` borrow already. To change what it was made from, remove this line. To change a copy for this block only, write {copy}, and use `{new}` in this block."),
            Kind::Lent => format!("`{name}` is a `&mut` borrow. To change what it was made from, write `{name} = {value}`."),
            Kind::Param { lent } => {
                let own = if lent {
                    format!("`mut {name} := clone({name})`")
                } else {
                    format!("`mut {name} := {name}`")
                };
                let first = format!("`{name}` is a parameter, which cannot be declared `mut`. Write {own} as the first line of the body");
                match (itself, at + 1 == innermost) {
                    (true, true) => format!("{first} in place of this line: a value of its own to change."),
                    (true, false) => format!("{first}, and remove this line, to change it for the whole body. To change a copy for this block only, write {copy} here, and use `{new}` in this block."),
                    (false, _) => format!("{first}, and `{name} = {value}` here."),
                }
            }
            Kind::Head if here => {
                let init = if itself {
                    format!("clone({name})")
                } else {
                    value
                };
                format!("`{name}` is bound by the line that opens this block, and a block binds a name once. Write `{word}{new}{ty} := {init}`, and use `{new}` in place of `{name}` from here on.")
            }
            Kind::Head => {
                let start = format!("`{name}` is bound by the pattern or the loop on line {line}, and cannot be assigned. Write `mut {new} := clone({name})` as the first line of the block that line opens");
                if itself {
                    format!("{start}, remove this line, and use `{new}` in place of `{name}` in all of that block.")
                } else {
                    format!("{start}, assign to `{new}` here (`{new} = ...`), and use `{new}` in place of `{name}` in all of that block, here too.")
                }
            }
        }
    }
}

fn param_kind(ty: Option<&Type>) -> Kind {
    match ty {
        Some(Type::RefMut(_)) => Kind::Lent,
        ty => Kind::Param {
            lent: matches!(ty, Some(Type::Ref(_))),
        },
    }
}

fn pattern_names(pattern: &Pattern) -> Vec<Bound<'_>> {
    let binds = pattern.binds().into_iter();
    binds
        .map(|(name, span)| Bound {
            name,
            span,
            kind: Kind::Head,
        })
        .collect()
}
