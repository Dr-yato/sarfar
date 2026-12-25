//! What a running program reports to its audit log (v0.79), and the
//! budgets of memory and output. The log is the interpreter's: nothing
//! the program does reaches it but through these calls.

use std::borrow::Cow;

use super::budget::{
    self, BINDING_BYTES, BLOCK_BYTES, CLOSURE_BYTES, LOOP_BYTES, MAP_NODE_BYTES, SET_NODE_BYTES,
    SLOT_BYTES, VALUE_BYTES,
};
use super::ops::{Clause, Loop, Op};
use super::slots::table_room;
use super::value::Value;
use super::{Rt, Vm};
use crate::audit::{Event, Refused};
use crate::decimal::{Dec, Rounding};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::exact::Ratio;
use crate::span::Span;

/// What an operation may allocate, known before it runs. What it leaves on
/// the operand stack has its place there (see `budget`), so only what that
/// value holds counts here.
pub(super) enum Alloc {
    /// Nothing, or only what is counted where it is done: copies
    /// (`charge`), variables, loops, and entries of maps and sets.
    None,
    /// A fixed amount.
    Fixed(u64),
    /// What the value it leaves on top of the stack holds.
    Top,
}

impl Alloc {
    pub(super) fn of(op: &Op) -> Alloc {
        match op {
            // A function value shares its function's closure, counted once.
            Op::FuncRef { .. } => Alloc::Fixed(CLOSURE_BYTES),
            Op::Str(text) => Alloc::Fixed(budget::text_bytes(text)),
            // What the parts hold was counted when they were made; only
            // their places are new (v0.79: walking them again made a loop
            // that moves a large value cost its size every time).
            Op::MakeArray(count) | Op::MakeTuple(count) => Alloc::Fixed(places(*count)),
            Op::MakeStruct { fields, .. } => Alloc::Fixed(places(fields.len())),
            Op::MakeSet(count) => Alloc::Fixed(budget::nodes(*count) * SET_NODE_BYTES),
            Op::MakeMap(count) => Alloc::Fixed(
                budget::nodes(*count) * MAP_NODE_BYTES + *count as u64 * VALUE_BYTES,
            ),
            Op::MakeClosure { count, .. } => Alloc::Fixed(CLOSURE_BYTES + places(*count)),
            // What `pop` hands back was in the array already, and so was
            // what `map_remove` and `map_insert` do: only its `Option` is
            // new. A new entry is counted where it is made.
            Op::Builtin {
                which: crate::ast::Builtin::Pop,
                ..
            } => Alloc::None,
            Op::Builtin {
                which: crate::ast::Builtin::MapRemove | crate::ast::Builtin::MapInsert,
                ..
            } => Alloc::Fixed(places(1)),
            Op::Concat { .. }
            | Op::Stringify { .. }
            | Op::Binary { .. }
            | Op::Neg { .. }
            | Op::Not { .. }
            | Op::IsVariant { .. }
            | Op::Assert { .. }
            | Op::Builtin { .. }
            // A loan: its path, as long as the loans it was made from.
            | Op::Borrow { .. }
            // What `from_json`, `to_json`, and `to_json_numbers` build.
            | Op::Json { .. }
            // And what the rows of a database become (v0.86).
            | Op::Database { .. } => Alloc::Top,
            _ => Alloc::None,
        }
    }
}

/// What a block with places for `count` values takes.
pub(super) fn places(count: usize) -> u64 {
    count as u64 * VALUE_BYTES + BLOCK_BYTES
}

/// The name a record gives the code it happened in.
fn shown_function(name: &str) -> Cow<'_, str> {
    if !name.starts_with('<') {
        return name.into();
    }
    if name == "<main>" {
        return "main".into();
    }
    if name == "<constants>" {
        return "constants".into();
    }
    if name == "<fn>" {
        return "<closure>".into();
    }
    if let Some(test) = name
        .strip_prefix("<test ")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        return format!("test \"{test}\"").into();
    }
    for prefix in ["<ensures ", "<invariant "] {
        if let Some(owner) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix('>'))
        {
            return owner.into();
        }
    }
    name.into()
}

pub(super) fn exact(d: Dec) -> Ratio {
    Ratio::from_scaled(d.coeff, d.scale)
}

impl<'a> Vm<'a> {
    pub(super) fn audited(&self) -> bool {
        self.audit.is_some()
    }

    /// The largest count of memory measured, measuring once more at the
    /// end of a run that counted.
    pub(super) fn peak(&mut self) -> u64 {
        if self.budget.on {
            let now = self.measure();
            self.budget.peak = self.budget.peak.max(now);
        }
        self.budget.peak
    }

    /// The program's own place for `span` and the name of the code it is
    /// in: out of the prelude, as a diagnostic points.
    pub(super) fn user_site(&self, span: Span) -> (Span, Cow<'a, str>) {
        let funcs: &'a [_] = self.funcs;
        let mut at = span;
        let mut index = self.frames.len().saturating_sub(1);
        while crate::prelude::in_prelude(at.start.line) && index > 0 {
            match self.frames[index].call_span {
                Some(call) => at = call,
                None => break,
            }
            index -= 1;
        }
        let name = self
            .frames
            .get(index)
            .and_then(|frame| funcs.get(frame.func))
            .map(|func| shown_function(&func.name))
            .unwrap_or_default();
        (at, name)
    }

    fn record(&mut self, span: Span, event: Event) -> Rt<()> {
        if self.audit.is_none() {
            return Ok(());
        }
        self.pre_charge(crate::audit::hashed_bytes(&event) / 16)?;
        self.put_record(span, event)
    }

    /// [`Vm::record`] without the steps of the event, which its caller
    /// charged, or which nobody can pay because the run has ended.
    pub(super) fn put_record(&mut self, span: Span, event: Event) -> Rt<()> {
        let (at, function) = self.user_site(span);
        let Some(audit) = self.audit.as_mut() else {
            return Ok(());
        };
        match audit.event(at, &function, event) {
            Ok(()) => Ok(()),
            Err(Refused::Write(err)) => Err(self.diag(
                ErrorId::AuditLog,
                at,
                format!("the audit log could not be written: {err}; the program stopped, so no event goes unrecorded"),
                Some("Write the log where there is room and the process may write: `--audit FILE` with another FILE.".into()),
            )),
            Err(Refused::Full { bytes: false, cap }) => Err(self.diag(
                ErrorId::AuditLog,
                at,
                format!("the audit log reached its cap of {cap} event records; under `--strict` an incomplete log stops the program"),
                Some(format!("Raise the cap: `--audit-max-records {}`, or for `sarfar mcp` the `audit_max_records` argument.", cap.saturating_mul(2))),
            )),
            Err(Refused::Full { bytes: true, cap }) => Err(self.diag(
                ErrorId::AuditLog,
                at,
                format!("the audit log reached its cap of {cap} bytes of event records; under `--strict` an incomplete log stops the program"),
                Some(format!("Raise the cap: `--audit-max-bytes {}`, or for `sarfar mcp` the `audit_max_bytes` argument.", cap.saturating_mul(2))),
            )),
        }
    }

    /// A rounding by `builtin`: `exact` before, `result` after.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_rounding(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: Rounding,
        named: bool,
        currency: Option<&'static str>,
        exact: Ratio,
        result: Ratio,
        shown: String,
    ) -> Rt<()> {
        self.record(
            span,
            Event::Rounding {
                builtin,
                rule: rule.name(),
                named,
                currency,
                exact,
                result,
                shown,
            },
        )
    }

    /// An operation outside money and decimals that may drop part of a
    /// number (v0.79): `int / int`, `floor`, `ceil`, `round`, `to_int`
    /// and `to_fixed` of a float, and `to_float` and `parse_float`. A
    /// record only when the result is not the exact value. Its rule is
    /// fixed: these operations take no `Rounding`.
    pub(super) fn record_lossy(
        &mut self,
        span: Span,
        builtin: &'static str,
        rule: &'static str,
        exact: Ratio,
        result: Ratio,
        shown: String,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.pre_charge(super::floats::exact_cost(exact.bits() + result.bits()))?;
        // Both are in lowest terms.
        if result == exact {
            return Ok(());
        }
        self.record(
            span,
            Event::Rounding {
                builtin,
                rule,
                named: false,
                currency: None,
                exact,
                result,
                shown,
            },
        )
    }

    pub(super) fn record_event(&mut self, span: Span, event: Event) -> Rt<()> {
        self.record(span, event)
    }

    /// A use of a capability; `allowed` is whether it went ahead.
    pub(super) fn record_capability(
        &mut self,
        span: Span,
        kind: &'static str,
        target: Option<String>,
        allowed: bool,
    ) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        self.record(
            span,
            Event::Capability {
                kind,
                target,
                allowed,
            },
        )
    }

    /// A clause that did not hold: `at` is where the diagnostic points.
    pub(super) fn audit_contract_failed(&mut self, clause: &Clause, at: Span) -> Rt<()> {
        if !self.audited() {
            return Ok(());
        }
        let (_, function) = self.user_site(at);
        let event = Event::ContractFailed {
            kind: clause.kind.word(),
            owner: clause.owner.clone(),
            clause: clause.text.clone(),
            clause_span: clause.span,
        };
        let Some(audit) = self.audit.as_mut() else {
            return Ok(());
        };
        match audit.event(at, &function, event) {
            // The contract's own diagnostic stops the program; the log
            // says the record was dropped (`truncated`, `dropped`).
            Ok(()) | Err(Refused::Full { .. }) => Ok(()),
            Err(Refused::Write(err)) => Err(self.diag(
                ErrorId::AuditLog,
                at,
                format!("the audit log could not be written: {err}"),
                Some("Write the log where there is room and the process may write: `--audit FILE` with another FILE.".into()),
            )),
        }
    }

    /// Count what the operation just run allocated, and measure when the
    /// estimate calls for it.
    pub(super) fn account(&mut self, alloc: Alloc, func: usize, ip: usize) -> Rt<()> {
        let bytes = match alloc {
            Alloc::None => 0,
            Alloc::Fixed(n) => n,
            Alloc::Top => self.stack.last().map_or(0, budget::extra),
        };
        // The room the interpreter's own lists grew by (v0.84).
        let lists = self.lists();
        self.budget.add(bytes + (lists - self.counted_lists));
        self.counted_lists = lists;
        if self.budget.due(0) {
            self.measure_now(func, ip)?;
        }
        #[cfg(debug_assertions)]
        self.verify_estimate();
        Ok(())
    }

    /// A variable bound: its name, its slot, and the place of its value
    /// (what the value holds was counted where it was made).
    pub(super) fn account_binding(&mut self, name: u32, slots_added: usize) {
        let name = self.var_names[name as usize].len() as u64;
        self.budget
            .add(VALUE_BYTES + BINDING_BYTES + slots_added as u64 * SLOT_BYTES + name);
    }

    /// Start `state` in the running frame: the loop's place in the frame's
    /// list, when that must grow, and its names count (v0.84: at once, not
    /// at the next count).
    pub(super) fn push_loop(&mut self, state: Loop) {
        let bytes = if self.budget.on {
            budget::loop_names(&state, self.var_names)
        } else {
            0
        };
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        self.loops.push(state);
        let room = frame.loops.room;
        if self.loops.len() - frame.loops.base as usize > room as usize {
            frame.loops.room = (room * 2).max(4);
        }
        let grown = u64::from(frame.loops.room - room);
        self.budget.add(bytes + grown * LOOP_BYTES);
    }

    /// End the innermost loop of the running frame. What a `for` loop held
    /// goes with it.
    #[inline(always)]
    pub(super) fn pop_loop(&mut self) {
        let Some(state) = self.loops.pop() else {
            return;
        };
        if self.budget.on {
            let held = match &state {
                Loop::For { items, keys, .. } => items.len() + keys.as_ref().map_or(0, Vec::len),
                Loop::ForLoan { keys, .. } => keys.as_ref().map_or(0, Vec::len),
                _ => 0,
            };
            self.budget
                .free(budget::loop_names(&state, self.var_names) + held as u64 * VALUE_BYTES);
        }
    }

    /// Take the variables from `slot` on and the scopes from `scope` on out
    /// of the estimate, before they go (v0.84).
    #[inline(always)]
    pub(super) fn uncount(&mut self, slot: usize, scope: usize) {
        if self.budget.on {
            self.uncount_scopes(slot, scope);
        }
    }

    fn uncount_scopes(&mut self, slot: usize, scope: usize) {
        let mut bytes = 0u64;
        for slot in self.slots.iter().skip(slot).filter(|slot| slot.bound) {
            bytes += BINDING_BYTES + self.var_names[slot.name as usize].len() as u64;
            if let Some(value) = &slot.value {
                bytes += VALUE_BYTES + budget::least_extra(value);
            }
        }
        for scope in self.scopes.iter().skip(scope) {
            bytes += table_room(scope.bound) as u64 * SLOT_BYTES;
        }
        self.budget.free(bytes);
    }

    /// Measure everything; above the limit, stop.
    fn measure_now(&mut self, func: usize, ip: usize) -> Rt<()> {
        // Measuring is the interpreter's work, not the program's: it costs
        // no steps, so a memory limit never moves a step limit's stop.
        let total = self.count_again();
        if total <= self.budget.limit {
            return Ok(());
        }
        // The operation's own place, or the last one before it that has
        // one.
        // Else the call that entered the code (limits: a stop in a
        // closure whose first ops have no place pointed at 1:1).
        let span = self
            .funcs
            .get(func)
            .and_then(|f| f.code.get(..=ip))
            .and_then(|code| code.iter().rev().find_map(Op::span))
            .or_else(|| self.frames.iter().rev().find_map(|frame| frame.call_span))
            .unwrap_or(Span::point(1, 1));
        Err(self.memory_refused(span, total, ""))
    }

    /// Before a built-in builds a result of `bytes` from its arguments,
    /// which are still on the stack: stop if the result would pass the
    /// limit, before the host makes it.
    pub(super) fn reserve(&mut self, bytes: u64, builtin: &str, span: Span) -> Rt<()> {
        if !self.budget.limited() || !self.budget.due(bytes) {
            return Ok(());
        }
        // The arguments are still held while the result is built.
        let measured = self.count_again();
        let total = measured.saturating_add(bytes);
        if total <= self.budget.limit {
            return Ok(());
        }
        self.budget.peak = self.budget.peak.max(total);
        Err(self.memory_refused(span, total, builtin))
    }

    fn memory_refused(&self, span: Span, total: u64, builtin: &str) -> Box<Diagnostic> {
        let limit = self.budget.limit;
        let at = self.user_span(span);
        let what = if builtin.is_empty() {
            String::new()
        } else if builtin.contains(' ') {
            format!(" building {builtin}")
        } else {
            format!(" building the result of `{builtin}`")
        };
        let fix = match self.io.interface() {
            crate::Interface::Mcp => format!(
                "Use less memory, or raise the limit: `\"max_memory\": {}` in the tool call doubles it.",
                limit.saturating_mul(2)
            ),
            crate::Interface::Cli if self.in_test => format!(
                "Use less memory, or raise the limit: `sarfar test --max-memory {}` doubles it.",
                limit.saturating_mul(2)
            ),
            crate::Interface::Cli => format!(
                "Use less memory, or raise the limit: `sarfar {} --max-memory {}` doubles it.",
                self.io.command(),
                limit.saturating_mul(2)
            ),
        };
        self.diag(
            ErrorId::MemoryLimit,
            at,
            format!(
                "the program's values would take {total} bytes{what}, over the memory limit of {limit} bytes"
            ),
            Some(fix),
        )
    }

    /// Program output (`echo`, `print`) and files written count against
    /// the output cap (v0.79); a write that would pass it is not made.
    pub(super) fn reserve_output(&mut self, bytes: u64, what: &str, span: Span) -> Rt<()> {
        let total = self.output_used.saturating_add(bytes);
        if total > self.max_output {
            let limit = self.max_output;
            let at = self.user_span(span);
            let fix = match self.io.interface() {
                crate::Interface::Mcp => format!(
                    "Write less, or raise the cap: `\"max_output\": {}` in the tool call doubles it.",
                    limit.saturating_mul(2)
                ),
                crate::Interface::Cli if self.in_test => format!(
                    "Write less, or raise the cap: `sarfar test --max-output {}` doubles it.",
                    limit.saturating_mul(2)
                ),
                crate::Interface::Cli => format!(
                "Write less, or raise the cap: `sarfar {} --max-output {}` doubles it.",
                self.io.command(),
                limit.saturating_mul(2)
                ),
            };
            return Err(self.diag(
                ErrorId::OutputLimit,
                at,
                format!(
                    "`{what}` would bring the program's output to {total} bytes, over the output cap of {limit} bytes; nothing of it was written"
                ),
                Some(fix),
            ));
        }
        self.output_used = total;
        Ok(())
    }

    /// The text `echo`, `print`, `to_string`, and interpolation make of
    /// `value` (v0.79). Under a limit its length is worked out first,
    /// without building it, and charged: a step per 1,024 bytes, its bytes
    /// against the memory limit, and, for output (`output` names the
    /// built-in), against the output cap. A text over a limit is never
    /// built.
    pub(super) fn shown_text(
        &mut self,
        value: &Value,
        what: &str,
        output: bool,
        span: Span,
    ) -> Rt<String> {
        // A value that holds a secret is never shown (v0.76, secrets):
        // refused before anything is sized or built.
        if super::value::holds_secret(value) {
            let shown = match what {
                "echo" => "`echo`",
                "print" => "`print`",
                "to_string" => "`to_string`",
                _ => "interpolation",
            };
            return Err(self.secret_shown(shown, span));
        }
        let output_capped = output && self.max_output != u64::MAX;
        if self.limited() || self.budget.limited() || output_capped {
            let len = super::value::display_len(value, false);
            if output_capped && self.output_used.saturating_add(len) > self.max_output {
                // Refused with the cap's own diagnostic; nothing is written.
                return self.reserve_output(len, what, span).map(|()| String::new());
            }
            self.pre_charge(len / 1024)?;
            if self.budget.limited() {
                self.reserve(text_size(len), what, span)?;
            }
        }
        Ok(super::value::display_value(value))
    }

    /// Whether a value of `bytes` more would be counted at all.
    pub(super) fn counting(&self) -> bool {
        self.budget.on
    }
}

/// What each `write_file` costs against the output cap besides its text
/// (v0.79): an empty file is not free.
pub(super) const FILE_COST: u64 = 1024;

/// What a string of `len` bytes takes.
pub(super) fn text_size(len: u64) -> u64 {
    VALUE_BYTES.saturating_add(len).saturating_add(BLOCK_BYTES)
}

/// What an array of `n` strings with `bytes` text in all takes.
pub(super) fn texts_size(n: u64, bytes: u64) -> u64 {
    (VALUE_BYTES + BLOCK_BYTES)
        .saturating_add(n.saturating_mul(VALUE_BYTES + BLOCK_BYTES))
        .saturating_add(bytes)
}

impl Vm<'_> {
    /// Argument `i` of the `argc` on top of the stack, through a loan.
    fn arg(&self, argc: usize, i: usize) -> Option<&Value> {
        let at = self.stack.len().checked_sub(argc)? + i;
        match self.stack.get(at)? {
            Value::Ref { slot, path, .. } => self.value_at(*slot, path),
            other => Some(other),
        }
    }

    /// The steps a built-in costs for what it reads through a loan
    /// (v0.79): one per element, nested ones included, or per 1,024 bytes
    /// of text. A value passed by copy was charged when it was copied;
    /// built-ins that touch one element of a loan (`push`, `pop`, a map's
    /// or set's lookups) cost nothing more but the loan's path.
    pub(super) fn loan_weight(&self, which: crate::ast::Builtin, argc: usize) -> u64 {
        // Every loan follows its path to its value, a step per 16 steps of
        // it (v0.79, second review), whatever the built-in does then.
        let base = self.stack.len().saturating_sub(argc);
        let paths: u64 = self.stack[base..]
            .iter()
            .map(|value| match value {
                Value::Ref { path, .. } => super::memory::path_cost(path),
                _ => 0,
            })
            .sum();
        paths.saturating_add(self.reads(which, argc))
    }

    /// The steps a built-in that reads its texts character by character
    /// costs besides the copy of them (limits): one per 256 bytes, by copy
    /// or by loan. Parsing a number, testing characters, changing case,
    /// trimming, and searching cost up to 50 times a normal step per step
    /// charged by the copy alone.
    pub(super) fn text_read_weight(&self, which: crate::ast::Builtin, argc: usize) -> u64 {
        use crate::ast::Builtin;
        let reads = matches!(
            which,
            Builtin::ParseInt
                | Builtin::ParseFloat
                | Builtin::ParseDecimal
                | Builtin::ParseMoney
                | Builtin::ParseIntBase
                | Builtin::ParseDate
                | Builtin::IsDigit
                | Builtin::IsAlpha
                | Builtin::IsSpace
                | Builtin::Upper
                | Builtin::Lower
                | Builtin::Trim
                | Builtin::TrimStart
                | Builtin::TrimEnd
                | Builtin::Slice
                | Builtin::Find
                | Builtin::LastFind
                | Builtin::Contains
                | Builtin::Words
                | Builtin::Lines
                | Builtin::Split
                | Builtin::Replace
                | Builtin::Chars
                | Builtin::StartsWith
                | Builtin::EndsWith
                | Builtin::StripPrefix
                | Builtin::StripSuffix
                | Builtin::CharCode
                | Builtin::Len
        );
        if !reads {
            return 0;
        }
        (0..argc)
            .map(|i| match self.arg(argc, i) {
                Some(Value::Str(text)) => text.len() as u64 / 256,
                _ => 0,
            })
            .sum()
    }

    /// [`Vm::loan_weight`] but for the paths of the loans.
    fn reads(&self, which: crate::ast::Builtin, argc: usize) -> u64 {
        use crate::ast::Builtin;
        // `len` of an array is known; of a text, its characters are
        // counted, a step per 1,024 bytes when it is lent (v0.79).
        if which == Builtin::Len {
            let lent = matches!(self.stack.last(), Some(Value::Ref { .. }));
            return match self.arg(argc, 0) {
                Some(Value::Str(text)) if lent => (text.len() / 1024) as u64,
                _ => 0,
            };
        }
        if matches!(
            which,
            Builtin::Push
                | Builtin::Pop
                | Builtin::MapInsert
                | Builtin::MapRemove
                | Builtin::MapGet
                | Builtin::MapHas
                | Builtin::MapLen
                | Builtin::SetInsert
                | Builtin::SetRemove
                | Builtin::SetHas
                | Builtin::SetLen
                // These count what they read themselves, after.
                | Builtin::SetUnion
                | Builtin::SetIntersection
                | Builtin::SetDifference
        ) {
            return 0;
        }
        // `sort` and `reverse` count every element they move, loaned or
        // not (v0.40), before they move it (v0.79).
        let any = matches!(which, Builtin::Sort | Builtin::Reverse);
        let base = self.stack.len().saturating_sub(argc);
        let mut total = 0u64;
        for i in 0..argc {
            if !any && !matches!(self.stack.get(base + i), Some(Value::Ref { .. })) {
                continue;
            }
            // What is inside the elements counts too (v0.79): `contains`
            // of a list of lists compares every inner element, and a
            // list of long texts every byte.
            total = total.saturating_add(self.arg(argc, i).map_or(0, super::value::weight));
        }
        total
    }

    /// The exact size of what a built-in that can build much from little
    /// will return, worked out from its arguments before it runs (v0.79),
    /// and the steps it costs: one per element and per 1,024 bytes of
    /// text, as [`super::value::weight`] counts the result. `repeated`,
    /// `chars`, `replace`, `join`, `split` of a text, `lines`, `words`,
    /// `pad_start`, `pad_end`, `pad_center`, and `to_array`. `None` for
    /// every other built-in, whose result is counted after it runs.
    pub(super) fn result_size(
        &self,
        which: crate::ast::Builtin,
        argc: usize,
    ) -> Option<(u64, u64)> {
        use crate::ast::Builtin;
        let text = |i: usize| match self.arg(argc, i) {
            Some(Value::Str(text)) => Some(text.as_str()),
            _ => None,
        };
        let one_text = |len: u64| Some((text_size(len), len / 1024));
        let texts =
            |n: u64, bytes: u64| Some((texts_size(n, bytes), n.saturating_add(bytes / 1024)));
        match which {
            Builtin::Repeated if argc == 2 => {
                let Some(Value::Int(n)) = self.arg(argc, 1) else {
                    return None;
                };
                let n = u64::try_from(*n).ok()?;
                // Past its own cap, `repeated` refuses with its own error.
                if (text(0)?.chars().count() as u64).saturating_mul(n)
                    > super::text::MAX_BUILT as u64
                {
                    return None;
                }
                one_text((text(0)?.len() as u64).saturating_mul(n))
            }
            Builtin::PadStart | Builtin::PadEnd | Builtin::PadCenter if argc >= 2 => {
                let Some(Value::Int(width)) = self.arg(argc, 1) else {
                    return None;
                };
                let width = u64::try_from(*width).unwrap_or(0);
                if width > super::text::MAX_BUILT as u64 {
                    return None;
                }
                let fill = if argc == 3 {
                    text(2)?.len().max(1) as u64
                } else {
                    1
                };
                let whole = text(0)?;
                let have = whole.chars().count() as u64;
                one_text(
                    (whole.len() as u64)
                        .saturating_add(width.saturating_sub(have).saturating_mul(fill)),
                )
            }
            Builtin::Chars if argc == 1 => {
                // One character a part: no part reaches 1,024 bytes.
                let text = text(0)?;
                let n = text.chars().count() as u64;
                Some((texts_size(n, text.len() as u64), n))
            }
            Builtin::Replace if argc == 3 => {
                let (whole, from, to) = (text(0)?, text(1)?, text(2)?);
                if from.is_empty() {
                    return None;
                }
                let matches = whole.matches(from).count() as u64;
                let len = (whole.len() as u64)
                    .saturating_sub(matches.saturating_mul(from.len() as u64))
                    .saturating_add(matches.saturating_mul(to.len() as u64));
                // Each match is a piece of work of its own (v0.79, second
                // review: a megabyte of one-character matches cost 150
                // times a normal step per step charged by bytes alone).
                Some((text_size(len), len / 1024 + matches / 8))
            }
            Builtin::Join if argc == 2 => {
                let Some(Value::Array(items)) = self.arg(argc, 0) else {
                    return None;
                };
                let sep = text(1)?.len() as u64;
                let mut len = sep.saturating_mul(items.len().saturating_sub(1) as u64);
                for item in items {
                    if let Value::Str(part) = item {
                        len = len.saturating_add(part.len() as u64);
                    }
                }
                one_text(len)
            }
            Builtin::Split if argc == 2 => {
                let (whole, sep) = (text(0)?, text(1)?);
                if sep.is_empty() {
                    return None;
                }
                let matches = whole.matches(sep).count() as u64;
                let bytes = (whole.len() as u64).saturating_sub(matches * sep.len() as u64);
                texts(matches + 1, bytes)
            }
            // A line per `\n`, and one after the last unless the text
            // ends there; at most the text's bytes.
            Builtin::Lines if argc == 1 => {
                let whole = text(0)?;
                let breaks = whole.bytes().filter(|&b| b == b'\n').count() as u64;
                let n = if whole.is_empty() {
                    0
                } else {
                    breaks + u64::from(!whole.ends_with('\n'))
                };
                texts(n, whole.len() as u64)
            }
            Builtin::Words if argc == 1 => {
                let whole = text(0)?;
                let n = whole.split_whitespace().count() as u64;
                texts(n, whole.len() as u64)
            }
            Builtin::ToArray if argc == 1 => {
                let Some(Value::Range(range)) = self.arg(argc, 0) else {
                    return None;
                };
                let count = u64::try_from(range.count()).unwrap_or(u64::MAX);
                texts(count, 0)
            }
            _ => None,
        }
    }
}
