//! What a call of an `@entry` function can set off outside the program
//! (v0.94): the files it can write, the databases it can change, whether it
//! can stop to ask a person.
//!
//! **What is found is never less than what can happen.** The analysis reads
//! the program the interpreter runs, where a call through a bound names the
//! function it reaches, a call of a `dyn` value says that it is one, and
//! every other call of a function value is an [`Expr::Apply`]. It follows
//! code, not values: a function reaches everything it calls and everything
//! it *names*, the bodies of the closures it writes and the functions it
//! passes on or stores included. A function value that is called was made by
//! code that ran in the same call, since the arguments of a call are JSON
//! and hold no functions; so wherever the value was kept in between, a
//! field, a map, another closure, its code was counted where it was made. That
//! leaves no call to guess at. A `dyn` call reaches the method of every type
//! that implements a trait. What cannot be followed, which is nothing that
//! is known, counts as reaching all that the program does anywhere.
//!
//! **And it is held to it.** A call of an entry gets the grants of the run
//! cut down to what was found (`Reach::narrow`): a mistake here is a
//! refused call and not a broken word. For a database that is part of the
//! proof: what a `select` changes, through a function or a view of the
//! database, no reader of the program can see, so an entry of which it is
//! said that it only reads a database has only `READ ONLY` transactions
//! there, and the database is who enforces it.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::ast::*;
use crate::capabilities::{Declared, DB_TRANSACTION};
use crate::docs::visible;
use crate::entry::EntrySig;
use crate::prelude::in_prelude;
use crate::run_options::{Access, EnvAccess, RunOptions};
use crate::sources::{file_index, local_line};
use crate::span::Span;

/// What an entry can do outside the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    /// No call of it changes a file or a database, or leaves a question for
    /// a person.
    pub read_only: bool,
    /// The same as the list, in words: `writes the database `shop`, asks a
    /// person`, or `nothing outside the program`.
    pub text: String,
    pub uses: Vec<Use>,
    /// The same by the names the program has, for [`Reach::narrow`]: those of
    /// `uses` are written so that a reader sees every character of them.
    #[serde(skip)]
    held: Vec<(Kind, Option<String>)>,
}

/// One thing an entry can do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    /// `write`, `db_write`, `approval`, `reveal`, `read`, `db_read`, `env`,
    /// `stdin`, or `args`: as `@allow` names them, and `approval` for
    /// `require_approval`.
    pub kind: String,
    /// The database, or the environment variable. Left out where the
    /// program chooses the variable while it runs, among all it is granted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The directory, where the program declares one. Its code can use any
    /// that it declares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// In a review: a shortest way from the entry to the call that does it,
    /// by the names of the functions, the entry first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
    /// In a review: where that call is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// The order in which they are told: what changes something first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Kind {
    Write,
    DbWrite,
    Approval,
    Reveal,
    Read,
    DbRead,
    Env,
    Stdin,
    Args,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Write => "write",
            Kind::DbWrite => "db_write",
            Kind::Approval => "approval",
            Kind::Reveal => "reveal",
            Kind::Read => "read",
            Kind::DbRead => "db_read",
            Kind::Env => "env",
            Kind::Stdin => "stdin",
            Kind::Args => "args",
        }
    }

    fn changes(self) -> bool {
        matches!(self, Kind::Write | Kind::DbWrite | Kind::Approval)
    }
}

/// What is done, to which database or variable, and where the call is.
type Effect = (Kind, Option<String>, Span);

/// A way out of a piece of code.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Edge {
    /// A function called or named, by its name in the program that runs.
    Function(String),
    /// A constant read, by its slot.
    Constant(String),
    /// A struct built: its default values, and its invariants.
    Built(String),
    /// Values made of data, which may be structs of any type: the
    /// invariants of all.
    Decodes,
}

/// A piece of code: a function with its clauses, the invariants of a struct,
/// its default values, or the value of a constant. The last two are built of
/// literals and hold no function, but they can hold a struct, whose
/// invariants run when it is built.
#[derive(Default)]
struct Piece {
    /// The function's name, for a way through it.
    label: Option<String>,
    effects: Vec<Effect>,
    edges: Vec<Edge>,
    /// Of `edges`, those taken when the code itself runs, not only when a
    /// function value it makes is called.
    now: Vec<Edge>,
    /// Something in it cannot be followed.
    lost: bool,
}

/// The pieces of a program and how to find them.
pub(crate) struct Paths {
    pieces: Vec<Piece>,
    functions: HashMap<String, Vec<usize>>,
    /// Every function `Type.method`, by the method's name.
    methods: HashMap<String, Vec<usize>>,
    /// Methods that no `dyn` value can have: of types with no trait.
    inherent: HashSet<usize>,
    traits: HashSet<String>,
    constants: HashMap<String, usize>,
    /// Of each struct: its default values, then its invariants.
    structs: HashMap<String, (usize, usize)>,
    declared: Declared,
}

impl Paths {
    /// `checked` is the program before the type checker, with its `impl`
    /// blocks, and `run` the one the interpreter runs.
    pub(crate) fn new(checked: &Program, run: &Program, declared: &Declared) -> Paths {
        let mut out = Paths {
            pieces: Vec::new(),
            functions: HashMap::new(),
            methods: HashMap::new(),
            inherent: HashSet::new(),
            traits: HashSet::new(),
            constants: HashMap::new(),
            structs: HashMap::new(),
            declared: declared.clone(),
        };
        let user_fns = user_functions(run);
        let walk = |label: Option<String>| Walker {
            user_fns: &user_fns,
            declared,
            inside: 0,
            piece: Piece {
                label,
                ..Piece::default()
            },
        };
        let mut implementing: HashSet<&str> = HashSet::new();
        let mut own: HashSet<String> = HashSet::new();
        for item in &checked.items {
            match item {
                Item::Trait(decl) => {
                    out.traits.insert(decl.name.clone());
                }
                Item::Impl(block) if block.trait_name.is_some() => {
                    implementing.insert(&block.type_name);
                }
                Item::Impl(block) => {
                    let keys = block.methods.iter();
                    own.extend(keys.map(|m| method_key(&block.type_name, &m.name)));
                }
                _ => {}
            }
        }
        for item in &run.items {
            match item {
                Item::Function(func) => {
                    let mut walker = walk(Some(shown(&func.name)));
                    for clause in &func.contracts {
                        walker.expr(&clause.cond);
                    }
                    walker.block(&func.body);
                    let at = out.add(walker.piece);
                    out.functions.entry(func.name.clone()).or_default().push(at);
                    if let Some((owner, method)) = func.name.rsplit_once('.') {
                        out.methods.entry(method.to_string()).or_default().push(at);
                        if own.contains(&func.name) && !implementing.contains(owner) {
                            out.inherent.insert(at);
                        }
                    }
                }
                Item::Struct(decl) => {
                    let mut rules = walk(None);
                    for clause in &decl.invariants {
                        rules.expr(&clause.cond);
                    }
                    let rules = out.add(rules.piece);
                    let mut defaults = walk(None);
                    for field in &decl.fields {
                        if let Some(default) = &field.default {
                            defaults.expr(default);
                        }
                    }
                    let defaults = out.add(defaults.piece);
                    out.structs.insert(decl.name.clone(), (defaults, rules));
                }
                Item::Const(decl) => {
                    let mut walker = walk(None);
                    walker.expr(&decl.init);
                    let at = out.add(walker.piece);
                    out.constants.insert(const_slot(&decl.name), at);
                }
                // Nothing can call them. The code the compiler writes for a
                // call is one: it decodes, calls, and encodes.
                Item::Main(_) | Item::Test(_) => {}
                Item::Enum(_)
                | Item::Impl(_)
                | Item::Trait(_)
                | Item::Import(_)
                | Item::Allow(_) => {}
            }
        }
        out
    }

    fn add(&mut self, mut piece: Piece) -> usize {
        // Each once: an entry looks at all of them, and a program may do one
        // thing in ten thousand places.
        let mut seen = HashSet::new();
        piece.edges.retain(|edge| seen.insert(edge.clone()));
        let mut seen = HashSet::new();
        piece.now.retain(|edge| seen.insert(edge.clone()));
        let mut seen = HashSet::new();
        let once = |(kind, name, _): &Effect| seen.insert((*kind, name.clone()));
        piece.effects.retain(once);
        self.pieces.push(piece);
        self.pieces.len() - 1
    }

    /// The pieces an edge leads to; `None` when there is none.
    fn follow(&self, edge: &Edge) -> Option<Vec<usize>> {
        let some = |found: Vec<usize>| (!found.is_empty()).then_some(found);
        let any_of = |method: &str, inherent: bool| {
            let found = self.methods.get(method).into_iter().flatten().copied();
            some(
                found
                    .filter(|at| inherent || !self.inherent.contains(at))
                    .collect(),
            )
        };
        match edge {
            Edge::Function(name) => {
                if let Some(method) = name.strip_prefix(DYN_CALL) {
                    return any_of(method, false);
                }
                // A trait's own method stands for every one that implements
                // it. The program that runs has none left.
                if let Some((owner, method)) = name.rsplit_once('.') {
                    if self.traits.contains(owner) {
                        return any_of(method, true);
                    }
                }
                self.functions.get(name).cloned()
            }
            Edge::Constant(slot) => self.constants.get(slot).map(|at| vec![*at]),
            Edge::Built(name) => self.structs.get(name).map(|(d, r)| vec![*d, *r]),
            Edge::Decodes => Some(self.structs.values().map(|(_, rules)| *rules).collect()),
        }
    }

    /// What a call of `entry` can do. `files` names the program's files, for
    /// a review.
    pub(crate) fn reach<'a>(&'a self, entry: &EntrySig, files: &[String]) -> Reach {
        let holds_struct = |p: &crate::entry::EntryParam| {
            let mut shapes = p.codec.shapes.iter();
            shapes.any(|shape| matches!(shape, crate::json::Shape::Struct(_)))
        };
        let decodes = entry.params.iter().any(holds_struct);
        let entry = &entry.name;
        // Each piece found, with the one it was found from.
        let mut from: HashMap<usize, Option<usize>> = HashMap::new();
        let mut queue: VecDeque<usize> = VecDeque::new();
        let mut lost = false;
        let start = |found: Option<Vec<usize>>,
                     from: &mut HashMap<usize, Option<usize>>,
                     queue: &mut VecDeque<usize>| {
            for at in found.iter().flatten() {
                if let std::collections::hash_map::Entry::Vacant(free) = from.entry(*at) {
                    free.insert(None);
                    queue.push_back(*at);
                }
            }
            found.is_none()
        };
        lost |= start(
            self.follow(&Edge::Function(entry.to_string())),
            &mut from,
            &mut queue,
        );
        if decodes {
            lost |= start(self.follow(&Edge::Decodes), &mut from, &mut queue);
        }
        // Every constant is computed before the entry is called, also one
        // that nothing here reads: what a constant only names does not run.
        for at in self.constants.values() {
            let piece = &self.pieces[*at];
            lost |= piece.lost;
            for edge in &piece.now {
                lost |= start(self.follow(edge), &mut from, &mut queue);
            }
        }
        let mut found: Vec<(Kind, Option<&str>, Option<usize>, Span)> = Vec::new();
        let mut seen: HashSet<(Kind, Option<&str>)> = HashSet::new();
        let mut note = |(kind, name, span): &'a Effect, at: Option<usize>| {
            if seen.insert((*kind, name.as_deref())) {
                found.push((*kind, name.as_deref(), at, *span));
            }
        };
        while let Some(at) = queue.pop_front() {
            let piece = &self.pieces[at];
            lost |= piece.lost;
            for effect in &piece.effects {
                note(effect, Some(at));
            }
            for edge in &piece.edges {
                let Some(next) = self.follow(edge) else {
                    lost = true;
                    continue;
                };
                for to in next {
                    if let std::collections::hash_map::Entry::Vacant(free) = from.entry(to) {
                        free.insert(Some(at));
                        queue.push_back(to);
                    }
                }
            }
        }
        if lost {
            for effect in self.pieces.iter().flat_map(|piece| &piece.effects) {
                note(effect, None);
            }
        }
        // A list of thousands says nothing to a reader, and every entry of a
        // program may have it: then it is any variable, or any directory.
        let variables = found.iter().filter(|(k, ..)| *k == Kind::Env).count();
        let named = |allow: AllowKind| {
            let names = self.declared.named(allow);
            let few = names.len() <= MAX_NAMED;
            names.into_iter().filter(move |_| few)
        };
        let mut uses: Vec<(Kind, Use)> = Vec::new();
        for (kind, name, at, span) in &found {
            // To write a database is to read it too.
            if *kind == Kind::DbRead && seen.contains(&(Kind::DbWrite, *name)) {
                continue;
            }
            let many = *kind == Kind::Env && variables > MAX_NAMED;
            if many && uses.iter().any(|(k, _)| k == kind) {
                continue;
            }
            let via = match files {
                [] => Vec::new(),
                _ => self.way(*at, &from),
            };
            let file = file_index(span.start.line).and_then(|i| files.get(i));
            let one = |name: Option<&str>, dir: Option<&str>| Use {
                kind: kind.name().to_string(),
                name: name.map(visible),
                dir: dir.map(visible),
                via: via.clone(),
                file: file.cloned(),
                line: file.map(|_| local_line(span.start.line)),
            };
            // A run is held to what the file that is run declares, so a
            // path or a name chosen while it runs is one of those.
            let before = uses.len();
            match kind {
                Kind::Env if many => {}
                Kind::Env if name.is_none() => {
                    uses.extend(named(AllowKind::Env).map(|n| (*kind, one(Some(&n), None))));
                }
                Kind::Read => {
                    uses.extend(named(AllowKind::Read).map(|d| (*kind, one(None, Some(&d)))));
                }
                Kind::Write => {
                    uses.extend(named(AllowKind::Write).map(|d| (*kind, one(None, Some(&d)))));
                }
                _ => uses.push((*kind, one(*name, None))),
            }
            if uses.len() == before {
                uses.push((*kind, one(None, None)));
            }
        }
        let key = |(kind, one): &(Kind, Use)| (*kind, one.name.clone(), one.dir.clone());
        uses.sort_by_key(key);
        uses.dedup_by_key(|one| key(one));
        Reach {
            read_only: !uses.iter().any(|(kind, _)| kind.changes()),
            text: words(&uses),
            uses: uses.into_iter().map(|(_, one)| one).collect(),
            held: found
                .into_iter()
                .map(|(kind, name, ..)| (kind, name.map(String::from)))
                .collect(),
        }
    }
}

/// The most variables, and the most directories, that are named one by one.
const MAX_NAMED: usize = 100;

/// The most functions a way names: of a longer one its beginning and its
/// end, with `…` between them.
const MAX_WAY: usize = 21;

impl Paths {
    /// The functions from the entry to the piece `at`, as `from` has them.
    fn way(&self, mut at: Option<usize>, from: &HashMap<usize, Option<usize>>) -> Vec<String> {
        let mut found = Vec::new();
        while let Some(here) = at {
            found.extend(self.pieces[here].label.as_ref());
            at = from.get(&here).copied().flatten();
        }
        let mut way: Vec<String> = found.iter().rev().map(|name| name.to_string()).collect();
        if way.len() > MAX_WAY {
            let half = MAX_WAY / 2;
            way.splice(half..way.len() - half, ["…".to_string()]);
        }
        way
    }
}

/// Of an entry of which nothing was found out, everything has to be thought.
impl Default for Reach {
    fn default() -> Reach {
        Reach {
            read_only: false,
            text: "not known".to_string(),
            uses: Vec::new(),
            held: Vec::new(),
        }
    }
}

impl Reach {
    /// The same for a reader only: no call is held to it.
    pub(crate) fn told(mut self) -> Reach {
        self.held = Vec::new();
        self
    }

    /// The same without the ways and the places, which are the program's
    /// inside: for whoever calls an entry.
    pub(crate) fn outside(mut self) -> Reach {
        for one in &mut self.uses {
            one.via.clear();
            one.file = None;
            one.line = None;
        }
        self.told()
    }

    /// `granted`, the grants of a run, without what the entry cannot use.
    /// Nothing the entry does is refused by this that was not refused
    /// before, but for one thing: a statement that says it only reads, and
    /// changes something all the same, in a database that the entry was
    /// found only to read.
    pub(crate) fn narrow(&self, mut granted: RunOptions) -> RunOptions {
        let uses = |kind: Kind| self.held.iter().any(|(k, _)| *k == kind);
        let of = |kind: Kind, name: &str| {
            let mut held = self.held.iter();
            held.any(|(k, n)| *k == kind && n.as_deref() == Some(name))
        };
        if !uses(Kind::Read) {
            granted.read = Access::Denied;
        }
        if !uses(Kind::Write) {
            granted.write = Access::Denied;
        }
        if !uses(Kind::Env) {
            granted.env = EnvAccess::Denied;
        }
        if !self.held.contains(&(Kind::Env, None)) {
            let names = self.held.iter().filter(|(k, _)| *k == Kind::Env);
            let names = names.filter_map(|(_, name)| name.clone()).collect();
            granted.entry_env = Some(EnvAccess::Names(names));
        }
        // Without the directory no answer is found, so none is a yes.
        if !uses(Kind::Approval) {
            granted.approvals.store = None;
        }
        // A database that was granted only to read stays so, also where the
        // entry has a statement that may do more than read.
        granted.databases.granted.retain_mut(|database| {
            let writes = of(Kind::DbWrite, &database.name);
            database.writes &= writes;
            writes || of(Kind::DbRead, &database.name)
        });
        granted
    }
}

/// The function's name for a reader: a copy made for a type, `f<int>`, by
/// the name it was written with.
fn shown(name: &str) -> String {
    name.split('<').next().unwrap_or(name).to_string()
}

/// `uses` in words. A name in them is one the program's author chose, so it
/// is only shown when nothing can be said with it.
fn words(uses: &[(Kind, Use)]) -> String {
    let plain = |text: &str| {
        !text.is_empty()
            && text.len() <= 100
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
    };
    let told: Vec<String> = uses
        .iter()
        .map(|(kind, one)| {
            let name = one.name.as_ref().or(one.dir.as_ref());
            let name = name.filter(|name| plain(name));
            match (kind, name) {
                (Kind::Write, Some(dir)) => format!("writes files in `{dir}`"),
                (Kind::Write, None) => "writes files".to_string(),
                (Kind::Read, Some(dir)) => format!("reads files in `{dir}`"),
                (Kind::Read, None) => "reads files".to_string(),
                (Kind::DbWrite, Some(name)) => format!("writes the database `{name}`"),
                (Kind::DbWrite, None) => "writes a database".to_string(),
                (Kind::DbRead, Some(name)) => format!("reads the database `{name}`"),
                (Kind::DbRead, None) => "reads a database".to_string(),
                (Kind::Env, Some(name)) => format!("reads the environment variable `{name}`"),
                (Kind::Env, None) => "reads environment variables".to_string(),
                (Kind::Approval, _) => "asks a person".to_string(),
                (Kind::Reveal, _) => "can show secret values".to_string(),
                (Kind::Stdin, _) => "reads standard input".to_string(),
                (Kind::Args, _) => "reads the arguments of the program".to_string(),
            }
        })
        .collect();
    let mut told: Vec<&str> = told.iter().map(String::as_str).collect();
    told.dedup();
    match told.as_slice() {
        [] => "nothing outside the program".to_string(),
        told => told.join(", "),
    }
}

struct Walker<'a> {
    user_fns: &'a HashSet<String>,
    declared: &'a Declared,
    /// How many closures the walk is inside.
    inside: u32,
    piece: Piece,
}

impl Walker<'_> {
    fn edge(&mut self, edge: Edge, runs: bool) {
        if runs && self.inside == 0 {
            self.piece.now.push(edge.clone());
        }
        self.piece.edges.push(edge);
    }

    fn effect(&mut self, kind: Kind, name: Option<String>, span: Span) {
        self.piece.effects.push((kind, name, span));
    }

    /// A call of `callee`, a name, with `args`.
    fn call(&mut self, callee: &Expr, name: &str, args: &[Expr], span: Span) {
        let literal = |at: usize| match args.get(at) {
            Some(Expr::Str { parts, .. }) => literal_text(parts),
            _ => None,
        };
        let Some(which) = builtin_target(callee, self.user_fns) else {
            if name == DB_TRANSACTION && !in_prelude(callee.span().start.line) {
                // What it does in the transaction is counted where it is.
                match literal(0) {
                    Some(database) => self.effect(Kind::DbRead, Some(database), span),
                    None => self.piece.lost = true,
                }
            }
            return self.edge(Edge::Function(name.to_string()), true);
        };
        match which {
            Builtin::ReadFile => self.effect(Kind::Read, None, span),
            Builtin::WriteFile => self.effect(Kind::Write, None, span),
            Builtin::Env | Builtin::EnvSecret => self.effect(Kind::Env, literal(0), span),
            Builtin::Args => self.effect(Kind::Args, None, span),
            Builtin::ReadLine | Builtin::ReadInput => self.effect(Kind::Stdin, None, span),
            Builtin::Reveal => self.effect(Kind::Reveal, None, span),
            Builtin::RequireApproval | Builtin::ExpectApproved | Builtin::ExpectDenied => {
                self.effect(Kind::Approval, None, span)
            }
            Builtin::FromJson => self.edge(Edge::Decodes, true),
            which if which.is_sql() => {
                let (Some(database), Some(sql)) = (literal(0), literal(1)) else {
                    self.piece.lost = true;
                    return;
                };
                // Where the program may only read, every transaction is
                // `READ ONLY`, whatever its statements say.
                let held = self.declared.database(0, &database);
                let held = held.is_some_and(|decl| decl.kind == AllowKind::DbRead);
                let writes = match which {
                    Builtin::DbExecute => true,
                    _ if held => reaches_out(&sql),
                    _ => !only_reads(&sql),
                };
                let kind = if writes { Kind::DbWrite } else { Kind::DbRead };
                self.effect(kind, Some(database), span);
                self.edge(Edge::Decodes, true);
            }
            // The ends of a transaction, which only the prelude's
            // `db_transaction` names: see above. What is printed is part of
            // the answer, and so is what the call itself takes and gives.
            Builtin::DbBegin
            | Builtin::DbCommit
            | Builtin::DbRollback
            | Builtin::Print
            | Builtin::EntryInput
            | Builtin::EntryOutput => {}
            which if crate::contracts::does_io(which) => self.piece.lost = true,
            _ => {}
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { init: e, .. }
            | Stmt::LetTuple { init: e, .. }
            | Stmt::Assign { value: e, .. }
            | Stmt::Echo { value: e, .. }
            | Stmt::Return { value: e, .. }
            | Stmt::Expr { expr: e, .. } => self.expr(e),
            Stmt::PlaceAssign { path, value, .. } => {
                for step in path {
                    if let Step::Index(index) = step {
                        self.expr(index);
                    }
                }
                self.expr(value);
                // A struct whose field is assigned is checked again. It was
                // built here, where its rules were counted, or decoded, or
                // is a constant's, and those count them too.
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                match else_branch {
                    Some(ElseBranch::Block(block)) => self.block(block),
                    Some(ElseBranch::If(inner)) => self.stmt(inner),
                    None => {}
                }
            }
            Stmt::Repeat { count: e, body, .. }
            | Stmt::For { iter: e, body, .. }
            | Stmt::While { cond: e, body, .. } => {
                self.expr(e);
                self.block(body);
            }
            Stmt::Block { body, .. } => self.block(body),
            Stmt::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn arms(&mut self, subject: &Expr, arms: &[MatchArm], else_arm: Option<&Block>) {
        self.expr(subject);
        for arm in arms {
            if let Some(guard) = &arm.guard {
                self.expr(guard);
            }
            self.block(&arm.body);
        }
        if let Some(block) = else_arm {
            self.block(block);
        }
    }

    fn exprs<'e>(&mut self, exprs: impl IntoIterator<Item = &'e Expr>) {
        for expr in exprs {
            self.expr(expr);
        }
    }

    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Call { callee, args, span } => {
                match callee.as_ref() {
                    Expr::Name { name, .. } => self.call(callee, name, args, *span),
                    // Not a call that runs.
                    other => {
                        self.piece.lost = true;
                        self.expr(other);
                    }
                }
                self.exprs(args);
            }
            // The value that is called was made by code that is counted
            // where it stands.
            Expr::Apply { callee, args, .. } => {
                self.expr(callee);
                self.exprs(args);
            }
            Expr::FuncRef { name, .. } => {
                // It would be called with a database that is no literal.
                self.piece.lost |= name == DB_TRANSACTION;
                self.edge(Edge::Function(name.clone()), false);
            }
            Expr::ConstRef { slot, .. } => self.edge(Edge::Constant(slot.clone()), true),
            Expr::Struct {
                enum_name,
                name,
                fields,
                base,
                ..
            } => {
                if enum_name.is_none() {
                    self.edge(Edge::Built(name.clone()), true);
                }
                self.exprs(fields.iter().map(|init| &init.value));
                self.exprs(base.as_deref());
            }
            Expr::Lambda { body, .. } => {
                self.inside += 1;
                self.block(body);
                self.inside -= 1;
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(e) = part {
                        self.expr(e);
                    }
                }
            }
            Expr::Unary { expr: e, .. }
            | Expr::Try { expr: e, .. }
            | Expr::TempRef { expr: e, .. }
            | Expr::Clone { expr: e, .. }
            | Expr::Borrow { expr: e, .. }
            | Expr::Field { recv: e, .. } => self.expr(e),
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
            Expr::Array { elems, .. } | Expr::Tuple { elems, .. } | Expr::SetLit { elems, .. } => {
                self.exprs(elems)
            }
            Expr::MapLit { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_branch);
                if let Some(block) = else_branch {
                    self.block(block);
                }
            }
            Expr::Match {
                subject,
                arms,
                else_arm,
                ..
            } => self.arms(subject, arms, else_arm.as_ref()),
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            // A local. A function that is named is a `FuncRef`.
            | Expr::Name { .. } => {}
            // A program with one does not run.
            Expr::Error { .. } => self.piece.lost = true,
        }
    }
}

/// What a `(` may follow in a statement that only reads: words of SQL, and
/// functions of PostgreSQL that everybody uses and that change nothing.
const HARMLESS: [&str; 74] = [
    "all",
    "and",
    "any",
    "as",
    "between",
    "by",
    "case",
    "distinct",
    "else",
    "except",
    "exists",
    "filter",
    "from",
    "having",
    "ilike",
    "in",
    "intersect",
    "is",
    "join",
    "like",
    "limit",
    "materialized",
    "not",
    "offset",
    "on",
    "or",
    "order",
    "over",
    "select",
    "some",
    "then",
    "union",
    "using",
    "values",
    "when",
    "where",
    "with",
    "within",
    "abs",
    "array_agg",
    "avg",
    "btrim",
    "cast",
    "ceil",
    "coalesce",
    "count",
    "date_part",
    "date_trunc",
    "dense_rank",
    "extract",
    "floor",
    "greatest",
    "lag",
    "lead",
    "least",
    "left",
    "length",
    "lower",
    "max",
    "min",
    "mod",
    "nullif",
    "position",
    "rank",
    "replace",
    "right",
    "round",
    "row_number",
    "string_agg",
    "strpos",
    "substr",
    "sum",
    "trim",
    "upper",
];

/// White space, as PostgreSQL's lexer knows it: a space that is not ASCII is
/// part of a name there.
fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

/// A letter of a word, by the same lexer.
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

/// The text of a statement in the letters that PostgreSQL compares names in.
/// It folds ASCII alone in most databases: `Rank` with the sign for Kelvin
/// at its end is another name than `rank`.
fn folded(sql: &str) -> String {
    sql.to_ascii_lowercase()
}

/// The word before each `(` of `sql`, with what stands before the word.
fn before_brackets(sql: &str) -> impl Iterator<Item = (&str, &str)> {
    sql.match_indices('(').map(|(at, _)| {
        let before = sql[..at].trim_end_matches(blank);
        let name = before.trim_end_matches(word).len();
        (before[..name].trim_end_matches(blank), &before[name..])
    })
}

/// Whether nothing in the text of a statement speaks against its only
/// reading. It is asked only where the program may change the database, and
/// a `false` costs a claim, never a call; of a `true` the database makes sure
/// (see the head of this file).
fn only_reads(sql: &str) -> bool {
    let statement = crate::db::sql::read(sql);
    if !statement.is_ok_and(|s| s.verb != crate::db::sql::Verb::Changes) {
        return false;
    }
    // A comment may stand between a name and its `(`.
    if sql.contains("--") || sql.contains("/*") {
        return false;
    }
    let sql = folded(sql);
    let words: Vec<&str> = sql.split(|c| !word(c)).filter(|w| !w.is_empty()).collect();
    let changes = |w: &&str| matches!(*w, "insert" | "update" | "delete" | "merge" | "into");
    // `for update` and its kind lock rows, which is a change: the word
    // `update` is above.
    let locks = words
        .windows(2)
        .any(|w| w[0] == "for" && matches!(w[1], "share" | "no" | "key"));
    if locks || words.iter().any(changes) {
        return false;
    }
    let harmless = before_brackets(&sql).all(|(before, name)| match name {
        // After an operator, a comma, or another bracket. After a quote it
        // may be a name.
        "" => !before.ends_with(['"', '\'']),
        // `other.count(...)` is not PostgreSQL's.
        name => HARMLESS.contains(&name) && !before.ends_with('.'),
    });
    harmless
}

/// Whether a statement calls a function of PostgreSQL, or of an extension
/// that comes with it, that does something a `READ ONLY` transaction does not
/// hold and a `ROLLBACK` does not take back: ends the session of somebody
/// else, wakes who listens, takes a lock that others wait for, sends a
/// statement to another database. What a function of the user's own does is
/// the database's to say.
fn reaches_out(sql: &str) -> bool {
    let sql = folded(sql);
    // Of PostgreSQL's many `pg_...` those that programs ask for sizes, types,
    // and definitions.
    let asks = |name: &str| {
        matches!(
            name,
            "pg_typeof" | "pg_size_pretty" | "pg_size_bytes" | "pg_column_size"
        ) || name.starts_with("pg_get_")
            || (name.starts_with("pg_") && name.ends_with("_size"))
    };
    let acts = |name: &str| {
        let own = ["pg_", "lo_", "dblink"];
        (own.iter().any(|start| name.starts_with(start)) && !asks(name))
            || matches!(name, "lowrite" | "nextval" | "setval" | "set_config")
    };
    // A name may be in quotes, and written with the numbers of its letters.
    // A comment may stand between a name and its `(`.
    let hidden = sql.contains("--") || sql.contains("/*") || sql.contains("u&\"");
    if hidden {
        return sql.contains("u&\"") || sql.split(|c| !word(c)).any(acts);
    }
    let called = before_brackets(&sql).any(|(before, name)| match name {
        "" => before
            .strip_suffix('"')
            .and_then(|quoted| quoted.rsplit('"').next())
            .is_some_and(acts),
        name => acts(name),
    });
    called
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_statement_may_change_is_in_doubt_unless_it_is_plain() {
        for plain in [
            "select id, name from products where stock = 0",
            "SELECT count(*), sum(net) FROM invoices WHERE paid = $1",
            "select a from t where b in ($1, $2) and (c > 1 or d < 2)",
            "with x as (select a from t) select a from x",
            "values (1), (2)",
            "select max (a) from t",
            "select coalesce(sum(a), 0)::numeric(12) from t",
        ] {
            let doubted = plain.contains("numeric(");
            assert_eq!(only_reads(plain), !doubted, "{plain}");
        }
        for doubted in [
            "insert into t values (1)",
            "with x as (insert into t values (1) returning a) select a from x",
            "select pay($1)",
            "select nextval('s')",
            "select f/**/(1)",
            "select f -- (\n (1)",
            "select \"f\"(1)",
            "select other.count(1)",
            "select \"other\".count(1)",
            "select a from t for update",
            "select a from t FOR  NO KEY UPDATE",
            "select a from t for share",
            "select größe(1)",
            "select a from f() x",
            // Names that look like one of the harmless: of another schema,
            // with a letter that is `K` for Unicode alone, and with a space
            // that belongs to the name.
            "select other . count(1)",
            "select other.\n  count (1)",
            "select ran\u{212a}(1)",
            "select count\u{a0}(1)",
            "select count\u{85}(1)",
            "",
        ] {
            assert!(!only_reads(doubted), "{doubted}");
        }
        // The word before the `(` is what is asked, over several lines too.
        assert!(only_reads(
            "\n  select\n    \"name\" in ('a')\n  from t\n  where\n (b)\n"
        ));
    }

    /// The second wall, on a claim that is wrong: a call has nothing that
    /// was not found, whatever the person granted.
    #[test]
    fn a_call_has_only_what_was_found() {
        let mut granted = RunOptions {
            read: Access::Everywhere,
            write: Access::Everywhere,
            env: EnvAccess::Names(vec!["A".into(), "B".into()]),
            ..RunOptions::default()
        };
        for (name, writes) in [
            ("shop", true),
            ("stock", true),
            ("log", false),
            ("no", true),
        ] {
            let address = format!("{name}=postgres://u@127.0.0.1:1/d");
            granted.databases.grant("", &address, writes).unwrap();
        }
        let held = |held: &[(Kind, Option<&str>)]| Reach {
            held: held
                .iter()
                .map(|(kind, name)| (*kind, name.map(String::from)))
                .collect(),
            ..Reach::default()
        };
        let none = held(&[]).narrow(granted.clone());
        assert!(matches!(none.read, Access::Denied) && matches!(none.write, Access::Denied));
        assert_eq!(none.env, EnvAccess::Denied);
        assert!(none.databases.granted.is_empty());
        let some = held(&[
            (Kind::Write, None),
            (Kind::Env, Some("B")),
            (Kind::DbWrite, Some("shop")),
            (Kind::DbRead, Some("stock")),
            // Found to do more than read what was granted only to read.
            (Kind::DbWrite, Some("log")),
        ])
        .narrow(granted.clone());
        assert!(matches!(some.read, Access::Denied));
        assert!(matches!(some.write, Access::Everywhere));
        // A refusal still names what the person granted.
        assert_eq!(some.env, granted.env);
        let env = some.entry_env.unwrap();
        assert!(env.allows("B") && !env.allows("A"));
        let left: Vec<(&str, bool)> = some
            .databases
            .granted
            .iter()
            .map(|d| (d.name.as_str(), d.writes))
            .collect();
        assert_eq!(left, [("shop", true), ("stock", false), ("log", false)]);
        // A variable whose name the program makes may be any it is granted.
        assert_eq!(held(&[(Kind::Env, None)]).narrow(granted).entry_env, None);
    }

    #[test]
    fn what_read_only_does_not_hold_is_no_reading() {
        for acts in [
            "select pg_notify('a', 'b')",
            "select pg_catalog.PG_Terminate_Backend (1)",
            "select \"pg_advisory_lock\"(1)",
            "select pg_advisory_lock/**/(1)",
            "select u&\"\\0070g_notify\"('a', 'b')",
            "select n from dblink('x', 'delete from t') as r(n int)",
            "select dblink_exec('x', 'delete from t')",
            "select lo_unlink(1)",
            "select set_config('a', 'b', false)",
        ] {
            assert!(reaches_out(acts), "{acts}");
        }
        for reads in [
            "select total_of($1), now(), to_char(day, 'YYYY') from t",
            "select pg_typeof(a), pg_total_relation_size('t') from t",
            "select pg_get_viewdef('v')",
            "select state from pg_stat_activity where (a = 1)",
            "select a -- the sum of all\nfrom t where lower(a) = 'x'",
            "select a from t where lower(a) = 'pg_notify'",
        ] {
            assert!(!reaches_out(reads), "{reads}");
        }
    }
}
