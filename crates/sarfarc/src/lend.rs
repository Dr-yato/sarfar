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
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::ownership::{Hand, Moves, Want};
use crate::sources::file_index;
use crate::span::{Pos, Span};
use crate::types::TypeCheck;

/// How often a program is checked again with all that is lent, at most. Once
/// is what most programs take, since what a function hands on is followed
/// first; the others are for what only shows once a parameter is a loan. A
/// program that would take more is refused as it was.
const MAX_ROUNDS: usize = 10;

/// How often it is checked to find which parameter of a function is to
/// blame. Past that all of them are.
const MAX_PROBES: usize = 6;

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
    if first.wants.is_empty() && first.hints.is_empty() {
        return None;
    }
    let mut search = Search::new(program, &first.hands);
    if !search.ask(first) {
        return None;
    }
    // An error where there was none is new, and so is one that speaks of a
    // loan where none did: the program did not say that anything is lent.
    let loan = [ErrorId::MoveOutOfBorrow, ErrorId::BorrowConflict].map(ErrorId::code);
    let old: HashSet<(&str, Span)> = first
        .found
        .iter()
        .map(|(d, _)| (d.id.as_str(), d.span))
        .collect();
    let is_new = |d: &Diagnostic| {
        let of_a_loan = loan.contains(&d.id.as_str());
        !first.spans.contains(&d.span) || of_a_loan && !old.contains(&(d.id.as_str(), d.span))
    };
    // Moves are only looked at in a program whose types are right.
    let news = |typed: &TypeCheck, moves: &Moves| -> Vec<Span> {
        if typed.diagnostics.is_empty() {
            let found = moves.found.iter().map(|(d, _)| d);
            found.filter(|d| is_new(d)).map(|d| d.span).collect()
        } else {
            typed.diagnostics.iter().map(|d| d.span).collect()
        }
    };
    let mut probes = 0;
    for _ in 0..MAX_ROUNDS {
        let (typed, moves) = check(&search.lent);
        let right = typed.diagnostics.is_empty();
        let new = news(&typed, &moves);
        let mut lost: Vec<Param> = Vec::new();
        // Functions that do more than read one of several parameters.
        let mut unclear: Vec<String> = Vec::new();
        for at in &new {
            // Another function would have to borrow as well: it is asked.
            let mut asked = moves.wants.iter().filter(|want| want.at == *at);
            if right && asked.clone().next().is_some() && asked.all(|want| search.possible(want)) {
                continue;
            }
            // Two loans of one call are in each other's way.
            let blocked = moves.blocked.iter().filter(|w| right && w.at == *at);
            let blocked = search.lent_by(blocked);
            if !blocked.is_empty() {
                lost.extend(blocked);
                continue;
            }
            // The function around it does more than read. Where there is
            // none, nothing is lent.
            let func = search.around(*at)?;
            let held = search.held(&func);
            let params = &search.helpers[&func].0.params;
            let named = moves.borrowed.get(at).filter(|_| right);
            let named = |param: &&Param| named == Some(&params[param.1].name);
            if let Some(param) = held.iter().find(named) {
                lost.push(param.clone());
            } else if held.len() == 1 {
                lost.extend(held);
            } else if !unclear.contains(&func) {
                unclear.push(func);
            }
        }
        // Which of them it is shows when each is lent alone.
        let most = unclear.iter().map(|func| search.held(func).len()).max();
        let mut guilty: Vec<Param> = Vec::new();
        for nth in 0..most.unwrap_or(0) {
            if probes == MAX_PROBES {
                let held = unclear.iter().flat_map(|func| {
                    let held = search.held(func).into_iter();
                    held.skip(nth)
                });
                guilty.extend(held);
                break;
            }
            probes += 1;
            let mut alone = search.lent.clone();
            let mut tried: Vec<Param> = Vec::new();
            for func in &unclear {
                for (at, param) in search.held(func).into_iter().enumerate() {
                    if at == nth {
                        tried.push(param);
                    } else {
                        alone.remove(&param.0, param.1);
                    }
                }
            }
            let (typed, moves) = check(&alone);
            let new = news(&typed, &moves);
            tried.retain(|param| new.iter().any(|at| search.is_in(*at, &param.0)));
            guilty.extend(tried);
        }
        for func in &unclear {
            let any = guilty.iter().any(|param| param.0 == *func);
            if !any {
                guilty.extend(search.held(func));
            }
        }
        lost.extend(guilty);
        let shrank = !lost.is_empty();
        search.take(lost);
        let grew = right && search.ask(&moves);
        if search.lent.0.is_empty() {
            return None;
        }
        if !shrank && !grew {
            return new.is_empty().then_some(Lending { typed, moves });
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
            // What another function does with it shows when it is tried: one
            // of the prelude may take a copy where it is given a loan.
            if search.lendable(&hand.to).is_none() {
                continue;
            }
            let to = search.to.entry(giver.clone()).or_default();
            to.push(taker.clone());
            search.from.entry(taker).or_default().push(giver);
        }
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

    /// Lend what the diagnostics of `moves` ask for, and what those
    /// functions hand it on to; whether anything was added. A value that
    /// something else took as well stays taken, so the others that took it
    /// are not asked.
    fn ask(&mut self, moves: &Moves) -> bool {
        let wants = &moves.wants;
        let hopeless: HashSet<Span> = wants
            .iter()
            .filter(|want| !self.possible(want))
            .map(|want| want.at)
            .collect();
        let mut next: Vec<Param> = wants
            .iter()
            .filter(|want| !hopeless.contains(&want.at))
            .chain(moves.hints.iter().filter(|hint| self.possible(hint)))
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

    /// The parameters among `asked` that are lent to where they are asked.
    fn lent_by<'w>(&self, asked: impl Iterator<Item = &'w Want>) -> Vec<Param> {
        asked
            .filter(|want| self.lent.at_call(&want.func, want.index, want.call))
            .map(|want| (want.func.clone(), want.index))
            .collect()
    }

    /// The parameters of `func` that are lent, in order.
    fn held(&self, func: &str) -> Vec<Param> {
        let params = 0..self.helpers[func].0.params.len();
        params
            .filter(|index| self.lent.holds(func, *index))
            .map(|index| (func.to_string(), index))
            .collect()
    }

    /// The function with a lent parameter that the code at `at` is in.
    fn around(&self, at: Span) -> Option<String> {
        let mut names = self.lent.0.keys();
        names.find(|name| self.is_in(at, name)).cloned()
    }

    fn is_in(&self, at: Span, func: &str) -> bool {
        let place = |pos: Pos| (pos.line, pos.column);
        self.helpers.get(func).is_some_and(|(func, _)| {
            place(func.span.start) <= place(at.start) && place(at.end) <= place(func.span.end)
        })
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
