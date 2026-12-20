//! Top-level constants (v0.36): `const NAME := expr`.
//!
//! An initializer is a constant expression: literals, other constants,
//! unary and binary operators, string interpolation, and arrays, tuples,
//! maps, sets (v0.38), struct literals, and enum variants built from those,
//! plus reading an element or field of them. Anything else, a call, a
//! function, a closure, `if`, `match`, `?`, or a name that is not a
//! constant, is `SFR-E0062`, and so is a cycle between constants.
//! Constants are checked in dependency order, so declaration order does not
//! matter. A use of a constant is rewritten into [`Expr::ConstRef`], a fresh
//! copy of its value; the interpreter evaluates every constant once before
//! the program runs.
//!
//! A struct field's default value (v0.41) follows the same rule, checked by
//! the same function, [`Checker::const_expr_problem`], and reported as
//! `SFR-E0041`. A struct literal in a constant that leaves out fields gets
//! their defaults, so a constant depends on the constants those name.

use std::collections::{HashMap, HashSet};

use super::Checker;
use crate::ast::*;
use crate::diagnostics::ErrorId;
use crate::span::Span;

impl Checker {
    /// Check every constant, after types and functions are registered.
    pub(super) fn register_constants(&mut self, program: &Program) {
        let mut decls: Vec<&ConstDecl> = Vec::new();
        for item in &program.items {
            let Item::Const(decl) = item else {
                continue;
            };
            if self.const_name_taken(decl, &decls) {
                continue;
            }
            decls.push(decl);
        }
        let names: HashSet<&str> = decls.iter().map(|d| d.name.as_str()).collect();
        let mut valid: HashMap<&str, &ConstDecl> = HashMap::new();
        for decl in &decls {
            match self.const_expr_problem(&decl.init, &names) {
                Some((span, why)) => {
                    self.not_constant(span, &decl.name, &why);
                    self.consts.insert(decl.name.clone(), Type::Error);
                }
                None => {
                    valid.insert(&decl.name, decl);
                }
            }
        }
        // Depth-first in declaration order; a constant met again while it is
        // still being visited closes a cycle.
        let mut order: Vec<&ConstDecl> = Vec::new();
        let mut state: HashMap<&str, bool> = HashMap::new();
        for decl in &decls {
            if valid.contains_key(decl.name.as_str()) {
                self.visit_const(decl, &valid, &mut state, &mut order);
            }
        }
        for decl in order {
            if self.consts.contains_key(&decl.name) {
                continue;
            }
            // A bound method or a variant's function is no constant (v0.65).
            self.const_init = Some(decl.name.clone());
            let ty = match &decl.ty {
                Some(written) => {
                    if written.contains_ref() {
                        self.ref_outside_param(decl.name_span, written, "in a constant's type");
                    }
                    let ty = self.resolve_type(written, decl.name_span);
                    let _ = self.check_expr(&decl.init, Some(&ty));
                    ty
                }
                None => self.check_expr(&decl.init, None),
            };
            self.const_init = None;
            if ty == Type::Decimal {
                // What a divisor may name (v0.71).
                self.note_const_decimal(decl);
            }
            self.consts.insert(decl.name.clone(), ty);
        }
    }

    fn visit_const<'a>(
        &mut self,
        decl: &'a ConstDecl,
        valid: &HashMap<&'a str, &'a ConstDecl>,
        state: &mut HashMap<&'a str, bool>,
        order: &mut Vec<&'a ConstDecl>,
    ) {
        match state.get(decl.name.as_str()) {
            Some(true) => return,
            Some(false) => {
                self.emit(
                    ErrorId::NotConstant,
                    decl.name_span,
                    format!("constant `{}` depends on itself", decl.name),
                    Some("A constant cannot use itself, directly, through other constants, or through the default field values a struct literal leaves out (v0.41). Give one of them a value that does not refer back.".into()),
                    None,
                    None,
                );
                self.consts.insert(decl.name.clone(), Type::Error);
                state.insert(&decl.name, true);
                return;
            }
            None => {}
        }
        state.insert(&decl.name, false);
        let mut deps = Vec::new();
        self.const_names(&decl.init, valid, false, &mut deps);
        for dep in deps {
            if let Some(next) = valid.get(dep.as_str()) {
                self.visit_const(next, valid, state, order);
            }
        }
        state.insert(&decl.name, true);
        order.push(decl);
    }

    /// A constant's name must be new: not a function, type, trait, or
    /// another constant (`SFR-E0007`).
    fn const_name_taken(&mut self, decl: &ConstDecl, earlier: &[&ConstDecl]) -> bool {
        let name = &decl.name;
        if super::generics::is_secret_builtin_name(name) {
            self.secret_name_taken(name, decl.name_span);
            return true;
        }
        if self.reserved_json_name(name, decl.name_span, "a constant") {
            return true;
        }
        let what = if earlier.iter().any(|d| d.name == *name) {
            format!("constant `{name}` is already defined")
        } else if self.functions.contains_key(name) {
            format!("`{name}` is already defined as a function")
        } else if self.structs.contains_key(name)
            || self.enums.contains_key(name)
            || self.traits.contains_key(name)
            || super::generics::is_builtin_type_name(name)
        {
            format!("`{name}` is already defined as a type or trait")
        } else {
            return false;
        };
        self.emit(
            ErrorId::DuplicateDef,
            decl.name_span,
            what,
            Some("Constants, functions, structs, enums, and traits share one namespace. Rename one of them.".into()),
            None,
            None,
        );
        true
    }

    /// Where `expr` stops being a constant expression, and why: the rule for
    /// a constant's value and for a field's default value (v0.41).
    pub(super) fn const_expr_problem(
        &self,
        expr: &Expr,
        consts: &HashSet<&str>,
    ) -> Option<(Span, String)> {
        match expr {
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Error { .. } => None,
            Expr::Name { name, span } => {
                if consts.contains(name.as_str()) {
                    None
                } else if self.functions.contains_key(name) {
                    Some((*span, format!("`{name}` is a function")))
                } else {
                    Some((*span, format!("`{name}` is not a constant")))
                }
            }
            Expr::Str { parts, .. } => self.first_problem(
                parts.iter().filter_map(|p| match p {
                    StrPart::Expr(e) => Some(e),
                    StrPart::Text(_) => None,
                }),
                consts,
            ),
            Expr::Unary { expr, .. } => self.const_expr_problem(expr, consts),
            Expr::Binary { left, right, .. } => self.first_problem([&**left, &**right], consts),
            // `1..=7` (v0.58); `step(...)` is a call.
            Expr::Range { start, end, .. } => self.first_problem([&**start, &**end], consts),
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                self.first_problem(elems.iter(), consts)
            }
            Expr::MapLit { entries, .. } => {
                self.first_problem(entries.iter().flat_map(|(k, v)| [k, v]), consts)
            }
            // `..base` (v0.41) must be a constant expression too.
            Expr::Struct { fields, base, .. } => self.first_problem(
                fields.iter().map(|f| &f.value).chain(base.as_deref()),
                consts,
            ),
            // `Color.Red` names a variant; `ORIGIN.x` reads a field. A
            // method or associated function named as a value (v0.50) is a
            // function, like `inc`.
            Expr::Field {
                recv, field, span, ..
            } => match recv.as_ref() {
                Expr::Name { name, .. }
                    if !consts.contains(name.as_str())
                        && self.functions.contains_key(&method_key(name, field))
                        && self.method_path(recv, field).is_some() =>
                {
                    Some((*span, format!("`{name}.{field}` is a function")))
                }
                Expr::Name { name, .. }
                    if self.enums.contains_key(name) && !consts.contains(name.as_str()) =>
                {
                    None
                }
                _ => self.const_expr_problem(recv, consts),
            },
            Expr::Index { recv, index, .. } => self.first_problem([&**recv, &**index], consts),
            // `Point(1, 2)` means a struct literal; the type pass reports it
            // as one (`SFR-E0041`), which says how to fix it.
            Expr::Call { callee, args, .. }
                if matches!(callee.as_ref(), Expr::Name { name, .. }
                    if self.structs.contains_key(name) && !self.functions.contains_key(name)) =>
            {
                self.first_problem(args.iter(), consts)
            }
            Expr::Call { span, .. } | Expr::Apply { span, .. } => {
                Some((*span, "a call runs only when the program does".into()))
            }
            Expr::Lambda { span, .. } => Some((*span, "a closure is not a constant".into())),
            Expr::Try { span, .. } => Some((*span, "`?` needs the program running".into())),
            Expr::If { span, .. } | Expr::Match { span, .. } => Some((
                *span,
                "`if` and `match` choose while the program runs".into(),
            )),
            other => Some((other.span(), "this is not a constant expression".into())),
        }
    }

    fn first_problem<'e>(
        &self,
        exprs: impl IntoIterator<Item = &'e Expr>,
        consts: &HashSet<&str>,
    ) -> Option<(Span, String)> {
        exprs
            .into_iter()
            .find_map(|e| self.const_expr_problem(e, consts))
    }

    pub(super) fn not_constant(&mut self, span: Span, name: &str, why: &str) {
        self.emit(
            ErrorId::NotConstant,
            span,
            format!("the value of constant `{name}` must be known before the program runs: {why}"),
            Some("Build a constant from literals, other constants, operators, and array, tuple, map, set, struct, or variant literals. Compute anything else in a function.".into()),
            None,
            None,
        );
    }

    /// `X := 1` is fine, but `X = 1` for a constant `X` is not (`SFR-E0012`).
    pub(super) fn assign_to_constant(&mut self, name: &str, span: Span) -> bool {
        if self.lookup(name).is_some() || !self.consts.contains_key(name) {
            return false;
        }
        self.emit(
            ErrorId::ImmutableAssign,
            span,
            format!("cannot change `{name}`, which is a constant"),
            Some(format!(
                "Copy it into a local first: `mut value := {name}`, then change the local."
            )),
            None,
            None,
        );
        true
    }

    /// The constants `expr` names, in the order written. A struct literal
    /// that leaves out fields (v0.41) also names the constants in their
    /// defaults, which are written into it, and its `..base`. Inside a
    /// default (`in_default`), a literal names every field, so defaults are
    /// followed one level deep.
    fn const_names(
        &self,
        expr: &Expr,
        consts: &HashMap<&str, &ConstDecl>,
        in_default: bool,
        out: &mut Vec<String>,
    ) {
        match expr {
            Expr::Name { name, .. } if consts.contains_key(name.as_str()) => out.push(name.clone()),
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(e) = part {
                        self.const_names(e, consts, in_default, out);
                    }
                }
            }
            Expr::Unary { expr, .. } | Expr::Field { recv: expr, .. } => {
                self.const_names(expr, consts, in_default, out)
            }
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
                self.const_names(left, consts, in_default, out);
                self.const_names(right, consts, in_default, out);
            }
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                for e in elems {
                    self.const_names(e, consts, in_default, out);
                }
            }
            // A call's arguments too: `Point(A, 0)` is checked, then
            // reported. `Config()` gets every default (v0.41).
            Expr::Call { callee, args, .. } => {
                for e in args {
                    self.const_names(e, consts, in_default, out);
                }
                if let (Expr::Name { name, .. }, true) = (callee.as_ref(), args.is_empty()) {
                    self.default_const_names(name, &[], consts, in_default, out);
                }
            }
            Expr::MapLit { entries, .. } => {
                for (k, v) in entries {
                    self.const_names(k, consts, in_default, out);
                    self.const_names(v, consts, in_default, out);
                }
            }
            Expr::Struct {
                enum_name,
                name,
                fields,
                base,
                ..
            } => {
                for f in fields {
                    self.const_names(&f.value, consts, in_default, out);
                }
                match base {
                    Some(base) => self.const_names(base, consts, in_default, out),
                    None if enum_name.is_none() => {
                        self.default_const_names(name, fields, consts, in_default, out)
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    /// The constants named by the defaults a literal of struct `name` gets:
    /// those of the fields it does not write.
    fn default_const_names(
        &self,
        name: &str,
        written: &[FieldInit],
        consts: &HashMap<&str, &ConstDecl>,
        in_default: bool,
        out: &mut Vec<String>,
    ) {
        if in_default {
            return;
        }
        let Some(defaults) = self.defaults.get(name) else {
            return;
        };
        for (field, value) in defaults {
            if !written.iter().any(|f| f.name == *field) {
                self.const_names(value, consts, true, out);
            }
        }
    }

    /// Where a field's default value (v0.41) stops being a constant
    /// expression, by the rule for a constant's value.
    pub(super) fn default_problem(&self, expr: &Expr) -> Option<(Span, String)> {
        let consts: HashSet<&str> = self.consts.keys().map(String::as_str).collect();
        self.const_expr_problem(expr, &consts)
    }
}
