//! After a clean type check: the program the move checker and the
//! interpreter run. Method calls become the plain calls the type checker
//! recorded, and `impl` functions become top-level functions named
//! `Type.name`.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::span::Span;

/// Picks a new name for the callee of the call at a span, if it has one.
pub(super) type Rename<'a> = &'a dyn Fn(Span, &str) -> Option<String>;

#[allow(clippy::too_many_arguments)]
pub(super) fn rewrite_program(
    program: &Program,
    calls: &HashMap<Span, Expr>,
    units: &HashSet<Span>,
    one_field: &HashMap<Span, String>,
    lends: &HashSet<Span>,
    reborrows: &HashSet<Span>,
    read_options: &HashSet<Span>,
    reads: &HashSet<Span>,
) -> Program {
    let rw = Rewriter {
        receivers: Default::default(),
        calls,
        rename: None,
        units: Some(units),
        one_field: Some(one_field),
        lends: Some(lends),
        reborrows: Some(reborrows),
        read_options: Some(read_options),
        reads: Some(reads),
    };
    let mut items = Vec::with_capacity(program.items.len());
    for item in &program.items {
        match item {
            // A trait's methods become body-less functions named `Trait.method`.
            // Calls through a bound call them; the move checker reads their
            // signatures, and lowering replaces the calls before anything runs.
            Item::Trait(decl) => {
                for method in &decl.methods {
                    items.push(Item::Function(Function {
                        name: method_key(&decl.name, &method.name),
                        name_span: method.name_span,
                        type_params: Vec::new(),
                        bounds: Vec::new(),
                        params: method.params.clone(),
                        ret: method.ret.clone(),
                        // The move checker reads the trait's clauses here,
                        // once; lowering copies them into each `impl`.
                        contracts: rw.contracts(&method.contracts),
                        body: Block {
                            stmts: Vec::new(),
                            span: method.span,
                        },
                        span: method.span,
                        public: false,
                        entry: None,
                    }));
                }
            }
            Item::Impl(block) => {
                for method in &block.methods {
                    let mut func = rw.function(method);
                    func.name = method_key(&block.type_name, &method.name);
                    items.push(Item::Function(func));
                }
            }
            Item::Function(func) => items.push(Item::Function(rw.function(func))),
            // A struct's invariants (v0.74) are expressions like any other.
            Item::Struct(decl) => items.push(Item::Struct(rw.struct_decl(decl))),
            Item::Main(main) => items.push(Item::Main(Main {
                span: main.span,
                body: rw.block(&main.body),
            })),
            // A constant's value may name other constants (v0.36).
            Item::Const(decl) => items.push(Item::Const(ConstDecl {
                init: rw.expr(&decl.init),
                ..decl.clone()
            })),
            Item::Test(test) => items.push(Item::Test(TestDecl {
                body: rw.block(&test.body),
                ..test.clone()
            })),
            other => items.push(other.clone()),
        }
    }
    Program { items }
}

pub(super) struct Rewriter<'a> {
    calls: &'a HashMap<Span, Expr>,
    /// The receivers, rewritten, of the method calls being rewritten,
    /// innermost last (see [`hollow`]).
    receivers: std::cell::RefCell<Vec<Option<Expr>>>,
    /// Renames the callee of a call, used by lowering (v0.23).
    rename: Option<Rename<'a>>,
    /// Names in patterns that are unit variants (v0.31); see
    /// [`Rewriter::bindings`].
    units: Option<&'a HashSet<Span>>,
    /// The names in `Some(d)` (v0.81), with the field each binds.
    one_field: Option<&'a HashMap<Span, String>>,
    /// Places lent without a written `&` (v0.72), by span: a call
    /// argument where the parameter is `&T`, and the source of a `for`
    /// loop over a borrow. Each gets its `&` written here.
    lends: Option<&'a HashSet<Span>>,
    /// Names of `&mut` borrows passed on without a written `&mut` to a
    /// built-in that takes one (v0.81), by span.
    reborrows: Option<&'a HashSet<Span>>,
    /// Places holding an `Option` or a `Result` that the call they are
    /// written in only copies (v0.81), by span.
    read_options: Option<&'a HashSet<Span>>,
    /// `&place` arguments that a reading built-in reads (v0.72), by the
    /// span of the borrow.
    reads: Option<&'a HashSet<Span>>,
}

impl<'a> Rewriter<'a> {
    /// A rewriter that only renames callees: the calls are already plain.
    pub(super) fn renaming(calls: &'a HashMap<Span, Expr>, rename: Rename<'a>) -> Self {
        Rewriter {
            receivers: Default::default(),
            calls,
            rename: Some(rename),
            units: None,
            one_field: None,
            lends: None,
            reborrows: None,
            read_options: None,
            reads: None,
        }
    }

    /// `expr` in a place where a borrow may be written, a call argument or
    /// a `for` source: with a `&` in front when the type checker lent it
    /// without one (v0.72). The borrow has the span of the place it lends.
    ///
    /// And the other way round: `&place` as an argument of a built-in that
    /// only reads it is the read of `place` (v0.72), so the `&` is dropped.
    fn lent(&self, expr: &Expr) -> Expr {
        if let Expr::Borrow {
            mutable: false,
            expr: place,
            span,
        } = expr
        {
            if self.reads.is_some_and(|r| r.contains(span)) {
                return self.expr(place);
            }
        }
        let out = self.expr(expr);
        let at = expr.span();
        if place_parts(&out).is_some() && self.read_options.is_some_and(|r| r.contains(&at)) {
            return Expr::Clone {
                expr: Box::new(out),
                span: at,
            };
        }
        let mutable = self.reborrows.is_some_and(|r| r.contains(&at));
        let implicit = mutable || self.lends.is_some_and(|l| l.contains(&at));
        if !implicit || matches!(out, Expr::Borrow { .. }) {
            return out;
        }
        Expr::Borrow {
            mutable,
            span: expr.span(),
            expr: Box::new(out),
        }
    }

    /// A pattern with each name the checker found to be a variant written
    /// as that variant's pattern (v0.31): a unit variant after `field:`, or
    /// a variant named alone at the top of an arm on an enum (v0.42).
    fn pattern(&self, pattern: &Pattern) -> Pattern {
        match pattern {
            Pattern::Name { name, span } if self.units.is_some_and(|u| u.contains(span)) => {
                Pattern::Fields {
                    name: name.clone(),
                    span: *span,
                    fields: Vec::new(),
                }
            }
            Pattern::Fields { name, span, fields } => Pattern::Fields {
                name: name.clone(),
                span: *span,
                fields: fields
                    .iter()
                    .map(|b| PatBinding {
                        // `Some(d)` is `Some(value: d)` (v0.81).
                        field: match self.one_field.and_then(|f| f.get(&b.field_span)) {
                            Some(field) if b.stands_alone() => field.clone(),
                            _ => b.field.clone(),
                        },
                        field_span: b.field_span,
                        pattern: self.pattern(&b.pattern),
                    })
                    .collect(),
            },
            // Inside tuple patterns too (v0.37).
            Pattern::Tuple { elems, span } => Pattern::Tuple {
                elems: elems.iter().map(|elem| self.pattern(elem)).collect(),
                span: *span,
            },
            Pattern::Or { alts, span } => Pattern::Or {
                alts: alts.iter().map(|alt| self.pattern(alt)).collect(),
                span: *span,
            },
            Pattern::At {
                name,
                name_span,
                pattern,
                span,
            } => Pattern::At {
                name: name.clone(),
                name_span: *name_span,
                pattern: Box::new(self.pattern(pattern)),
                span: *span,
            },
            other => other.clone(),
        }
    }

    fn arm(&self, arm: &MatchArm) -> MatchArm {
        MatchArm {
            pattern: self.pattern(&arm.pattern),
            guard: arm.guard.as_ref().map(|g| self.expr(g)),
            body: self.block(&arm.body),
            span: arm.span,
        }
    }

    pub(super) fn function(&self, func: &Function) -> Function {
        Function {
            contracts: self.contracts(&func.contracts),
            body: self.block(&func.body),
            ..func.clone()
        }
    }

    /// The clauses of a contract (v0.74), each condition rewritten.
    pub(super) fn contracts(&self, contracts: &[Contract]) -> Vec<Contract> {
        contracts
            .iter()
            .map(|clause| Contract {
                cond: self.expr(&clause.cond),
                ..clause.clone()
            })
            .collect()
    }

    pub(super) fn struct_decl(&self, decl: &StructDecl) -> StructDecl {
        StructDecl {
            invariants: self.contracts(&decl.invariants),
            ..decl.clone()
        }
    }

    pub(super) fn block(&self, block: &Block) -> Block {
        Block {
            stmts: block.stmts.iter().map(|s| self.stmt(s)).collect(),
            span: block.span,
        }
    }

    fn stmt(&self, stmt: &Stmt) -> Stmt {
        match stmt {
            Stmt::Let {
                mutable,
                name,
                name_span,
                ty,
                init,
                span,
            } => Stmt::Let {
                mutable: *mutable,
                name: name.clone(),
                name_span: *name_span,
                ty: ty.clone(),
                init: self.expr(init),
                span: *span,
            },
            Stmt::Assign {
                name,
                name_span,
                value,
                span,
            } => Stmt::Assign {
                name: name.clone(),
                name_span: *name_span,
                value: self.expr(value),
                span: *span,
            },
            Stmt::PlaceAssign {
                name,
                name_span,
                path,
                value,
                span,
            } => Stmt::PlaceAssign {
                name: name.clone(),
                name_span: *name_span,
                path: path
                    .iter()
                    .map(|step| match step {
                        Step::Index(index) => Step::Index(self.expr(index)),
                        field => field.clone(),
                    })
                    .collect(),
                value: self.expr(value),
                span: *span,
            },
            Stmt::LetTuple {
                mutable,
                pattern,
                init,
                span,
            } => Stmt::LetTuple {
                mutable: *mutable,
                pattern: self.pattern(pattern),
                init: self.expr(init),
                span: *span,
            },
            Stmt::Echo { value, span } => Stmt::Echo {
                value: self.expr(value),
                span: *span,
            },
            Stmt::Return { value, span } => Stmt::Return {
                value: self.expr(value),
                span: *span,
            },
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => Stmt::If {
                cond: self.expr(cond),
                then_branch: self.block(then_branch),
                else_branch: else_branch.as_ref().map(|branch| match branch {
                    ElseBranch::Block(block) => ElseBranch::Block(self.block(block)),
                    ElseBranch::If(inner) => ElseBranch::If(Box::new(self.stmt(inner))),
                }),
                span: *span,
            },
            Stmt::Repeat { count, body, span } => Stmt::Repeat {
                count: self.expr(count),
                body: self.block(body),
                span: *span,
            },
            Stmt::For {
                name,
                name_span,
                index,
                pattern,
                iter,
                body,
                span,
            } => Stmt::For {
                name: name.clone(),
                name_span: *name_span,
                index: index.clone(),
                pattern: pattern.as_ref().map(|p| self.pattern(p)),
                iter: self.lent(iter),
                body: self.block(body),
                span: *span,
            },
            Stmt::Expr { expr, span } => Stmt::Expr {
                expr: self.expr(expr),
                span: *span,
            },
            Stmt::Block { body, span } => Stmt::Block {
                body: self.block(body),
                span: *span,
            },
            Stmt::While { cond, body, span } => Stmt::While {
                cond: self.expr(cond),
                body: self.block(body),
                span: *span,
            },
            Stmt::Match {
                subject,
                arms,
                else_arm,
                span,
            } => Stmt::Match {
                subject: self.expr(subject),
                arms: arms.iter().map(|arm| self.arm(arm)).collect(),
                else_arm: else_arm.as_ref().map(|block| self.block(block)),
                span: *span,
            },
            Stmt::Break { .. } | Stmt::Continue { .. } => stmt.clone(),
        }
    }

    fn expr(&self, expr: &Expr) -> Expr {
        if let Expr::Name { name, .. } = expr {
            if name == RECEIVER {
                if let Some(receiver) = self
                    .receivers
                    .borrow_mut()
                    .last_mut()
                    .and_then(Option::take)
                {
                    return receiver;
                }
            }
        }
        // A method call becomes its plain call; a call of a function value an
        // `Apply`, a function used as a value a `FuncRef`, and a closure gets
        // its captures (v0.25).
        // An empty `{}` where a `Set` was expected becomes a set (v0.38). A
        // struct literal that leaves out fields with defaults gets them
        // written in (v0.41). `Type.name` without a call becomes a
        // `FuncRef` too (v0.50).
        if let Expr::Call { span, .. }
        | Expr::Name { span, .. }
        | Expr::Lambda { span, .. }
        | Expr::MapLit { span, .. }
        | Expr::Struct { span, .. }
        | Expr::Field { span, .. } = expr
        {
            if let Some(plain) = self.calls.get(span) {
                // A closure's rewrite keeps its signature; its body is the
                // one written (limits: a copy of each body held nested
                // closures the square of their size).
                if let (
                    Expr::Lambda {
                        params,
                        ret,
                        captures,
                        span,
                        ..
                    },
                    Expr::Lambda { body, .. },
                ) = (plain, expr)
                {
                    return Expr::Lambda {
                        params: params.clone(),
                        ret: ret.clone(),
                        body: self.block(body),
                        captures: captures.clone(),
                        span: *span,
                    };
                }
                // The receiver of a method call as written stands where
                // the kept call names [`RECEIVER`].
                if let Expr::Call { callee, .. } = expr {
                    if let Expr::Field { recv, .. } = callee.as_ref() {
                        let rewritten = self.expr(recv);
                        self.receivers.borrow_mut().push(Some(rewritten));
                        let out = self.children(plain);
                        self.receivers.borrow_mut().pop();
                        return out;
                    }
                }
                // The plain call's arguments may hold method calls of their own.
                return self.children(plain);
            }
        }
        self.children(expr)
    }

    fn children(&self, expr: &Expr) -> Expr {
        let boxed = |e: &Expr| Box::new(self.expr(e));
        match expr {
            Expr::Str { parts, lines, span } => Expr::Str {
                parts: parts
                    .iter()
                    .map(|part| match part {
                        StrPart::Expr(inner) => StrPart::Expr(self.expr(inner)),
                        text => text.clone(),
                    })
                    .collect(),
                lines: *lines,
                span: *span,
            },
            Expr::Unary { op, expr, span } => Expr::Unary {
                op: *op,
                expr: boxed(expr),
                span: *span,
            },
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => Expr::Binary {
                op: *op,
                left: boxed(left),
                right: boxed(right),
                span: *span,
            },
            Expr::Call { callee, args, span } => Expr::Call {
                callee: match (self.rename, callee.as_ref()) {
                    (
                        Some(rename),
                        Expr::Name {
                            name,
                            span: name_span,
                        },
                    ) => match rename(*span, name) {
                        Some(name) => Box::new(Expr::Name {
                            name,
                            span: *name_span,
                        }),
                        None => boxed(callee),
                    },
                    _ => boxed(callee),
                },
                args: args.iter().map(|a| self.lent(a)).collect(),
                span: *span,
            },
            Expr::Index { recv, index, span } => Expr::Index {
                recv: boxed(recv),
                index: boxed(index),
                span: *span,
            },
            Expr::Field {
                recv,
                field,
                field_span,
                span,
            } => Expr::Field {
                recv: boxed(recv),
                field: field.clone(),
                field_span: *field_span,
                span: *span,
            },
            Expr::Struct {
                enum_name,
                name,
                name_span,
                fields,
                base,
                span,
            } => Expr::Struct {
                base: base.as_ref().map(|b| boxed(b)),
                enum_name: enum_name.clone(),
                name: name.clone(),
                name_span: *name_span,
                fields: fields
                    .iter()
                    .map(|f| FieldInit {
                        value: self.expr(&f.value),
                        ..f.clone()
                    })
                    .collect(),
                span: *span,
            },
            Expr::Array { elems, span } => Expr::Array {
                elems: elems.iter().map(|e| self.expr(e)).collect(),
                span: *span,
            },
            Expr::Tuple { elems, span } => Expr::Tuple {
                elems: elems.iter().map(|e| self.expr(e)).collect(),
                span: *span,
            },
            Expr::Try { expr, span } => Expr::Try {
                expr: boxed(expr),
                span: *span,
            },
            Expr::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => Expr::If {
                cond: boxed(cond),
                then_branch: self.block(then_branch),
                else_branch: else_branch.as_ref().map(|block| self.block(block)),
                span: *span,
            },
            Expr::Match {
                subject,
                arms,
                else_arm,
                span,
            } => Expr::Match {
                subject: boxed(subject),
                arms: arms.iter().map(|arm| self.arm(arm)).collect(),
                else_arm: else_arm.as_ref().map(|block| self.block(block)),
                span: *span,
            },
            Expr::SetLit { elems, span } => Expr::SetLit {
                elems: elems.iter().map(|e| self.expr(e)).collect(),
                span: *span,
            },
            Expr::MapLit { entries, span } => Expr::MapLit {
                entries: entries
                    .iter()
                    .map(|(k, v)| (self.expr(k), self.expr(v)))
                    .collect(),
                span: *span,
            },
            Expr::TempRef { expr, span } => Expr::TempRef {
                expr: boxed(expr),
                span: *span,
            },
            Expr::Clone { expr, span } => Expr::Clone {
                expr: boxed(expr),
                span: *span,
            },
            Expr::Borrow {
                mutable,
                expr,
                span,
            } => Expr::Borrow {
                mutable: *mutable,
                expr: boxed(expr),
                span: *span,
            },
            Expr::Lambda {
                params,
                ret,
                body,
                captures,
                span,
            } => Expr::Lambda {
                params: params.clone(),
                ret: ret.clone(),
                body: self.block(body),
                captures: captures.clone(),
                span: *span,
            },
            Expr::Range {
                start,
                end,
                inclusive,
                span,
            } => Expr::Range {
                start: boxed(start),
                end: boxed(end),
                inclusive: *inclusive,
                span: *span,
            },
            Expr::Apply { callee, args, span } => Expr::Apply {
                callee: boxed(callee),
                args: args.iter().map(|a| self.lent(a)).collect(),
                span: *span,
            },
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Name { .. }
            | Expr::FuncRef { .. }
            | Expr::ConstRef { .. }
            | Expr::Error { .. } => expr.clone(),
        }
    }
}

/// The name that stands, in a rewritten method call kept for later, for the
/// receiver of the call as written (limits). `$` starts no program name.
pub(super) const RECEIVER: &str = "$receiver";

/// In `plain`, the rewritten call of the method call whose callee is
/// `callee`, replace the receiver when it is itself a call by
/// [`RECEIVER`]: the rewriter puts the receiver as written back, so the
/// kept call does not hold a copy of the whole chain before it (a chain
/// of 499 calls held the square of them, gigabytes).
pub(super) fn hollow(plain: &mut Expr, callee: &Expr) {
    if let Expr::Field { recv, .. } = callee {
        hollow_receiver(plain, recv);
    }
}

/// [`hollow`] with the receiver as written.
pub(super) fn hollow_receiver(plain: &mut Expr, recv: &Expr) {
    if !matches!(recv, Expr::Call { .. }) {
        return;
    }
    let target = recv.span();
    let Expr::Call { args, .. } = plain else {
        return;
    };
    let Some(first) = args.first_mut() else {
        return;
    };
    let slot = match first {
        Expr::Borrow { expr, .. } | Expr::TempRef { expr, .. } if expr.span() == target => {
            expr.as_mut()
        }
        other if other.span() == target => other,
        _ => return,
    };
    *slot = Expr::Name {
        name: RECEIVER.to_string(),
        span: target,
    };
}
