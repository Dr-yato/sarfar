//! A parameter that its function only reads takes nothing (v0.91.1).
//!
//! `spread(total: money, weights: [decimal])` takes `weights` by value, so
//! a caller that hands it a list and uses the list again was refused
//! (`SFR-E0028`), also when `spread` only reads the list. The fix the
//! diagnostic named was always the same: declare the parameter
//! `&[decimal]`, and change nothing else. The compiler now does that
//! itself, for the calls in the file that declares the function.
//!
//! The rules of the checkers do not change, and they decide. Where a
//! program is refused because functions of its own file took a value, the
//! program is type-checked and move-checked again with those parameters
//! *lent*: each body is checked as if the parameter were written `&T`, and
//! each call lends the place it is given. Only a program that passes both
//! checkers that way is accepted, and that is the program that runs. So a
//! value that is really used up is refused as before: a body that returns
//! the parameter, stores it, sends it on to a function that keeps it, or
//! takes a part out of it does not check with a borrow.
//!
//! A program that is accepted without this is not looked at: it means and
//! costs what it did.
//!
//! What a function takes is part of what it promises to other files, and
//! they see only its first line, so a call in another file moves what the
//! declaration says.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::Diagnostic;
use crate::ownership::{Hand, Moves, Want};
use crate::sources::file_index;
use crate::span::{Pos, Span};
use crate::types::TypeCheck;

/// How often a program is checked again, at most. One round is what most
/// programs take, since what a function hands on is followed first; another
/// one is for what only shows once a parameter is a loan.
const MAX_ROUNDS: usize = 8;

/// The parameters that are lent, by the name the checkers have for their
/// function, with the file it is declared in.
#[derive(Clone, Default)]
pub(crate) struct Lent(HashMap<String, (usize, Vec<usize>)>);

impl Lent {
    /// Whether the function's own body has parameter `index` as a borrow.
    pub(crate) fn holds(&self, func: &str, index: usize) -> bool {
        self.0
            .get(func)
            .is_some_and(|(_, params)| params.contains(&index))
    }

    /// Whether a call at `call` lends the argument `index`: it does in the
    /// file that declares the function.
    pub(crate) fn at_call(&self, func: &str, index: usize, call: Span) -> bool {
        self.0.get(func).is_some_and(|(file, params)| {
            params.contains(&index) && file_index(call.start.line) == Some(*file)
        })
    }

    /// Write the parameters as borrows in `program`, whose functions have
    /// the names the checkers give them.
    pub(crate) fn declare(&self, program: &mut Program) {
        if self.0.is_empty() {
            return;
        }
        for item in &mut program.items {
            let Item::Function(func) = item else {
                continue;
            };
            for (at, param) in func.params.iter_mut().enumerate() {
                if self.holds(&func.name, at) {
                    param.ty = Type::Ref(Box::new(param.ty.clone()));
                }
            }
        }
    }

    fn insert(&mut self, func: &str, file: usize, index: usize) {
        let entry = self.0.entry(func.to_string()).or_insert((file, Vec::new()));
        entry.1.push(index);
    }

    fn remove(&mut self, func: &str, index: usize) {
        if let Some((_, params)) = self.0.get_mut(func) {
            params.retain(|param| index != *param);
            if params.is_empty() {
                self.0.remove(func);
            }
        }
    }
}

/// A parameter, by the name of its function and its place there.
type Param = (String, usize);

/// What is known of the program while parameters are tried.
struct Search<'p> {
    /// The functions whose parameters may be lent, by the names the
    /// checkers have for them, with the files they are declared in.
    helpers: HashMap<String, (&'p Function, usize)>,
    /// Where a function hands a parameter of its own on, whole, and the
    /// other way round.
    to: HashMap<Param, Vec<Param>>,
    from: HashMap<Param, Vec<Param>>,
    lent: Lent,
    /// Parameters that their function does not only read.
    taken: HashSet<Param>,
}

/// The program checked with the parameters lent that [`infer`] found.
pub(crate) struct Lending {
    pub(crate) typed: TypeCheck,
    pub(crate) moves: Moves,
}

/// Find the parameters to lend in `program`, whose move errors are `first`;
/// `None` when there are none. `check` runs both checkers with parameters
/// lent. The program may still have errors with them, but none where it had
/// none before.
pub(crate) fn infer(
    program: &Program,
    first: &Moves,
    check: &dyn Fn(&Lent) -> (TypeCheck, Moves),
) -> Option<Lending> {
    if first.wants.is_empty() {
        return None;
    }
    let mut search = Search::new(program, &first.hands);
    if !search.ask(&first.wants) {
        return None;
    }
    let known: HashSet<Span> = first.found.iter().map(|(d, _)| d.span).collect();
    // That a parameter is borrowed is news to a program that did not say so.
    let news = |span: Span, now: &Moves| {
        now.borrowed.contains_key(&span) && !first.borrowed.contains_key(&span)
    };
    for _ in 0..MAX_ROUNDS {
        let (typed, moves) = check(&search.lent);
        // Moves are only looked at in a program whose types are right.
        let right = typed.diagnostics.is_empty();
        let new: Vec<&Diagnostic> = if right {
            let found = moves.found.iter().map(|(d, _)| d);
            found
                .filter(|d| !known.contains(&d.span) || news(d.span, &moves))
                .collect()
        } else {
            typed.diagnostics.iter().collect()
        };
        let mut changed = false;
        for diagnostic in &new {
            // Another function would have to borrow as well: it is asked.
            let mut asked = moves.wants.iter().filter(|w| w.at == diagnostic.span);
            if right && asked.clone().next().is_some() && asked.all(|want| search.possible(want)) {
                continue;
            }
            // Otherwise the function around it does more than read, or, in
            // code around the calls, the loans are in the way: then nothing
            // is lent.
            let named = moves.borrowed.get(&diagnostic.span).filter(|_| right);
            search.give_up(diagnostic.span, named.map(String::as_str))?;
            changed = true;
        }
        let done = new.is_empty();
        changed |= right && search.ask(&moves.wants);
        if search.lent.0.is_empty() {
            return None;
        }
        if !changed {
            return done.then_some(Lending { typed, moves });
        }
    }
    None
}

impl<'p> Search<'p> {
    fn new(program: &'p Program, hands: &[Hand]) -> Search<'p> {
        let mut search = Search {
            helpers: HashMap::new(),
            to: HashMap::new(),
            from: HashMap::new(),
            lent: Lent::default(),
            taken: HashSet::new(),
        };
        for item in &program.items {
            match item {
                Item::Function(func) => search.helper(func.name.clone(), func),
                // A trait fixes the signature of its methods.
                Item::Impl(block) if block.trait_name.is_none() => {
                    for func in &block.methods {
                        search.helper(method_key(&block.type_name, &func.name), func);
                    }
                }
                _ => {}
            }
        }
        for hand in hands {
            let Some((func, _)) = search.helpers.get(&hand.func) else {
                continue;
            };
            let Some(at) = func.params.iter().position(|p| p.name == hand.param) else {
                continue;
            };
            let giver = (hand.func.clone(), at);
            let taker = (hand.to.func.clone(), hand.to.index);
            // One that cannot be lent to keeps what it is given.
            if search.lendable(&hand.to).is_none() {
                search.taken.insert(giver);
                continue;
            }
            let to = search.to.entry(giver.clone()).or_default();
            to.push(taker.clone());
            search.from.entry(taker).or_default().push(giver);
        }
        let taken: Vec<Param> = search.taken.iter().cloned().collect();
        search.take(taken);
        search
    }

    /// Note a function with a body in a file of the program. One that
    /// returns a borrow says with its signature what the borrow is of, so
    /// its parameters stay as they are written.
    fn helper(&mut self, name: String, func: &'p Function) {
        if let (Some(file), false) = (file_index(func.name_span.start.line), func.ret.is_ref()) {
            self.helpers.insert(name, (func, file));
        }
    }

    /// The file of the function, when the parameter that `want` names may
    /// be lent to by the call it is about.
    fn lendable(&self, want: &Want) -> Option<usize> {
        let (func, file) = self.helpers.get(&want.func)?;
        let param = func.params.get(want.index)?;
        let here = file_index(want.call.start.line) == Some(*file);
        (here && !param.ty.is_ref()).then_some(*file)
    }

    fn possible(&self, want: &Want) -> bool {
        self.lendable(want).is_some() && !self.taken.contains(&(want.func.clone(), want.index))
    }

    /// Lend what `wants` ask for, and what those functions hand it on to;
    /// whether anything was added. A value that something else took as well
    /// stays taken, so the others that took it are not asked.
    fn ask(&mut self, wants: &[Want]) -> bool {
        let hopeless: HashSet<Span> = wants
            .iter()
            .filter(|want| !self.possible(want))
            .map(|want| want.at)
            .collect();
        let mut next: Vec<Param> = wants
            .iter()
            .filter(|want| !hopeless.contains(&want.at))
            .map(|want| (want.func.clone(), want.index))
            .collect();
        let mut grew = false;
        while let Some(param) = next.pop() {
            let Some((_, file)) = self.helpers.get(&param.0) else {
                continue;
            };
            if self.lent.holds(&param.0, param.1) {
                continue;
            }
            self.lent.insert(&param.0, *file, param.1);
            next.extend(self.to.get(&param).into_iter().flatten().cloned());
            grew = true;
        }
        grew
    }

    /// The code at `at` does not check with the loans. Take back the
    /// parameters of the function it is in, or the one `named` there, and
    /// every parameter that is handed on to them. `None` outside of the
    /// functions that are lent to.
    fn give_up(&mut self, at: Span, named: Option<&str>) -> Option<()> {
        let place = |pos: Pos| (pos.line, pos.column);
        let name = self.lent.0.keys().find(|name| {
            self.helpers.get(name.as_str()).is_some_and(|(func, _)| {
                place(func.span.start) <= place(at.start) && place(at.end) <= place(func.span.end)
            })
        });
        let name = name?.clone();
        let params = &self.helpers[&name].0.params;
        let held = (0..params.len()).filter(|index| self.lent.holds(&name, *index));
        let one = held
            .clone()
            .filter(|index| named == Some(params[*index].name.as_str()));
        let mut lost: Vec<Param> = one.map(|index| (name.clone(), index)).collect();
        if lost.is_empty() {
            lost = held.map(|index| (name.clone(), index)).collect();
        }
        self.take(lost);
        Some(())
    }

    /// These parameters are not only read, so neither are the ones that
    /// are handed on to them.
    fn take(&mut self, mut params: Vec<Param>) {
        let mut seen = HashSet::new();
        while let Some(param) = params.pop() {
            if !seen.insert(param.clone()) {
                continue;
            }
            self.lent.remove(&param.0, param.1);
            params.extend(self.from.get(&param).into_iter().flatten().cloned());
            self.taken.insert(param);
        }
    }
}
