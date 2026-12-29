//! Lowering of a checked AST to the interpreter's ops. Blocks, loops, and
//! `match` arms open and close scopes explicitly, so `break` and `continue`
//! can unwind exactly the blocks they leave.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::flat::Kind;
use super::ops::{Clause, Op, PathOp};
use super::slots::{Names, Var};
use super::CompiledFn;
use crate::ast::*;
use crate::span::Span;

#[derive(Clone, Copy)]
enum Use {
    Move,
    Read,
}

/// A loop being compiled: where `break` and `continue` jump, and how many open
/// blocks they must close on the way.
struct LoopCx {
    /// Open-block depth just outside the loop body.
    body_depth: usize,
    /// `repeat` and `for` keep an entry in `Frame::loops` that `break` must drop.
    frame_loop: bool,
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

/// The run-time currency checks of a program (v0.75), and which of them
/// the compiler has written into the code. A check that belongs to code
/// that was compiled and is in none of it would let a value through
/// unchecked, so the interpreter refuses to start then.
pub(super) struct Checks<'a> {
    pub(super) all: &'a crate::currency::CurrencyChecks,
    /// What each JSON call reads or writes (v0.77), by the span of the
    /// call. A call without one does not run.
    pub(super) json: &'a crate::json::Codecs,
    pub(super) emitted: RefCell<HashSet<Span>>,
    /// The names of the variables (v0.83).
    pub(super) names: RefCell<Names>,
    /// The constants (v0.36), each with its place among them, in the order
    /// they are computed.
    pub(super) consts: HashMap<String, u32>,
    /// The enums whose variants all have no fields (v0.93).
    pub(super) tags: HashSet<String>,
}

/// The variables of one block being compiled (v0.83): each name with its
/// place, and the first place the block's own variables may take.
struct OpenBlock {
    vars: HashMap<u32, u32>,
    start: u32,
}

struct Compiler<'a> {
    code: Vec<Op>,
    /// For the ops that leave a plain value, as the type checker types it, or
    /// bind one: what kind of value it is (v0.89, for [`super::flat`]).
    kinds: Vec<(u32, Kind)>,
    /// Number of `Enter`s not yet matched by an `Exit` on the straight-line path.
    depth: usize,
    loops: Vec<LoopCx>,
    types: &'a HashMap<Span, Type>,
    /// The run-time currency checks (v0.75), each emitted right after the
    /// expression whose value it checks.
    checks: &'a Checks<'a>,
    /// Declared functions; a call to another built-in name is the built-in.
    user_fns: &'a HashSet<String>,
    /// Compiling `main`, where a failed `?` stops the program.
    in_main: bool,
    /// Closure bodies compiled so far, in the order met (v0.25). A closure
    /// is numbered by its index here, not by its span: lowering may copy a
    /// function, and with it each closure inside, for several types.
    lambdas: &'a RefCell<Vec<CompiledFn>>,
    /// The blocks open here, innermost last, with the variables they have
    /// bound so far, and the next free place in the frame (v0.83).
    blocks: Vec<OpenBlock>,
    next: u32,
}

/// A function, and the hidden function that checks its `ensures` clauses
/// when it has any (v0.74), with the variables of the function that keep
/// what the hidden one gets after `result`.
///
/// The `requires` clauses run first, in the function's own frame, where
/// the parameters are; then each parameter an `ensures` names is copied
/// into a hidden slot, since the body may move or shadow it; then the body.
/// A `return` hands the value and those copies to the hidden function,
/// whose parameters are `result` and the parameters by their own names, so
/// a clause is compiled once, as it is written.
pub(super) fn compile_function(
    func: &Function,
    types: &HashMap<Span, Type>,
    checks: &Checks,
    user_fns: &HashSet<String>,
    lambdas: &RefCell<Vec<CompiledFn>>,
) -> (CompiledFn, Option<(CompiledFn, Vec<Var>)>) {
    let mut compiler = Compiler::new(types, checks, user_fns, false, lambdas);
    let params: Vec<String> = func.params.iter().map(|param| param.name.clone()).collect();
    let param_vars = compiler.params(&params);
    // A copy lowering made for one type, `describe<Tag>`, is the function
    // the program declares.
    let owner = func
        .name
        .split('<')
        .next()
        .unwrap_or(&func.name)
        .to_string();
    let of_kind = |kind: ContractKind| func.contracts.iter().filter(move |c| c.kind == kind);
    for clause in of_kind(ContractKind::Requires) {
        compiler.clause(clause, &owner, &params);
    }
    // The parameters the `ensures` clauses name, in parameter order.
    let mut named: Vec<String> = Vec::new();
    for clause in of_kind(ContractKind::Ensures) {
        named.extend(crate::contracts::names_in(&clause.cond));
    }
    let kept: Vec<String> = params
        .iter()
        .filter(|param| named.contains(param))
        .cloned()
        .collect();
    let has_ensures = of_kind(ContractKind::Ensures).next().is_some();
    let mut kept_in = Vec::new();
    if has_ensures {
        for name in &kept {
            let var = compiler.var(name);
            let into = compiler.declare(&crate::contracts::old_slot(name));
            compiler.code.push(Op::Snapshot { var, into });
            kept_in.push(into);
        }
    }
    compiler.block(&func.body);
    // A function declared without `-> type` (v0.72) returns nothing when
    // its body ends: the empty tuple a bare `return` gives, which the
    // call statement drops. The `return` checks the `ensures` clauses
    // (v0.74), as every other `return` does, and a broken one points at
    // the body's closing `}`.
    if func.ret.is_nothing() {
        let end = func.body.span.end;
        compiler.code.push(Op::MakeTuple(0));
        compiler.code.push(Op::Return {
            span: Span::new(
                crate::span::Pos::new(end.line, end.column.saturating_sub(1).max(1)),
                end,
            ),
        });
    }
    let body = CompiledFn {
        name: func.name.clone(),
        params: param_vars,
        code: compiler.code,
        kinds: compiler.kinds,
        gives: Kind::of(&func.ret, &checks.tags),
        ensures: None,
        ..CompiledFn::default()
    };
    if !has_ensures {
        return (body, None);
    }
    let mut checker = Compiler::new(types, checks, user_fns, false, lambdas);
    let mut names = vec![RESULT.to_string()];
    names.extend(kept.iter().cloned());
    let vars = checker.params(&names);
    for clause in of_kind(ContractKind::Ensures) {
        checker.clause(clause, &owner, &names);
    }
    let slot = checker.var(RESULT);
    checker.code.push(Op::ContractDone { slot });
    let checker = CompiledFn {
        name: format!("<ensures {}>", func.name),
        params: vars,
        code: checker.code,
        ensures: None,
        ..CompiledFn::default()
    };
    (body, Some((checker, kept_in)))
}

/// The hidden function that checks the invariants of a struct (v0.74),
/// the variable that holds the value it checks, and the fields its clauses
/// name: the interpreter binds each to a loan of that field of the value.
pub(super) fn compile_invariants(
    decl: &StructDecl,
    types: &HashMap<Span, Type>,
    checks: &Checks,
    user_fns: &HashSet<String>,
    lambdas: &RefCell<Vec<CompiledFn>>,
) -> (CompiledFn, Var, Vec<(String, Var)>) {
    let mut compiler = Compiler::new(types, checks, user_fns, false, lambdas);
    let fields: Vec<String> = decl.fields.iter().map(|f| f.name.clone()).collect();
    let mut named: Vec<String> = Vec::new();
    for clause in &decl.invariants {
        named.extend(crate::contracts::names_in(&clause.cond));
    }
    compiler.open_block();
    let slot = compiler.declare(crate::contracts::SELF_SLOT);
    let read: Vec<(String, Var)> = fields
        .iter()
        .filter(|field| named.contains(field))
        .map(|field| (field.clone(), compiler.declare(field)))
        .collect();
    for clause in &decl.invariants {
        compiler.clause(clause, declared_name(&decl.name), &fields);
    }
    compiler.code.push(Op::ContractDone { slot });
    let compiled = CompiledFn {
        name: format!("<invariant {}>", decl.name),
        params: Vec::new(),
        code: compiler.code,
        ensures: None,
        ..CompiledFn::default()
    };
    (compiled, slot, read)
}

/// The constants in the order they are computed (v0.36): each after the
/// constants it uses. Each lives at its position here (v0.83).
pub(super) fn constant_order<'a>(
    consts: &[&'a ConstDecl],
    needs: &HashMap<String, Vec<(String, String)>>,
) -> Vec<&'a ConstDecl> {
    fn visit<'a>(
        decl: &'a ConstDecl,
        by_slot: &HashMap<String, &'a ConstDecl>,
        needs: &HashMap<String, Vec<(String, String)>>,
        seen: &mut HashSet<String>,
        order: &mut Vec<&'a ConstDecl>,
    ) {
        if !seen.insert(const_slot(&decl.name)) {
            return;
        }
        let mut deps = Vec::new();
        const_refs(&decl.init, &mut deps);
        // And the constants that the invariants of the structs it builds
        // read (v0.74), which run while it is computed.
        if let Some(read) = needs.get(&decl.name) {
            deps.extend(read.iter().map(|(slot, _)| slot.clone()));
        }
        for dep in deps {
            if let Some(next) = by_slot.get(&dep) {
                visit(next, by_slot, needs, seen, order);
            }
        }
        order.push(decl);
    }
    let by_slot: HashMap<String, &ConstDecl> =
        consts.iter().map(|c| (const_slot(&c.name), *c)).collect();
    let mut order: Vec<&ConstDecl> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for decl in consts {
        visit(decl, &by_slot, needs, &mut seen, &mut order);
    }
    order
}

/// The code that computes every constant (v0.36), binding each to its slot
/// in the outermost scope.
pub(super) fn compile_constants(
    order: &[&ConstDecl],
    types: &HashMap<Span, Type>,
    checks: &Checks,
    user_fns: &HashSet<String>,
    lambdas: &RefCell<Vec<CompiledFn>>,
) -> Vec<Op> {
    let mut compiler = Compiler::new(types, checks, user_fns, true, lambdas);
    // The frame that computes them begins where they do.
    compiler.next = order.len() as u32;
    for decl in order {
        compiler.expr(&decl.init, Use::Move);
        let var = compiler.var(&const_slot(&decl.name));
        compiler.code.push(Op::Bind {
            var,
            mutable: false,
        });
    }
    compiler.code
}

/// The slots of the constants an initializer reads.
fn const_refs(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::ConstRef { slot, .. } => out.push(slot.clone()),
        Expr::Str { parts, .. } => {
            for part in parts {
                if let StrPart::Expr(e) = part {
                    const_refs(e, out);
                }
            }
        }
        Expr::Unary { expr, .. } | Expr::Field { recv: expr, .. } => const_refs(expr, out),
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
            const_refs(left, out);
            const_refs(right, out);
        }
        Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
            for e in elems {
                const_refs(e, out);
            }
        }
        Expr::MapLit { entries, .. } => {
            for (k, v) in entries {
                const_refs(k, out);
                const_refs(v, out);
            }
        }
        // Defaults are written into the literal by now; `..base` (v0.41)
        // may be a constant too.
        Expr::Struct { fields, base, .. } => {
            for f in fields {
                const_refs(&f.value, out);
            }
            if let Some(base) = base {
                const_refs(base, out);
            }
        }
        _ => {}
    }
}

pub(super) fn compile_block(
    block: &Block,
    types: &HashMap<Span, Type>,
    checks: &Checks,
    user_fns: &HashSet<String>,
    in_main: bool,
    lambdas: &RefCell<Vec<CompiledFn>>,
) -> (Vec<Op>, Vec<(u32, Kind)>) {
    let mut compiler = Compiler::new(types, checks, user_fns, in_main, lambdas);
    compiler.block(block);
    (compiler.code, compiler.kinds)
}

/// Hidden local holding a `match` subject. `$` cannot start a SARFAR name.
pub(super) const MATCH_SLOT: &str = "$match";

fn is_place(expr: &Expr) -> bool {
    place_parts(expr).is_some()
}

impl<'a> Compiler<'a> {
    fn new(
        types: &'a HashMap<Span, Type>,
        checks: &'a Checks<'a>,
        user_fns: &'a HashSet<String>,
        in_main: bool,
        lambdas: &'a RefCell<Vec<CompiledFn>>,
    ) -> Compiler<'a> {
        Compiler {
            code: Vec::new(),
            kinds: Vec::new(),
            depth: 0,
            loops: Vec::new(),
            types,
            checks,
            user_fns,
            in_main,
            lambdas,
            blocks: Vec::new(),
            next: 0,
        }
    }

    fn name_id(&self, name: &str) -> u32 {
        self.checks.names.borrow_mut().id(name)
    }

    fn open_block(&mut self) {
        self.blocks.push(OpenBlock {
            vars: HashMap::new(),
            start: self.next,
        });
    }

    fn close_block(&mut self) {
        if let Some(block) = self.blocks.pop() {
            self.next = block.start;
        }
    }

    /// The variable `name` of the innermost block: a new one, or, when the
    /// block has bound the name before, the one it is bound to again.
    fn declare(&mut self, name: &str) -> Var {
        let name = self.name_id(name);
        let Some(block) = self.blocks.last_mut() else {
            return Var::unknown(name);
        };
        if let Some(&at) = block.vars.get(&name) {
            return Var { at, name };
        }
        let at = self.next;
        block.vars.insert(name, at);
        self.next += 1;
        Var { at, name }
    }

    /// The variable `name` means here: that of the innermost block that has
    /// bound it, or else a constant.
    fn var(&self, name: &str) -> Var {
        let id = self.name_id(name);
        for block in self.blocks.iter().rev() {
            if let Some(&at) = block.vars.get(&id) {
                return Var { at, name: id };
            }
        }
        match self.checks.consts.get(name) {
            Some(at) => Var {
                at: at | Var::GLOBAL,
                name: id,
            },
            None => Var::unknown(id),
        }
    }

    /// The parameters of the function being compiled, bound when it is
    /// called.
    fn params(&mut self, names: &[String]) -> Vec<Var> {
        self.open_block();
        names.iter().map(|name| self.declare(name)).collect()
    }

    /// One clause of a contract (v0.74): its condition, read, between the
    /// two ops that say which clause is being checked. `known` holds the
    /// names whose values a broken clause shows. A `?` in a clause stops
    /// the program, as in `main`: a clause never returns for its function.
    fn clause(&mut self, clause: &Contract, owner: &str, known: &[String]) {
        let names = crate::contracts::names_in(&clause.cond)
            .into_iter()
            .filter(|name| known.contains(name))
            .collect();
        let info = Rc::new(Clause {
            kind: clause.kind,
            owner: owner.to_string(),
            text: clause.text(),
            cond: clause.source.clone(),
            span: clause.span,
            names,
            inherited: clause.inherited.clone(),
        });
        self.code.push(Op::ContractBegin(info.clone()));
        let in_main = std::mem::replace(&mut self.in_main, true);
        self.expr(&clause.cond, Use::Read);
        self.in_main = in_main;
        self.code.push(Op::ContractCheck(info));
    }

    fn block(&mut self, block: &Block) {
        self.enter();
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        self.exit();
    }

    /// A block, or with `tail` set a branch of an `if` / `match` used as a
    /// value: its last expression is left on the stack, not popped.
    fn branch(&mut self, block: &Block, tail: Option<Use>) {
        self.enter();
        self.stmts_with_tail(&block.stmts, tail);
        self.exit();
    }

    fn stmts_with_tail(&mut self, stmts: &[Stmt], tail: Option<Use>) {
        for (i, stmt) in stmts.iter().enumerate() {
            match (tail, stmt) {
                (Some(mode), Stmt::Expr { expr, .. }) if i + 1 == stmts.len() => {
                    self.expr(expr, mode)
                }
                _ => self.stmt(stmt),
            }
        }
    }

    fn enter(&mut self) {
        self.open_block();
        self.code.push(Op::Enter);
        self.depth += 1;
    }

    fn exit(&mut self) {
        self.close_block();
        self.code.push(Op::Exit);
        self.depth -= 1;
    }

    fn open_loop(&mut self, frame_loop: bool) {
        self.loops.push(LoopCx {
            body_depth: self.depth,
            frame_loop,
            breaks: Vec::new(),
            continues: Vec::new(),
        });
    }

    /// Point the loop's `continue`s at `next` and its `break`s at `after`.
    fn close_loop(&mut self, next: usize, after: usize) {
        if let Some(cx) = self.loops.pop() {
            for jump in cx.continues {
                self.patch_jump(jump, next);
            }
            for jump in cx.breaks {
                self.patch_jump(jump, after);
            }
        }
    }

    /// `break` / `continue`: close the blocks opened since the loop body began,
    /// then jump. Only `break` drops the loop's frame entry.
    fn loop_jump(&mut self, is_break: bool) {
        let Some(cx) = self.loops.last() else {
            return;
        };
        let (open, frame_loop) = (self.depth - cx.body_depth, cx.frame_loop);
        for _ in 0..open {
            self.code.push(Op::Exit);
        }
        if is_break && frame_loop {
            self.code.push(Op::PopLoop);
        }
        let jump = self.emit(Op::Jump(0));
        if let Some(cx) = self.loops.last_mut() {
            if is_break {
                cx.breaks.push(jump);
            } else {
                cx.continues.push(jump);
            }
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                name,
                init,
                mutable,
                ..
            } => {
                self.expr(init, Use::Move);
                let var = self.declare(name);
                self.code.push(Op::Bind {
                    var,
                    mutable: *mutable,
                });
            }
            // `(a, b) := t` (v0.32), `(a, (b, _)) := t` (v0.37).
            Stmt::LetTuple {
                mutable,
                pattern,
                init,
                span,
            } => {
                self.expr(init, Use::Move);
                self.untuple(pattern, *mutable, *span);
            }
            Stmt::Assign {
                name, value, span, ..
            } => {
                self.expr(value, Use::Move);
                self.code.push(Op::Assign {
                    var: self.var(name),
                    span: *span,
                });
            }
            Stmt::PlaceAssign {
                name,
                path,
                value,
                span,
                ..
            } => {
                let mut ops = Vec::with_capacity(path.len());
                for step in path {
                    match step {
                        Step::Index(index) => {
                            self.expr(index, Use::Move);
                            ops.push(PathOp::Index);
                        }
                        Step::Field { name, .. } => ops.push(PathOp::Field(name.clone())),
                    }
                }
                self.expr(value, Use::Move);
                self.code.push(Op::PlaceAssign {
                    var: self.var(name),
                    path: ops,
                    span: *span,
                });
            }
            Stmt::Echo { value, .. } => {
                match value {
                    // The text goes straight out (v0.79).
                    Expr::Str { parts, span, .. } => self.interpolation(parts, *span, true),
                    _ => self.expr(value, Use::Read),
                }
                self.code.push(Op::Echo { span: value.span() });
            }
            Stmt::Return { value, span } => {
                self.expr(value, Use::Move);
                self.code.push(Op::Return { span: *span });
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => {
                self.expr(cond, Use::Read);
                let jump_else = self.emit(Op::JumpIfFalse {
                    target: 0,
                    span: *span,
                });
                self.block(then_branch);
                let jump_end = self.emit(Op::Jump(0));
                let else_ip = self.code.len();
                match else_branch {
                    None => {}
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                }
                let end = self.code.len();
                self.patch_jump_if_false(jump_else, else_ip);
                self.patch_jump(jump_end, end);
            }
            Stmt::Repeat { count, body, span } => {
                self.expr(count, Use::Read);
                let setup = self.emit(Op::Repeat {
                    after: 0,
                    span: *span,
                });
                let body_ip = self.code.len();
                self.open_loop(true);
                self.block(body);
                let next = self.code.len();
                self.code.push(Op::RepeatNext {
                    body: body_ip,
                    span: *span,
                });
                let after = self.code.len();
                self.close_loop(next, after);
                self.code[setup] = Op::Repeat { after, span: *span };
            }
            // `for i in a..b` (v0.28): the bounds are evaluated once.
            Stmt::For {
                name,
                iter:
                    Expr::Range {
                        start,
                        end,
                        inclusive,
                        ..
                    },
                body,
                span,
                ..
            } => {
                self.expr(start, Use::Read);
                self.expr(end, Use::Read);
                // Completed below, once the body is compiled.
                let setup = self.emit(Op::Jump(0));
                let body_ip = self.code.len();
                self.open_loop(true);
                self.enter();
                let var = self.declare(name);
                self.code.push(Op::BindIter { span: *span });
                for stmt in &body.stmts {
                    self.stmt(stmt);
                }
                self.exit();
                let next = self.code.len();
                self.code.push(Op::ForNext { body: body_ip });
                let after = self.code.len();
                self.close_loop(next, after);
                self.code[setup] = Op::ForRange {
                    var,
                    inclusive: *inclusive,
                    after,
                    span: *span,
                };
            }
            Stmt::For {
                name,
                index,
                pattern,
                iter,
                body,
                span,
                ..
            } => {
                // `for v in &xs` iterates a copy; the checker forbids writes to
                // `xs` and moves of `v` in the body, so no one can tell it apart
                // from iterating `xs` in place, which a run that does not count
                // the copy does (v0.84, `reads`).
                match iter {
                    // `for v in &mut xs` iterates `xs` in place and lends each
                    // element; `for k, v in &mut m` (v0.51) each value.
                    Expr::Borrow { mutable: true, .. } => self.expr(iter, Use::Read),
                    Expr::Borrow { expr, .. } => self.expr(expr, Use::Read),
                    _ => self.expr(iter, Use::Move),
                }
                // Completed below, once the body is compiled.
                let setup = self.emit(Op::Jump(0));
                let body_ip = self.code.len();
                self.open_loop(true);
                self.enter();
                let index = index.as_ref().map(|(index, _)| self.declare(index));
                let var = self.declare(name);
                self.code.push(Op::BindIter { span: *span });
                let of = match iter {
                    Expr::Borrow { expr, .. } => self.types.get(&expr.span()),
                    _ => self.types.get(&iter.span()),
                };
                self.note_kind(match (of.map(Type::referent), &index) {
                    (Some(Type::Array(item) | Type::Set(item)), _) => Some(item),
                    (Some(Type::Map(key, _)), None) => Some(key),
                    (Some(Type::Map(_, value)), Some(_)) => Some(value),
                    _ => None,
                });
                // `for (a, b) in xs` (v0.37): take the element apart.
                if let Some(pattern) = pattern {
                    self.code.push(Op::Load {
                        var,
                        span: *span,
                        take: true,
                    });
                    self.untuple(pattern, false, *span);
                }
                for stmt in &body.stmts {
                    self.stmt(stmt);
                }
                self.exit();
                let next = self.code.len();
                self.code.push(Op::ForNext { body: body_ip });
                let after = self.code.len();
                self.close_loop(next, after);
                self.code[setup] = Op::For {
                    var,
                    index,
                    after,
                    span: *span,
                    lent: matches!(
                        iter,
                        Expr::Borrow { mutable: false, expr, .. } if place_parts(expr).is_some()
                    ),
                };
            }
            Stmt::Expr { expr, .. } => {
                self.expr(expr, Use::Move);
                self.code.push(Op::Pop);
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::While { cond, body, span } => {
                let top = self.code.len();
                self.expr(cond, Use::Read);
                let exit_jump = self.emit(Op::JumpIfFalse {
                    target: 0,
                    span: *span,
                });
                self.open_loop(false);
                self.block(body);
                self.code.push(Op::Jump(top));
                let after = self.code.len();
                self.close_loop(top, after);
                self.patch_jump_if_false(exit_jump, after);
            }
            Stmt::Match {
                subject,
                arms,
                else_arm,
                span,
            } => self.match_branches(subject, arms, else_arm, *span, None),
            Stmt::Break { .. } => self.loop_jump(true),
            Stmt::Continue { .. } => self.loop_jump(false),
        }
    }

    /// The subject goes into a hidden local for the whole `match`. Each arm
    /// opens its scope, tests its pattern, binding copies of the names the
    /// pattern binds as it goes, then its guard, and runs its body. A failed
    /// test or guard leaves the scope and tries the next arm.
    ///
    /// With `tail` set, the `match` is a value (v0.22): the last expression of
    /// each arm is compiled as that use and left on the stack.
    fn match_branches(
        &mut self,
        subject: &Expr,
        arms: &[MatchArm],
        else_arm: &Option<Block>,
        span: Span,
        tail: Option<Use>,
    ) {
        self.match_subject(subject);
        self.enter();
        let var = self.declare(MATCH_SLOT);
        self.code.push(Op::Bind {
            var,
            mutable: false,
        });
        let mut ends = Vec::new();
        for arm in arms {
            self.enter();
            let mut fails = Vec::new();
            self.pattern(&arm.pattern, &mut Vec::new(), span, &mut fails);
            if let Some(guard) = &arm.guard {
                self.expr(guard, Use::Read);
                fails.push(self.emit(Op::JumpIfFalse { target: 0, span }));
            }
            self.stmts_with_tail(&arm.body.stmts, tail);
            self.exit();
            ends.push(self.emit(Op::Jump(0)));
            if !fails.is_empty() {
                let leave = self.code.len();
                self.code.push(Op::Exit);
                for jump in fails {
                    self.patch_jump_if_false(jump, leave);
                }
            }
        }
        match else_arm {
            Some(block) => self.branch(block, tail),
            None => self.code.push(Op::Fail {
                span,
                message: "no `match` arm matched",
            }),
        }
        let end = self.code.len();
        for jump in ends {
            self.patch_jump(jump, end);
        }
        self.exit();
    }

    /// Take apart the tuple on top of the stack with a pattern of names,
    /// `_`, and tuples (v0.37). The elements land in order, last on top, so
    /// they are bound from the last one back.
    ///
    /// A struct or variant pattern (v0.66) pushes the fields it names, in
    /// the order written, and takes each apart the same way.
    fn untuple(&mut self, pattern: &Pattern, mutable: bool, span: Span) {
        let parts: Vec<&Pattern> = match pattern {
            Pattern::Tuple { elems, .. } => {
                self.code.push(Op::Untuple {
                    count: elems.len(),
                    span,
                });
                elems.iter().collect()
            }
            Pattern::Fields { fields, .. } => {
                self.code.push(Op::Unfields {
                    names: fields.iter().map(|b| b.field.clone()).collect(),
                    span,
                });
                fields.iter().map(|b| &b.pattern).collect()
            }
            _ => {
                self.code.push(Op::Pop);
                return;
            }
        };
        for part in parts.into_iter().rev() {
            match part {
                Pattern::Name { name, .. } => {
                    let var = self.declare(name);
                    self.code.push(Op::Bind { var, mutable });
                }
                sub => self.untuple(sub, mutable, span),
            }
        }
    }

    /// A `match` subject, read. A tuple written in place is built from
    /// copies of its parts, so `match (a, b)` leaves `a` and `b` whole
    /// (v0.37).
    fn match_subject(&mut self, subject: &Expr) {
        match subject {
            Expr::Tuple { elems, .. } => {
                for elem in elems {
                    self.match_subject(elem);
                }
                self.code.push(Op::MakeTuple(elems.len()));
            }
            _ => self.expr(subject, Use::Read),
        }
    }

    /// The part of the `match` subject at `path`, a list of field names.
    fn load_match_path(&mut self, path: &[String], span: Span) {
        self.load_match_slot(span);
        for field in path {
            self.code.push(Op::Field {
                name: field.clone(),
                span,
            });
        }
    }

    /// Test the part of the `match` subject at `path` against `pattern`,
    /// binding a copy of each name it binds as it goes. A variant is tested
    /// before its fields are read. Each failed test jumps to an address
    /// pushed onto `fails`.
    ///
    /// An or-pattern (v0.42) tries its alternatives left to right. One that
    /// fails part way may have bound some names already; the alternative that
    /// matches binds the same names again, and a failed arm leaves its scope.
    fn pattern(
        &mut self,
        pattern: &Pattern,
        path: &mut Vec<String>,
        span: Span,
        fails: &mut Vec<usize>,
    ) {
        match pattern {
            Pattern::Name {
                name,
                span: name_span,
            } => {
                self.load_match_path(path, span);
                self.note_kind(self.types.get(name_span));
                let var = self.declare(name);
                self.code.push(Op::Bind {
                    var,
                    mutable: false,
                });
            }
            Pattern::Literal(literal) => {
                self.load_match_path(path, span);
                self.note_kind(self.types.get(&literal.span()));
                self.expr(literal, Use::Read);
                self.code.push(Op::Binary {
                    op: BinOp::Eq,
                    span,
                });
                fails.push(self.emit(Op::JumpIfFalse { target: 0, span }));
            }
            Pattern::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                let end_op = if *inclusive { BinOp::LtEq } else { BinOp::Lt };
                let bounds = [(start, BinOp::GtEq), (end, end_op)];
                for (bound, op) in bounds {
                    if let Some(value) = bound.as_ref().and_then(int_pattern_value) {
                        self.load_match_path(path, span);
                        self.note_kind(Some(&Type::Int));
                        self.code.push(Op::Int(value));
                        self.code.push(Op::Binary { op, span });
                        fails.push(self.emit(Op::JumpIfFalse { target: 0, span }));
                    }
                }
            }
            Pattern::Fields {
                name,
                span: pattern_span,
                fields,
            } => {
                // A struct pattern has nothing to test itself.
                if let Some(Type::Enum(enum_name, _)) = self.types.get(pattern_span) {
                    let key = variant_key(enum_name, name);
                    self.load_match_path(path, span);
                    self.code.push(Op::IsVariant { key, span });
                    fails.push(self.emit(Op::JumpIfFalse { target: 0, span }));
                }
                for field in fields {
                    path.push(field.field.clone());
                    self.pattern(&field.pattern, path, span, fails);
                    path.pop();
                }
            }
            // A tuple (v0.37) has nothing to test itself: its elements are
            // fields `0`, `1`, ....
            Pattern::Tuple { elems, .. } => {
                for (i, elem) in elems.iter().enumerate() {
                    path.push(i.to_string());
                    self.pattern(elem, path, span, fails);
                    path.pop();
                }
            }
            Pattern::Wildcard(_) => {}
            Pattern::Or { alts, .. } => {
                let mut matched = Vec::new();
                for (i, alt) in alts.iter().enumerate() {
                    if i + 1 == alts.len() {
                        self.pattern(alt, path, span, fails);
                        break;
                    }
                    let mut next = Vec::new();
                    self.pattern(alt, path, span, &mut next);
                    matched.push(self.emit(Op::Jump(0)));
                    let here = self.code.len();
                    for jump in next {
                        self.patch_jump_if_false(jump, here);
                    }
                }
                let after = self.code.len();
                for jump in matched {
                    self.patch_jump(jump, after);
                }
            }
            Pattern::At {
                name,
                name_span,
                pattern,
                ..
            } => {
                self.load_match_path(path, span);
                self.note_kind(self.types.get(name_span));
                let var = self.declare(name);
                self.code.push(Op::Bind {
                    var,
                    mutable: false,
                });
                self.pattern(pattern, path, span, fails);
            }
        }
    }

    /// A place rooted in a variable whose index expressions cannot change
    /// anything, so reading it straight from the variable gives the same
    /// value, in the same order, as copying the variable first would.
    fn direct_read(&self, expr: &Expr) -> bool {
        let Some((root, root_span, steps)) = place_parts(expr) else {
            return false;
        };
        // `Enum.Variant` has a type, not a variable, as its root. A constant
        // (v0.36) is read in place like a variable.
        let hidden = root.starts_with('$') && !root.starts_with(CONST_PREFIX);
        if !self.types.contains_key(&root_span) || hidden {
            return false;
        }
        steps.iter().all(|step| match step {
            PlaceStep::Index(index) => no_effects(index),
            PlaceStep::Field(..) => true,
        })
    }

    fn read_place(&mut self, expr: &Expr, span: Span) {
        let Some((name, _, steps)) = place_parts(expr) else {
            return;
        };
        let mut ops = Vec::with_capacity(steps.len());
        for step in &steps {
            match step {
                PlaceStep::Index(index) => {
                    self.expr(index, Use::Move);
                    ops.push(PathOp::Index);
                }
                PlaceStep::Field(field, _) => ops.push(PathOp::Field(field.to_string())),
            }
        }
        self.code.push(Op::ReadPlace {
            var: self.var(name),
            path: ops,
            span,
        });
    }

    fn load_match_slot(&mut self, span: Span) {
        self.code.push(Op::Load {
            var: self.var(MATCH_SLOT),
            span,
            take: false,
        });
    }

    fn non_copy(&self, span: Span) -> bool {
        match self.types.get(&span) {
            Some(ty) => !ty.is_copy(),
            None => true,
        }
    }

    /// The code of `expr`, and right after it the check of its value
    /// when it enters a place with a currency (v0.75). Every expression
    /// is compiled through here, so no value reaches such a place
    /// unchecked.
    /// A string with interpolations; `output` when its text goes
    /// straight to `echo` or `print` (v0.79).
    fn interpolation(&mut self, parts: &[StrPart], span: Span, output: bool) {
        self.code.push(Op::Str(String::new()));
        for part in parts {
            match part {
                StrPart::Text(text) => self.code.push(Op::Str(text.clone())),
                StrPart::Expr(inner) => {
                    self.expr(inner, Use::Read);
                    self.code.push(Op::Stringify {
                        output,
                        span: inner.span(),
                    });
                }
            }
            self.code.push(Op::Concat { span });
        }
    }

    /// The op just written leaves, or binds, a value of the type `ty`.
    fn note_kind(&mut self, ty: Option<&Type>) {
        if let Some(kind) = ty.and_then(|ty| Kind::of(ty, &self.checks.tags)) {
            self.kinds.push((self.code.len() as u32 - 1, kind));
        }
    }

    fn expr(&mut self, expr: &Expr, mode: Use) {
        self.expr_code(expr, mode);
        let span = expr.span();
        self.note_kind(self.types.get(&span));
        if let Some(check) = self.checks.all.get(&span) {
            self.checks.emitted.borrow_mut().insert(span);
            self.code.push(Op::CheckCurrency {
                check: Rc::new(check.clone()),
                span,
            });
        }
    }

    /// An operand of an operator or an argument of a built-in: its code,
    /// and when the type checker typed it `money[X]`, or `[money[X]]`,
    /// one more look at the amount itself (v0.75). Soundness does not
    /// rest on it: it turns a mistake of the type checker, should there
    /// ever be one, into a stop, not into an amount in the wrong
    /// currency.
    ///
    /// An array is looked through only with `whole`, for an operation
    /// that reads every element anyway (`sum`, `sort`, `==`), so the look
    /// costs no more than the operation; `len` and `push` stay as fast as
    /// they were.
    fn operand(&mut self, expr: &Expr, mode: Use, whole: bool) {
        self.expr(expr, mode);
        let (code, each) = match self.types.get(&expr.span()).map(Type::referent) {
            Some(Type::Money(Some(code))) => (*code, false),
            Some(Type::Array(elem)) if whole => match elem.as_ref() {
                Type::Money(Some(code)) => (*code, true),
                _ => return,
            },
            _ => return,
        };
        self.code.push(Op::AssertCurrency {
            code,
            each,
            span: expr.span(),
        });
    }

    fn expr_code(&mut self, expr: &Expr, mode: Use) {
        match expr {
            Expr::Error { span } => self.code.push(Op::Fail {
                span: *span,
                message: "evaluated an invalid expression",
            }),
            Expr::Int { value, .. } => self.code.push(Op::Int(*value)),
            Expr::Float { value, .. } => self.code.push(Op::Float(*value)),
            Expr::Decimal { value, .. } => self.code.push(Op::Decimal(*value)),
            // A `range` value (v0.58).
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                self.expr(start, Use::Read);
                self.expr(end, Use::Read);
                self.code.push(Op::MakeRange {
                    inclusive: *inclusive,
                });
            }
            // A constant (v0.36): a copy of the value computed at start.
            Expr::ConstRef { slot, span } => self.code.push(Op::Load {
                var: self.var(slot),
                span: *span,
                take: false,
            }),
            Expr::FuncRef { name, span } => self.code.push(Op::FuncRef {
                name: name.clone(),
                span: *span,
            }),
            // Captures are copied or moved in, in order, when the closure is
            // made. The body is its own function, whose parameters are the
            // captures and then the declared parameters. A capture the body
            // changes (v0.62) is lent instead, as `&mut capture` would be:
            // the closure holds the loan, so every call reads and writes the
            // local itself. The move checker keeps the closure inside the one
            // call it is passed to, so the loan cannot outlive the local.
            Expr::Lambda {
                params,
                body,
                captures,
                span,
                ..
            } => {
                for capture in captures {
                    if capture.changed {
                        self.code.push(Op::Borrow {
                            var: self.var(&capture.name),
                            path: Vec::new(),
                            span: *span,
                        });
                        continue;
                    }
                    self.code.push(Op::Load {
                        var: self.var(&capture.name),
                        span: *span,
                        take: !capture.ty.is_copy() && !capture.copied,
                    });
                }
                let lambda = self.lambda(params, body, captures, *span);
                self.code.push(Op::MakeClosure {
                    lambda,
                    count: captures.len(),
                });
            }
            Expr::Apply { callee, args, span } => {
                self.expr(callee, Use::Read);
                for arg in args {
                    self.expr(arg, Use::Move);
                }
                self.code.push(Op::CallValue {
                    argc: args.len(),
                    span: *span,
                });
            }
            Expr::Bool { value, .. } => self.code.push(Op::Bool(*value)),
            Expr::Str { parts, span, .. } => self.interpolation(parts, *span, false),
            Expr::Name { name, span } => {
                let take = matches!(mode, Use::Move) && self.non_copy(*span);
                self.code.push(Op::Load {
                    var: self.var(name),
                    span: *span,
                    take,
                });
            }
            Expr::Clone { expr, .. } => self.expr(expr, Use::Read),
            // The callee only reads its `&T` parameter, so the temporary
            // itself can stand in for the loan.
            Expr::TempRef { expr, .. } => self.expr(expr, Use::Move),
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key, Use::Move);
                    self.expr(value, Use::Move);
                }
                self.code.push(Op::MakeMap(entries.len()));
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                span,
            } => {
                self.expr(cond, Use::Read);
                let jump_else = self.emit(Op::JumpIfFalse {
                    target: 0,
                    span: *span,
                });
                self.branch(then_branch, Some(mode));
                let jump_end = self.emit(Op::Jump(0));
                let else_ip = self.code.len();
                match else_branch {
                    Some(block) => self.branch(block, Some(mode)),
                    None => self.code.push(Op::Fail {
                        span: *span,
                        message: "`if` used as a value had no `else`",
                    }),
                }
                let end = self.code.len();
                self.patch_jump_if_false(jump_else, else_ip);
                self.patch_jump(jump_end, end);
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                span,
            } => self.match_branches(subject, arms, else_arm, *span, Some(mode)),
            Expr::Try { expr, span } => {
                self.expr(expr, mode);
                self.code.push(Op::Try {
                    in_main: self.in_main,
                    span: *span,
                });
            }
            Expr::Borrow { expr, span, .. } => match place_parts(expr) {
                Some((name, _, steps)) => {
                    let mut ops = Vec::with_capacity(steps.len());
                    for step in &steps {
                        match step {
                            PlaceStep::Index(index) => {
                                self.expr(index, Use::Move);
                                ops.push(PathOp::Index);
                            }
                            PlaceStep::Field(field, _) => {
                                ops.push(PathOp::Field(field.to_string()))
                            }
                        }
                    }
                    self.code.push(Op::Borrow {
                        var: self.var(name),
                        path: ops,
                        span: *span,
                    });
                }
                None => self.code.push(Op::Fail {
                    span: *span,
                    message: "borrowed something that is not a place",
                }),
            },
            Expr::Unary { op, expr, span } => {
                self.operand(expr, Use::Read, false);
                match op {
                    UnaryOp::Neg => self.code.push(Op::Neg { span: *span }),
                    UnaryOp::Not => self.code.push(Op::Not { span: *span }),
                }
            }
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => match op {
                BinOp::And => {
                    self.expr(left, Use::Read);
                    self.code.push(Op::Dup);
                    let jump = self.emit(Op::JumpIfFalse {
                        target: 0,
                        span: *span,
                    });
                    self.code.push(Op::Pop);
                    self.expr(right, Use::Read);
                    let end = self.code.len();
                    self.patch_jump_if_false(jump, end);
                }
                BinOp::Or => {
                    self.expr(left, Use::Read);
                    self.code.push(Op::Dup);
                    let jump = self.emit(Op::JumpIfTrue {
                        target: 0,
                        span: *span,
                    });
                    self.code.push(Op::Pop);
                    self.expr(right, Use::Read);
                    let end = self.code.len();
                    self.patch_jump_if_true(jump, end);
                }
                // `*` and `/` of two decimals stop rather than round
                // (v0.71); the fix names the operands as written.
                BinOp::Mul | BinOp::Div
                    if matches!(self.types.get(&left.span()), Some(Type::Decimal)) =>
                {
                    self.expr(left, Use::Read);
                    self.expr(right, Use::Read);
                    let operands = (
                        crate::pretty::expr_text(left),
                        crate::pretty::expr_text(right),
                    );
                    self.code.push(Op::DecimalArith {
                        op: *op,
                        span: *span,
                        operands: std::rc::Rc::new(operands),
                    });
                }
                other => {
                    // `==` and `!=` read every element of an array.
                    let whole = matches!(other, BinOp::Eq | BinOp::NotEq);
                    self.operand(left, Use::Read, whole);
                    self.operand(right, Use::Read, whole);
                    self.code.push(Op::Binary {
                        op: *other,
                        span: *span,
                    });
                }
            },
            Expr::Call { callee, args, span }
                if builtin_target(callee, self.user_fns).is_some() =>
            {
                let Some(which) = builtin_target(callee, self.user_fns) else {
                    return;
                };
                if matches!(which, Builtin::Assert | Builtin::AssertEq) {
                    self.assert(which, args, *span);
                    return;
                }
                // Typed JSON (v0.77) runs by the codec the type checker
                // made for this call. A call without one does not run.
                if which.is_json() {
                    let Some(codec) = self.checks.json.get(span) else {
                        self.code.push(Op::Fail {
                            span: *span,
                            message: "a JSON call has no type to read or write",
                        });
                        return;
                    };
                    let codec = Rc::new(codec.clone());
                    if which != Builtin::FromJson {
                        for arg in args {
                            self.operand(arg, Use::Read, true);
                        }
                        self.code.push(Op::Json {
                            which,
                            codec,
                            span: *span,
                        });
                        return;
                    }
                    // `from_json(text, default...)`: the text is read
                    // first, and each default value, a constant
                    // expression, is computed only when the document
                    // leaves its field out, as for a struct literal.
                    if args.len() != 1 + codec.defaults {
                        self.code.push(Op::Fail {
                            span: *span,
                            message: "a JSON call lost its default values",
                        });
                        return;
                    }
                    self.operand(&args[0], Use::Read, true);
                    self.code.push(Op::JsonParse {
                        codec: Rc::clone(&codec),
                        span: *span,
                    });
                    for (index, default) in args[1..].iter().enumerate() {
                        let needs = self.emit(Op::JsonNeeds { index, target: 0 });
                        self.operand(default, Use::Read, true);
                        self.code.push(Op::JsonDefault { index });
                        let end = self.code.len();
                        if let Op::JsonNeeds { target, .. } = &mut self.code[needs] {
                            *target = end;
                        }
                    }
                    self.code.push(Op::Json {
                        which,
                        codec,
                        span: *span,
                    });
                    return;
                }
                // A statement for a database (v0.86). Its name and its SQL
                // are literals and part of the op; only the values are read.
                if which.is_sql() {
                    let call = self.statement(which, args, span);
                    let Some(call) = call else {
                        self.code.push(Op::Fail {
                            span: *span,
                            message: "a statement for a database was not checked",
                        });
                        return;
                    };
                    for arg in &args[2..] {
                        self.operand(arg, Use::Read, true);
                    }
                    self.code.push(Op::Database {
                        call: Rc::new(call),
                        span: *span,
                    });
                    return;
                }
                // A step a person has to approve (v0.87): the text, and each
                // value that it names or that follows it, written by
                // `to_json`. A value is a name or a field of one, which gives
                // the same value every time it is read.
                if which == Builtin::RequireApproval {
                    self.approval(args, *span);
                    return;
                }
                // `push` moves its value in; `pop` and `push` get a `&mut` loan.
                let mode = if which.reads_only() {
                    Use::Read
                } else {
                    Use::Move
                };
                let whole = matches!(
                    which,
                    Builtin::Sum | Builtin::Sort | Builtin::Contains | Builtin::Allocate
                );
                for arg in args {
                    match arg {
                        // `print("{x}")` writes the text out (v0.79).
                        Expr::Str { parts, span, .. } if which == Builtin::Print => {
                            self.interpolation(parts, *span, true)
                        }
                        _ => self.operand(arg, mode, whole),
                    }
                }
                // `sum(xs)` (v0.74) of no `int`s or `decimal`s is zero, which
                // only the type can say once the array is empty, so the
                // zero is passed here. Money has no zero without a
                // currency: in its place goes the argument as written,
                // for the message when the array is empty.
                let mut argc = args.len();
                if which == Builtin::Sum && argc == 1 {
                    let elem = match self.types.get(&args[0].span()).map(Type::referent) {
                        Some(Type::Array(elem)) => Some(elem.as_ref().clone()),
                        _ => None,
                    };
                    self.code.push(match elem {
                        Some(Type::Int) => Op::Int(0),
                        Some(Type::Decimal) => Op::Decimal(crate::decimal::Dec::from_int(0)),
                        _ => {
                            let written = match &args[0] {
                                Expr::Borrow { expr, .. } => expr,
                                other => other,
                            };
                            Op::Str(crate::pretty::expr_text(written))
                        }
                    });
                    argc = 2;
                }
                // v0.76: `mask(s, keep)` gets `s` as written, for the fix
                // of a value too short for `keep`, which names it.
                if which == Builtin::Mask && argc == 2 {
                    let written = match &args[0] {
                        Expr::Borrow { expr, .. } => expr,
                        other => other,
                    };
                    self.code.push(Op::Str(crate::pretty::expr_text(written)));
                    argc = 3;
                }
                self.code.push(Op::Builtin {
                    which,
                    argc,
                    span: *span,
                });
            }
            Expr::Call { callee, args, span } => {
                let Expr::Name { name, .. } = callee.as_ref() else {
                    self.code.push(Op::Fail {
                        span: *span,
                        message: "call target was not a name",
                    });
                    return;
                };
                for arg in args {
                    self.expr(arg, Use::Move);
                }
                match name.strip_prefix(DYN_CALL) {
                    // A method of a `dyn` value (v0.56).
                    Some(method) => self.code.push(Op::CallDyn {
                        method: method.to_string(),
                        argc: args.len(),
                        span: *span,
                    }),
                    None => self.code.push(Op::Call {
                        name: name.clone(),
                        argc: args.len(),
                        span: *span,
                    }),
                }
                // A call whose result is read (not passed on as a borrow) gets a
                // copy of what a returned loan points at. For any other result
                // `Deref` does nothing.
                if !self.types.get(span).is_some_and(Type::is_ref) {
                    self.code.push(Op::Deref { span: *span });
                }
            }
            // `xs[i]` and `p.f` on a named value copy just that part (v0.33).
            // `r.start` (v0.58): the range is copied whole, then read.
            Expr::Field {
                recv, field, span, ..
            } if self
                .types
                .get(&recv.span())
                .is_some_and(|ty| *ty.referent() == Type::Range) =>
            {
                self.expr(recv, Use::Read);
                self.code.push(Op::Field {
                    name: field.clone(),
                    span: *span,
                });
            }
            Expr::Index { span, .. } | Expr::Field { span, .. } if self.direct_read(expr) => {
                self.read_place(expr, *span);
            }
            Expr::Index { recv, index, span } => {
                let recv_mode = if is_place(recv) { Use::Read } else { Use::Move };
                self.expr(recv, recv_mode);
                self.expr(index, Use::Move);
                self.code.push(Op::Index { span: *span });
            }
            // `Enum.Variant`: the type checker gives a type name no type of its own.
            Expr::Field {
                recv, field, span, ..
            } if matches!(recv.as_ref(), Expr::Name { .. })
                && !self.types.contains_key(&recv.span()) =>
            {
                if let Expr::Name { name, .. } = recv.as_ref() {
                    self.code.push(Op::MakeStruct {
                        name: variant_key(name, field),
                        fields: Vec::new(),
                        base: false,
                        span: *span,
                    });
                }
            }
            Expr::Field {
                recv, field, span, ..
            } => {
                let recv_mode = if is_place(recv) { Use::Read } else { Use::Move };
                self.expr(recv, recv_mode);
                self.code.push(Op::Field {
                    name: field.clone(),
                    span: *span,
                });
            }
            Expr::Array { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Use::Move);
                }
                self.code.push(Op::MakeArray(elems.len()));
            }
            Expr::Tuple { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Use::Move);
                }
                self.code.push(Op::MakeTuple(elems.len()));
            }
            Expr::SetLit { elems, .. } => {
                for elem in elems {
                    self.expr(elem, Use::Move);
                }
                self.code.push(Op::MakeSet(elems.len()));
            }
            Expr::Struct {
                enum_name,
                name,
                fields,
                base,
                span,
                ..
            } => {
                for field in fields {
                    self.expr(&field.value, Use::Move);
                }
                // `..base` (v0.41), after the written fields.
                if let Some(base) = base {
                    self.expr(base, Use::Move);
                }
                let name = match enum_name {
                    Some((enum_name, _)) => variant_key(enum_name, name),
                    None => name.clone(),
                };
                self.code.push(Op::MakeStruct {
                    name,
                    fields: fields.iter().map(|f| f.name.clone()).collect(),
                    base: base.is_some(),
                    span: *span,
                });
            }
        }
    }

    /// Compile a closure body as a function of its own and return its number.
    fn lambda(
        &mut self,
        params: &[ClosureParam],
        body: &Block,
        captures: &[Capture],
        span: Span,
    ) -> usize {
        let mut inner = Compiler::new(self.types, self.checks, self.user_fns, false, self.lambdas);
        let names: Vec<String> = captures
            .iter()
            .map(|c| c.name.clone())
            .chain(params.iter().map(|p| p.name.clone()))
            .collect();
        let params = inner.params(&names);
        inner.branch(body, Some(Use::Move));
        inner.code.push(Op::Return { span });
        let compiled = CompiledFn {
            name: "<fn>".to_string(),
            params,
            code: inner.code,
            kinds: inner.kinds,
            ensures: None,
            ..CompiledFn::default()
        };
        let mut lambdas = self.lambdas.borrow_mut();
        lambdas.push(compiled);
        lambdas.len() - 1
    }

    /// The statement of a call of a database (v0.86): `None` for one the type
    /// checker did not let through.
    fn statement(&self, which: Builtin, args: &[Expr], span: &Span) -> Option<super::db::Call> {
        use crate::db::rows::Kind;
        let literal = |arg: &Expr| match arg {
            Expr::Str { parts, .. } => literal_text(parts),
            _ => None,
        };
        let kinds = args
            .get(2..)?
            .iter()
            .map(|arg| Kind::of(self.types.get(&arg.span())?));
        let codec = self.checks.json.get(span).cloned().map(Rc::new);
        if codec.is_none() != (which == Builtin::DbExecute) {
            return None;
        }
        Some(super::db::Call {
            which,
            database: literal(&args[0])?,
            sql: literal(&args[1])?,
            kinds: kinds.collect::<Option<_>>()?,
            codec,
        })
    }

    /// `require_approval(text, values...)` (v0.87).
    fn approval(&mut self, args: &[Expr], span: Span) {
        let Some(asked) = crate::ast::approval_values(args) else {
            self.code.push(Op::Fail {
                span,
                message: "a request for an approval was not checked",
            });
            return;
        };
        self.expr(&args[0], Use::Read);
        let mut names = Vec::with_capacity(asked.len());
        for (name, value) in asked {
            let Some(codec) = self.checks.json.get(&value.span()) else {
                self.code.push(Op::Fail {
                    span,
                    message: "a value of a request for an approval has no type to write",
                });
                return;
            };
            self.operand(value, Use::Read, true);
            self.code.push(Op::Json {
                which: Builtin::ToJson,
                codec: Rc::new(codec.clone()),
                span: value.span(),
            });
            names.push(name);
        }
        self.code.push(Op::Approval {
            names: Rc::new(names),
            span,
        });
    }

    /// `assert` / `assert_eq` (v0.24). The arguments are read, never moved,
    /// and the op carries their source text for the failure message.
    fn assert(&mut self, which: Builtin, args: &[Expr], span: Span) {
        for arg in args {
            self.operand(arg, Use::Read, which == Builtin::AssertEq);
        }
        let (eq, text) = match args {
            [left, right] if which == Builtin::AssertEq => (
                true,
                format!(
                    "{} == {}",
                    crate::pretty::operand_text(left),
                    crate::pretty::operand_text(right)
                ),
            ),
            [cond] => (false, crate::pretty::expr_text(cond)),
            _ => {
                self.code.push(Op::Fail {
                    span,
                    message: "assert with the wrong number of arguments",
                });
                return;
            }
        };
        self.code.push(Op::Assert { eq, text, span });
    }

    fn emit(&mut self, op: Op) -> usize {
        let index = self.code.len();
        self.code.push(op);
        index
    }

    fn patch_jump(&mut self, index: usize, target: usize) {
        if let Op::Jump(slot) = &mut self.code[index] {
            *slot = target;
        }
    }

    fn patch_jump_if_false(&mut self, index: usize, target: usize) {
        if let Op::JumpIfFalse { target: slot, .. } = &mut self.code[index] {
            *slot = target;
        }
    }

    fn patch_jump_if_true(&mut self, index: usize, target: usize) {
        if let Op::JumpIfTrue { target: slot, .. } = &mut self.code[index] {
            *slot = target;
        }
    }
}

/// An expression that reads only: no call can run inside it, so evaluating
/// it cannot change a variable.
fn no_effects(expr: &Expr) -> bool {
    match expr {
        Expr::Int { .. } | Expr::Bool { .. } | Expr::Name { .. } | Expr::ConstRef { .. } => true,
        Expr::Unary { expr, .. } => no_effects(expr),
        Expr::Binary { left, right, .. } => no_effects(left) && no_effects(right),
        Expr::Index { recv, index, .. } => no_effects(recv) && no_effects(index),
        Expr::Field { recv, .. } => no_effects(recv),
        _ => false,
    }
}
