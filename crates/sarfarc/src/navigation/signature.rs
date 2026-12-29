//! Signature help (v0.57): the signature of the call the cursor is in, and
//! the parameter its argument is for.
//!
//! The call is the innermost `(` that is open at the cursor, found by
//! reading the text from its start ([`super::brackets`]), so a call opened
//! on an earlier line counts; an array opened inside it does not hide it,
//! but a block or closure body does. The name before the `(` is resolved
//! as go to definition resolves it, in the program as it is, or, when that
//! does not parse yet, in a copy closed at the cursor. It covers functions
//! (generic ones with their type parameters and bounds), methods and
//! associated functions (also of the prelude's `Option` and `Result`, and
//! through a bound or an import alias), the prelude's functions, the
//! built-ins and the map and set methods, struct and variant literals, and
//! any other callee of a function type, such as a closure in a local.
//!
//! A built-in whose parameters follow the type of its first argument
//! (`len`, `contains`, `slice`, `abs`, ...) has a signature for each form
//! (v0.63): before that argument's type is known, every form is shown and
//! the first is active; then the form of that type is active, with its
//! types (`len(xs: [int]) -> int`).
//!
//! SARFAR has no doc comments (`//` comments are not attached to
//! declarations), so a signature comes without documentation.

use serde::Serialize;

use super::brackets::{self, Open, Scan};
use super::{end_line_at, visit_program, Analysis, Node, Word, PLACEHOLDER};
use crate::ast::*;
use crate::builtins::Builtin;
use crate::lexer::{lex, TokenKind};
use crate::lines::LineIndex;
use crate::span::{Pos, Span};

/// The signature of the call at the cursor (v0.57).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SignatureHelp {
    /// The callee as declared: `area(s: &Shape) -> float`,
    /// `map[T, U](xs: &[T], f: fn(T) -> U) -> [U]`, `Point(x: int, y: int)`.
    /// For a built-in with several forms, the active one's (v0.63).
    pub label: String,
    /// Each parameter, with where its text is in `label`.
    pub parameters: Vec<ParameterLabel>,
    /// The index in `parameters` of the one the cursor's argument is for. A
    /// method called on a value, `p.dist(q)`, takes `self` from the value,
    /// so its first argument is for its second parameter. Past the end
    /// when the call has more arguments than the callee takes.
    pub active: usize,
    /// Every signature of the callee (v0.63): `label` and `parameters`
    /// alone, or for a built-in with a form for each type of its first
    /// argument (`len`, `contains`), every form.
    pub signatures: Vec<Signature>,
    /// The index in `signatures` of the one the call uses, the one `label`
    /// shows: the form its first argument's type calls for, the first one
    /// before that type is known.
    pub active_signature: usize,
}

/// One signature of a [`SignatureHelp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signature {
    /// The callee as declared: `area(s: &Shape) -> float`,
    /// `map[T, U](xs: &[T], f: fn(T) -> U) -> [U]`, `Point(x: int, y: int)`.
    pub label: String,
    /// Each parameter, with where its text is in `label`.
    pub parameters: Vec<ParameterLabel>,
    /// The author's text about the callee (v0.94), a quote in Markdown
    /// ([`crate::docs::Doc::quoted`]). Left out of the JSON without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A parameter of a [`SignatureHelp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParameterLabel {
    /// `s: &Shape`, or for a callee known only by its type, `&Shape`.
    pub text: String,
    /// Byte offsets of `text` in the label, `start..end`.
    pub start: usize,
    pub end: usize,
}

/// The signature of the call that `line`, `column` (1-based, scalars) is
/// in, and the active parameter. `None` outside a call's parentheses, in a
/// block inside them, or when the callee cannot be found.
pub fn signature_help_at(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
) -> Option<SignatureHelp> {
    signature_help_at_open(path, source, line, column, &[])
}

/// [`signature_help_at`] with the files the editor has open (v0.47), as
/// for [`super::definition_at_open`].
pub fn signature_help_at_open(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<SignatureHelp> {
    crate::on_compiler_stack(|| help_here(path, source, line, column, open))
}

fn help_here(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<SignatureHelp> {
    let text = LineIndex::new(source).line(line)?;
    let cursor = (column.checked_sub(1)? as usize).min(text.chars().count());
    let scanned = brackets::scan(source, line, cursor);
    // The innermost `(`, past arrays but not past a block.
    let index = scanned
        .open
        .iter()
        .rposition(|o| o.close != ']')
        .filter(|&i| scanned.open[i].close == ')')?;
    let call = &scanned.open[index];
    let (word, after_dot) = callee_before(source, call.at)?;
    let cx = analysis(path, source, line, cursor, &scanned, index, open)?;
    let callee = Callee::find(&cx, &word, after_dot)?;
    let mut help = callee.help(&scanned, call);
    let doc = cx.resolve(&word).and_then(|decl| cx.map.docs().of(decl));
    if let (Some(doc), [signature]) = (doc, help.signatures.as_mut_slice()) {
        signature.note = Some(doc.quoted());
    }
    Some(help)
}

/// The name just before the `(` at `paren`, and whether a `.` comes before
/// it (`p.dist(`, `Point.origin(`, `shapes.area(`). Not a keyword, so not
/// `echo(`, `if (`, or a closure's `fn(`.
fn callee_before(source: &str, paren: Pos) -> Option<(Word, bool)> {
    let text = LineIndex::new(source).line(paren.line)?;
    let chars: Vec<char> = text.chars().collect();
    let mut end = (paren.column as usize).checked_sub(1)?.min(chars.len());
    while end > 0 && matches!(chars[end - 1], ' ' | '\t') {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && super::is_ident(chars[start - 1]) {
        start -= 1;
    }
    let name: String = chars[start..end].iter().collect();
    let is_name = matches!(
        lex("<name>", &name).tokens.first().map(|t| &t.kind),
        Some(TokenKind::Ident(ident)) if *ident == name
    );
    if !is_name {
        return None;
    }
    let after_dot = start > 0 && chars[start - 1] == '.';
    Some((
        Word {
            text: name,
            start: Pos::new(paren.line, start as u32 + 1),
        },
        after_dot,
    ))
}

/// The program, as it is or repaired: with the cursor's line ended at the
/// cursor and the open brackets closed (a string left open is closed
/// first), then the same with a placeholder argument (`f(1, ` needs one),
/// then with the call's arguments left out. Everything before the cursor
/// keeps its position.
fn analysis(
    path: &str,
    source: &str,
    line: u32,
    cursor: usize,
    scanned: &Scan,
    index: usize,
    open: &[(String, String)],
) -> Option<Analysis> {
    if let Some(cx) = Analysis::open(path, source, open) {
        return Some(cx);
    }
    let close = scanned.closers(line).unwrap_or_default();
    let quote = if scanned.in_string { "\"" } else { "" };
    let mut tries = vec![end_line_at(
        source,
        line,
        cursor,
        &format!("{quote}{close}"),
    )];
    if !scanned.in_string {
        tries.push(end_line_at(
            source,
            line,
            cursor,
            &format!("{PLACEHOLDER}{close}"),
        ));
    }
    // Without the arguments: from just after the `(` to the end of the
    // cursor's line, the call is `name()`.
    let call = &scanned.open[index];
    let outer = &scanned.open[..=index];
    let from = outer
        .iter()
        .rposition(|o| o.close == '}' && o.at.line < call.at.line)
        .map_or(0, |i| i + 1);
    let close: String = outer[from..].iter().rev().map(|o| o.close).collect();
    tries.push(splice(source, call.at, line, &close));
    tries
        .iter()
        .find_map(|text| Analysis::open(path, text, open))
}

/// `source` up to and including the `(` at `paren`, then `text`, then what
/// follows the end of line `line`.
fn splice(source: &str, paren: Pos, line: u32, text: &str) -> String {
    let lines = LineIndex::new(source);
    let Some(at) = lines.offset(Pos::new(paren.line, paren.column + 1)) else {
        return source.to_string();
    };
    let Some(line_start) = lines.offset(Pos::new(line, 1)) else {
        return source.to_string();
    };
    let end = source[line_start..]
        .find(['\n', '\r'])
        .map_or(source.len(), |n| line_start + n);
    format!("{}{text}{}", &source[..at], &source[end.max(at)..])
}

/// What a call calls.
enum Callee {
    /// A function, method, or associated function. `self_from_value`: a
    /// method called on a value, whose first argument is its second
    /// parameter.
    Function {
        head: String,
        params: Vec<String>,
        tail: String,
        self_from_value: bool,
    },
    /// A struct or variant literal, whose arguments are named fields.
    Literal {
        head: String,
        fields: Vec<(String, Type)>,
    },
    /// A built-in with a form for each type of its first argument
    /// (v0.63): each form's parameters and result, and the one in use.
    Forms {
        head: String,
        forms: Vec<(Vec<String>, String)>,
        active: usize,
    },
}

impl Callee {
    fn find(cx: &Analysis, word: &Word, after_dot: bool) -> Option<Callee> {
        let receiver = after_dot.then(|| receiver_at(cx, word.start)).flatten();
        // `p.dist(`: `self` comes from the value, unless `p` names a type.
        let on_value = receiver.is_some_and(|recv| cx.type_named(recv).is_none());
        if let Some(decl) = cx.resolve(word) {
            // A local, a parameter, or a field: by its function type.
            let found = declaration(cx, decl, on_value).or_else(|| by_type(cx, word));
            // A function imported under another name (`total as tally`,
            // v0.60) is shown with the name the call writes.
            return found.map(|callee| match callee {
                Callee::Function {
                    head,
                    params,
                    tail,
                    self_from_value,
                } if !after_dot => {
                    let generics = head.find('[').map_or("", |i| &head[i..]);
                    Callee::Function {
                        head: format!("{}{generics}", word.text),
                        params,
                        tail,
                        self_from_value,
                    }
                }
                other => other,
            });
        }
        if let Some(recv) = receiver.filter(|_| on_value) {
            if let Some(ty) = cx.types.get(&recv.span()) {
                if let Some(found) = collection_method(ty.referent(), &word.text) {
                    return Some(found);
                }
                // A built-in written as a method (v0.72), `xs.push(`: the
                // built-in's own parameters, the first of which is the
                // value before the dot.
                if let Some(found) = builtin_method(ty.referent(), &word.text) {
                    return Some(found);
                }
            }
        }
        if !after_dot {
            if let Some(builtin) = Builtin::from_name(&word.text) {
                if !builtin.is_map() && !builtin.is_set() {
                    return Some(builtin_callee(cx, builtin, word.start));
                }
            }
        }
        by_type(cx, word)
    }

    fn help(&self, scanned: &Scan, call: &Open) -> SignatureHelp {
        let one = |head: &str, params: Vec<String>, tail: &str, active: usize| {
            help_of(vec![signature(head, params, tail)], 0, active)
        };
        match self {
            Callee::Function {
                head,
                params,
                tail,
                self_from_value,
            } => one(
                head,
                params.clone(),
                tail,
                call.commas + usize::from(*self_from_value),
            ),
            Callee::Literal { head, fields } => {
                // `Point(y: 1, x` is on `x`: fields are named, in any order.
                let arg = scanned.arg_text(call);
                let named: String = arg
                    .trim_start()
                    .chars()
                    .take_while(|c| super::is_ident(*c))
                    .collect();
                let active = fields
                    .iter()
                    .position(|(name, _)| *name == named)
                    .unwrap_or(call.commas);
                let params = fields
                    .iter()
                    .map(|(name, ty)| format!("{name}: {ty}"))
                    .collect();
                one(head, params, "", active)
            }
            Callee::Forms {
                head,
                forms,
                active,
            } => {
                // Past the last parameter of the form in use, the next
                // form is the one being written when it starts with the
                // same parameter: `round_to(d, places, ` is the form with
                // a `Rounding` (v0.70).
                let mut active = *active;
                while call.commas >= forms[active].0.len()
                    && forms
                        .get(active + 1)
                        .is_some_and(|next| next.0.first() == forms[active].0.first())
                {
                    active += 1;
                }
                help_of(
                    forms
                        .iter()
                        .map(|(params, tail)| signature(head, params.clone(), tail))
                        .collect(),
                    active,
                    call.commas,
                )
            }
        }
    }
}

/// The help for `signatures`, of which the one at `active_signature` is
/// in use, with the parameter `active`.
fn help_of(signatures: Vec<Signature>, active_signature: usize, active: usize) -> SignatureHelp {
    let current = signatures[active_signature].clone();
    SignatureHelp {
        label: current.label,
        parameters: current.parameters,
        active,
        signatures,
        active_signature,
    }
}

/// `head(params) tail`, with where each parameter is in it.
fn signature(head: &str, params: Vec<String>, tail: &str) -> Signature {
    let mut label = format!("{head}(");
    let mut parameters = Vec::new();
    for (i, text) in params.into_iter().enumerate() {
        if i > 0 {
            label.push_str(", ");
        }
        let start = label.len();
        label.push_str(&text);
        parameters.push(ParameterLabel {
            text,
            start,
            end: label.len(),
        });
    }
    label.push(')');
    label.push_str(tail);
    Signature {
        label,
        parameters,
        note: None,
    }
}

/// The callee a declaration span stands for: a function, a method of an
/// `impl` or a trait, a struct, or a variant.
fn declaration(cx: &Analysis, decl: Span, on_value: bool) -> Option<Callee> {
    let function = |name: &str,
                    type_params: &[(String, Span)],
                    bounds: &[Bound],
                    params: &[Param],
                    ret: &Type| {
        let takes_self = params.first().is_some_and(|p| p.name == "self");
        Callee::Function {
            head: format!("{name}{}", type_params_text(type_params, bounds)),
            params: params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect(),
            tail: ret.arrow(),
            self_from_value: on_value && takes_self,
        }
    };
    for item in &cx.program.items {
        match item {
            Item::Function(f) if f.name_span == decl => {
                return Some(function(
                    declared_name(&f.name),
                    &f.type_params,
                    &f.bounds,
                    &f.params,
                    &f.ret,
                ));
            }
            Item::Impl(block) => {
                if let Some(f) = block.methods.iter().find(|f| f.name_span == decl) {
                    return Some(function(
                        &f.name,
                        &f.type_params,
                        &f.bounds,
                        &f.params,
                        &f.ret,
                    ));
                }
            }
            Item::Trait(t) => {
                if let Some(m) = t.methods.iter().find(|m| m.name_span == decl) {
                    return Some(function(&m.name, &[], &[], &m.params, &m.ret));
                }
            }
            Item::Struct(s) if s.name_span == decl => {
                return Some(Callee::Literal {
                    head: declared_name(&s.name).to_string(),
                    fields: s
                        .fields
                        .iter()
                        .map(|f| (f.name.clone(), f.ty.clone()))
                        .collect(),
                });
            }
            Item::Enum(e) => {
                if let Some(v) = e.variants.iter().find(|v| v.name_span == decl) {
                    return Some(Callee::Literal {
                        head: format!("{}.{}", declared_name(&e.name), v.name),
                        fields: v
                            .fields
                            .iter()
                            .map(|f| (f.name.clone(), f.ty.clone()))
                            .collect(),
                    });
                }
            }
            _ => {}
        }
    }
    None
}

/// A callee known by its function type: a closure in a local, or a
/// parameter or field of a function type.
fn by_type(cx: &Analysis, word: &Word) -> Option<Callee> {
    let callee = callee_at(cx, word.start)?;
    match cx.types.get(&callee.span())? {
        Type::Fn(params, ret) => Some(Callee::Function {
            head: word.text.clone(),
            params: params.iter().map(Type::to_string).collect(),
            tail: format!(" -> {ret}"),
            self_from_value: false,
        }),
        _ => None,
    }
}

/// `[T: A + B, U]` after a function's name, or nothing.
fn type_params_text(type_params: &[(String, Span)], bounds: &[Bound]) -> String {
    if type_params.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = type_params
        .iter()
        .map(|(p, _)| {
            let traits: Vec<&str> = bounds
                .iter()
                .filter(|b| b.param == *p)
                .map(|b| b.trait_name.as_str())
                .collect();
            if traits.is_empty() {
                p.clone()
            } else {
                format!("{p}: {}", traits.join(" + "))
            }
        })
        .collect();
    format!("[{}]", shown.join(", "))
}

/// A built-in, in the form its first argument's type calls for when that
/// is known (`len` of an array or of a string), else its first form. A
/// built-in with a form for each type of its first argument shows them all
/// (v0.63), the one in use with the argument's types.
fn builtin_callee(cx: &Analysis, builtin: Builtin, at: Pos) -> Callee {
    // The types of the arguments written so far, as far as they are known.
    let args: Vec<Option<Type>> = call_with_callee_at(cx, at)
        .map(|args| {
            args.iter()
                .map(|arg| {
                    cx.types
                        .get(&arg.span())
                        .filter(|ty| !ty.contains_error())
                        .cloned()
                })
                .collect()
        })
        .unwrap_or_default();
    let first = args.first().and_then(|ty| ty.as_ref());
    let shown = |args: &[Option<Type>], longer: bool| {
        let (params, ret) = crate::types::builtin_signature(builtin, args, longer);
        let params: Vec<String> = params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect();
        (params, format!(" -> {ret}"))
    };
    let forms = crate::types::builtin_forms(builtin);
    if forms.is_empty() {
        let (params, tail) = shown(&args, false);
        return Callee::Function {
            head: builtin.name().to_string(),
            params,
            tail,
            self_from_value: false,
        };
    }
    // The form whose kind of type the first argument has: the first of
    // them, when a longer form shares that type (v0.70).
    let kind = |ty: &Type| std::mem::discriminant(ty.referent());
    let fits = |form: &Type| first.is_some_and(|ty| kind(form) == kind(ty));
    let active = forms.iter().position(|(form, _)| fits(form));
    let forms = forms
        .iter()
        .map(|(form, longer)| {
            if fits(form) {
                shown(&args, *longer)
            } else {
                shown(&[Some(form.clone())], *longer)
            }
        })
        .collect();
    Callee::Forms {
        head: builtin.name().to_string(),
        forms,
        active: active.unwrap_or(0),
    }
}

/// A built-in that can be written as a method of a value of type `ty`
/// (v0.72), in the form that type calls for.
fn builtin_method(ty: &Type, method: &str) -> Option<Callee> {
    let builtin = Builtin::from_name(method)?;
    if !crate::types::builtin_is_method_of(builtin, ty) {
        return None;
    }
    let first = if builtin.reads_only() {
        ty.clone()
    } else {
        Type::RefMut(Box::new(ty.clone()))
    };
    let (params, ret) = crate::types::builtin_signature(builtin, &[Some(first)], false);
    Some(Callee::Function {
        head: method.to_string(),
        params: params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect(),
        tail: format!(" -> {ret}"),
        self_from_value: true,
    })
}

/// A method of a map or a set (v0.19, v0.38), with the receiver's key,
/// value, or element types.
fn collection_method(ty: &Type, method: &str) -> Option<Callee> {
    let option = |ty: &Type| Type::Enum("Option".into(), vec![ty.clone()]);
    let array = |ty: &Type| Type::Array(Box::new(ty.clone()));
    let (params, ret): (Vec<(&str, Type)>, Type) = match ty {
        Type::Map(key, value) => {
            let (key, value) = (&**key, &**value);
            match method {
                "insert" => (
                    vec![("key", key.clone()), ("value", value.clone())],
                    option(value),
                ),
                "remove" | "get" => (vec![("key", key.clone())], option(value)),
                "has" => (vec![("key", key.clone())], Type::Bool),
                "len" => (Vec::new(), Type::Int),
                "keys" => (Vec::new(), array(key)),
                "values" => (Vec::new(), array(value)),
                _ => return None,
            }
        }
        Type::Set(elem) => match method {
            "insert" | "remove" | "has" => (vec![("value", (**elem).clone())], Type::Bool),
            "len" => (Vec::new(), Type::Int),
            "values" => (Vec::new(), array(elem)),
            "union" | "intersection" | "difference" => {
                (vec![("other", Type::Ref(Box::new(ty.clone())))], ty.clone())
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(Callee::Function {
        head: method.to_string(),
        params: params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect(),
        tail: format!(" -> {ret}"),
        self_from_value: false,
    })
}

/// The receiver of the member named at `at`, `p` in `p.dist`.
fn receiver_at(cx: &Analysis, at: Pos) -> Option<&Expr> {
    let mut found = None;
    visit_program(&cx.program, &mut |node| {
        if let Node::Expr(Expr::Field {
            recv, field_span, ..
        }) = node
        {
            if found.is_none() && field_span.start == at {
                found = Some(recv.as_ref());
            }
        }
    });
    found
}

/// The callee expression whose name starts at `at`: a name, or a member.
fn callee_at(cx: &Analysis, at: Pos) -> Option<&Expr> {
    let mut found = None;
    visit_program(&cx.program, &mut |node| {
        if let Node::Expr(Expr::Call { callee, .. }) = node {
            let here = match callee.as_ref() {
                Expr::Name { span, .. } => span.start == at,
                Expr::Field { field_span, .. } => field_span.start == at,
                _ => false,
            };
            if found.is_none() && here {
                found = Some(callee.as_ref());
            }
        }
    });
    found
}

/// The arguments of the call whose callee is the name at `at`.
fn call_with_callee_at(cx: &Analysis, at: Pos) -> Option<&[Expr]> {
    let mut found = None;
    visit_program(&cx.program, &mut |node| {
        if let Node::Expr(Expr::Call { callee, args, .. }) = node {
            if found.is_none()
                && matches!(callee.as_ref(), Expr::Name { span, .. } if span.start == at)
            {
                found = Some(args.as_slice());
            }
        }
    });
    found
}
