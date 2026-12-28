//! `range` values at run time (v0.58): `a..b` and `a..=b` with a step, and
//! the built-ins on them. Counting is done in `i128`, so no range near
//! `int`'s limits, and no step, overflows: a range has at most 2^64
//! numbers, and the distance between two `int`s always fits.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::Builtin;
use crate::diagnostics::ErrorId;
use crate::span::Span;

/// The most numbers `to_array` gives, as for the other built-ins that
/// build a large value (`repeated`, `split` of money).
const MAX_TO_ARRAY: u128 = 1_000_000;

/// A range: the `int`s from `start` toward `end`, `step` apart. `end` is
/// counted when `inclusive` and it is reached. A step that points away
/// from `end` gives no numbers. `step` is never 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RangeVal {
    pub(super) start: i64,
    pub(super) end: i64,
    pub(super) inclusive: bool,
    pub(super) step: i64,
}

impl RangeVal {
    /// `start..end` or `start..=end`, counting by 1.
    pub(super) fn new(start: i64, end: i64, inclusive: bool) -> RangeVal {
        RangeVal {
            start,
            end,
            inclusive,
            step: 1,
        }
    }

    /// How many numbers the range has: from 0 to 2^64.
    pub(super) fn count(&self) -> u128 {
        let (start, end, step) = (
            i128::from(self.start),
            i128::from(self.end),
            i128::from(self.step),
        );
        let span = if step > 0 {
            let last = if self.inclusive { end } else { end - 1 };
            last - start
        } else {
            let last = if self.inclusive { end } else { end + 1 };
            start - last
        };
        if span < 0 {
            0
        } else {
            // `span` fits in 65 bits and `step` is not 0.
            (span / step.abs()) as u128 + 1
        }
    }

    /// The last number counted, if there is one. It lies between `start`
    /// and `end`, so it is an `int`.
    pub(super) fn last(&self) -> Option<i64> {
        let count = self.count();
        if count == 0 {
            return None;
        }
        // `(count - 1) * |step|` is at most the distance from `start` to
        // `end`, so this cannot overflow `i128`.
        let last = i128::from(self.start) + (count as i128 - 1) * i128::from(self.step);
        i64::try_from(last).ok()
    }

    /// Whether `n` is one of the numbers.
    pub(super) fn contains(&self, n: i64) -> bool {
        let Some(last) = self.last() else {
            return false;
        };
        let (low, high) = if self.step > 0 {
            (self.start, last)
        } else {
            (last, self.start)
        };
        low <= n
            && n <= high
            && (i128::from(n) - i128::from(self.start)) % i128::from(self.step) == 0
    }

    /// As `echo` writes it, which is also how it is written in source:
    /// `0..10`, `1..=5`, `step(10..=0, -2)`.
    pub(super) fn to_text(self) -> String {
        let dots = if self.inclusive { "..=" } else { ".." };
        let plain = format!("{}{dots}{}", self.start, self.end);
        if self.step == 1 {
            plain
        } else {
            format!("step({plain}, {})", self.step)
        }
    }

    /// `r.start`, `r.end`, or `r.step`.
    pub(super) fn field(&self, name: &str) -> Option<i64> {
        match name {
            "start" => Some(self.start),
            "end" => Some(self.end),
            "step" => Some(self.step),
            _ => None,
        }
    }
}

impl Vm<'_> {
    /// `len`, `contains`, `step`, and `to_array` on a range (v0.58). The
    /// arguments are on the stack, the range first.
    pub(super) fn range_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        match which {
            Builtin::Len => {
                let range = self.pop_range(span)?;
                let count = range.count();
                match i64::try_from(count) {
                    Ok(n) => Ok(Value::Int(n)),
                    Err(_) => Err(self.diag(
                        ErrorId::Overflow,
                        span,
                        format!(
                            "`len` of `{}` is {count}, more than the largest `int`",
                            range.to_text()
                        ),
                        Some(format!(
                            "`len` gives an `int`, at most {}. Count a shorter range, or one with a larger step.",
                            i64::MAX
                        )),
                    )),
                }
            }
            Builtin::Contains => {
                let n = self.pop_int(span)?;
                let range = self.pop_range(span)?;
                Ok(Value::Bool(range.contains(n)))
            }
            Builtin::Step => {
                let step = self.pop_int(span)?;
                let range = self.pop_range(span)?;
                if step == 0 {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!(
                            "`step` of `{}` by 0: a step of 0 would never reach the end of the range",
                            range.to_text()
                        ),
                        Some(crate::types::ZERO_STEP_FIX.into()),
                    ));
                }
                Ok(Value::Range(Box::new(RangeVal { step, ..range })))
            }
            Builtin::ToArray => {
                let range = self.pop_range(span)?;
                let count = range.count();
                if count > MAX_TO_ARRAY {
                    return Err(self.diag(
                        ErrorId::InvalidArgument,
                        span,
                        format!(
                            "`to_array` of `{}` would hold {count} numbers, more than {MAX_TO_ARRAY}",
                            range.to_text()
                        ),
                        Some("Loop over the range instead, `for i in r { ... }`, which needs no array, or take a shorter range or a larger step.".into()),
                    ));
                }
                let mut items = Vec::with_capacity(count as usize);
                if let Some(last) = range.last() {
                    let mut n = range.start;
                    loop {
                        items.push(Value::Int(n));
                        if n == last {
                            break;
                        }
                        // Never past `last`, which is a whole number of
                        // steps from `start`.
                        match n.checked_add(range.step) {
                            Some(next) => n = next,
                            None => break,
                        }
                    }
                }
                Ok(Value::Array(items))
            }
            _ => Err(self.internal(span, "a built-in that takes no range")),
        }
    }

    fn pop_range(&mut self, span: Span) -> Rt<RangeVal> {
        match self.pop(span)? {
            Value::Range(range) => Ok(*range),
            _ => Err(self.internal(span, "expected a range")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RangeVal;

    fn stepped(start: i64, end: i64, inclusive: bool, step: i64) -> RangeVal {
        RangeVal {
            start,
            end,
            inclusive,
            step,
        }
    }

    fn numbers(range: RangeVal) -> Vec<i64> {
        let mut out = Vec::new();
        if let Some(last) = range.last() {
            let mut n = range.start;
            loop {
                out.push(n);
                if n == last {
                    break;
                }
                n += range.step;
            }
        }
        out
    }

    #[test]
    fn counts_and_numbers_agree() {
        for start in -6..=6 {
            for end in -6..=6 {
                for step in [-4, -3, -1, 1, 2, 5] {
                    for inclusive in [false, true] {
                        let range = stepped(start, end, inclusive, step);
                        let mut expected = Vec::new();
                        let mut n = start;
                        while (step > 0 && (n < end || inclusive && n == end))
                            || (step < 0 && (n > end || inclusive && n == end))
                        {
                            expected.push(n);
                            n += step;
                        }
                        assert_eq!(numbers(range), expected, "{range:?}");
                        assert_eq!(range.count(), expected.len() as u128, "{range:?}");
                        for n in -8..=8 {
                            assert_eq!(range.contains(n), expected.contains(&n), "{range:?} {n}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_ends_of_int_do_not_overflow() {
        let all = RangeVal::new(i64::MIN, i64::MAX, true);
        assert_eq!(all.count(), 1u128 << 64);
        assert_eq!(all.last(), Some(i64::MAX));
        assert!(all.contains(i64::MIN) && all.contains(i64::MAX));
        let huge = stepped(i64::MIN, i64::MAX, true, i64::MAX);
        assert_eq!(numbers(huge), [i64::MIN, -1, i64::MAX - 1]);
        let down = stepped(i64::MAX, i64::MIN, true, i64::MIN);
        assert_eq!(numbers(down), [i64::MAX, -1]);
        assert_eq!(stepped(0, 10, false, i64::MIN).count(), 0);
        assert_eq!(numbers(stepped(0, 0, true, i64::MIN)), [0]);
        assert_eq!(RangeVal::new(i64::MAX, i64::MAX, false).count(), 0);
        assert_eq!(
            numbers(stepped(i64::MAX - 7, i64::MAX, true, 3)),
            [i64::MAX - 7, i64::MAX - 4, i64::MAX - 1]
        );
    }

    #[test]
    fn ranges_print_as_they_are_written() {
        assert_eq!(RangeVal::new(0, 10, false).to_text(), "0..10");
        assert_eq!(RangeVal::new(-3, 3, true).to_text(), "-3..=3");
        assert_eq!(stepped(10, 0, true, -2).to_text(), "step(10..=0, -2)");
    }
}
