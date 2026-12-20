//! `date` at run time (v0.73), on top of [`crate::date::Date`]. A day the
//! calendar does not have, a result outside 0001-01-01 to 9999-12-31,
//! `MonthEnd.Reject` on a day the month lacks, and a `day_count` whose end
//! is before its start all stop the program with `SFR-E0103`. Nothing
//! wraps and nothing is guessed.

use super::value::Value;
use super::{Rt, Vm};
use crate::ast::*;
use crate::date::{Date, DateError, DayCount, MonthEnd};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;

impl Vm<'_> {
    /// `error` as the diagnostic of the built-in `what`.
    fn date_error(&self, error: DateError, what: &str, span: Span) -> Box<Diagnostic> {
        let message = match error {
            DateError::OutOfRange => format!(
                "`{what}` leaves the dates SARFAR has: the result is outside 0001-01-01 to 9999-12-31"
            ),
            _ => error.message(),
        };
        self.diag(ErrorId::InvalidDate, span, message, Some(error.fix()))
    }

    pub(super) fn date_builtin(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let what = which.name();
        let value = match which {
            Builtin::Date => {
                let d = self.pop_int(span)?;
                let m = self.pop_int(span)?;
                let y = self.pop_int(span)?;
                let date = Date::from_ymd(y, m, d).map_err(|e| self.date_error(e, what, span))?;
                Value::Date(date)
            }
            Builtin::ParseDate => {
                let text = self.pop_str(span)?;
                match Date::parse(&text) {
                    Ok(date) => self.variant("Result.Ok", vec![Value::Date(date)], span)?,
                    Err(why) => self.variant("Result.Err", vec![Value::Str(why)], span)?,
                }
            }
            Builtin::IsLeapYear => {
                let y = self.pop_int(span)?;
                if !(crate::date::MIN_YEAR..=crate::date::MAX_YEAR).contains(&y) {
                    return Err(self.date_error(DateError::YearOutOfRange(y), what, span));
                }
                Value::Bool(crate::date::is_leap(y))
            }
            Builtin::Year
            | Builtin::Month
            | Builtin::Day
            | Builtin::Weekday
            | Builtin::DayOfYear
            | Builtin::DaysInMonth => {
                let d = self.pop_date(span)?;
                Value::Int(match which {
                    Builtin::Year => d.year(),
                    Builtin::Month => d.month(),
                    Builtin::Day => d.day(),
                    Builtin::Weekday => d.weekday(),
                    Builtin::DayOfYear => d.day_of_year(),
                    _ => d.days_in_month(),
                })
            }
            Builtin::StartOfMonth => Value::Date(self.pop_date(span)?.start_of_month()),
            Builtin::EndOfMonth => Value::Date(self.pop_date(span)?.end_of_month()),
            Builtin::DaysBetween => {
                let b = self.pop_date(span)?;
                let a = self.pop_date(span)?;
                Value::Int(a.days_until(b))
            }
            Builtin::MonthsBetween => {
                let rule = self.pop_month_end(span)?;
                let b = self.pop_date(span)?;
                let a = self.pop_date(span)?;
                Value::Int(a.months_between(b, rule))
            }
            Builtin::AddDays => {
                let n = self.pop_int(span)?;
                let d = self.pop_date(span)?;
                Value::Date(d.add_days(n).map_err(|e| self.date_error(e, what, span))?)
            }
            Builtin::AddMonths | Builtin::AddYears => {
                let rule = self.pop_month_end(span)?;
                let n = self.pop_int(span)?;
                let d = self.pop_date(span)?;
                let result = if which == Builtin::AddMonths {
                    d.add_months(n, rule)
                } else {
                    d.add_years(n, rule)
                };
                match result {
                    Ok(date) => Value::Date(date),
                    // `MonthEnd.Reject` on a day the month does not have.
                    Err(e @ DateError::NoSuchDay { .. }) => {
                        let clamped = if which == Builtin::AddMonths {
                            d.add_months(n, MonthEnd::Clamp)
                        } else {
                            d.add_years(n, MonthEnd::Clamp)
                        };
                        let unit = if which == Builtin::AddMonths {
                            "month"
                        } else {
                            "year"
                        };
                        let then = clamped
                            .map(|c| {
                                format!(
                                    ": {} plus {n} {unit}(s) is then {}",
                                    d.to_text(),
                                    c.to_text()
                                )
                            })
                            .unwrap_or_default();
                        return Err(self.diag(
                            ErrorId::InvalidDate,
                            span,
                            format!(
                                "`{what}` with `MonthEnd.Reject` stopped: {}",
                                e.message()
                            ),
                            Some(format!("To move to the last day of the month instead, write `MonthEnd.Clamp` in place of `MonthEnd.Reject`{then}.")),
                        ));
                    }
                    Err(e) => return Err(self.date_error(e, what, span)),
                }
            }
            Builtin::DayCount => {
                let convention = self.pop_day_count(span)?;
                let end = self.pop_date(span)?;
                let start = self.pop_date(span)?;
                if end < start {
                    return Err(self.diag(
                        ErrorId::InvalidDate,
                        span,
                        format!(
                            "`day_count` needs the start of the period first: {} is before {}",
                            end.to_text(),
                            start.to_text()
                        ),
                        Some("Pass the earlier date first: `day_count(start, end, convention)` counts the days of a period from its start to its end. For a signed count of calendar days either way, write `days_between(a, b)`.".into()),
                    ));
                }
                Value::Int(start.day_count(end, convention))
            }
            _ => return Err(self.internal(span, "not a date built-in")),
        };
        Ok(value)
    }

    pub(super) fn pop_date(&mut self, span: Span) -> Rt<Date> {
        match self.pop(span)? {
            Value::Date(d) => Ok(d),
            _ => Err(self.internal(span, "expected a date value")),
        }
    }

    /// A value of the prelude's `MonthEnd` (v0.73).
    fn pop_month_end(&mut self, span: Span) -> Rt<MonthEnd> {
        let variant = self.pop_variant("MonthEnd", span)?;
        MonthEnd::from_name(&variant)
            .ok_or_else(|| self.internal(span, "a `MonthEnd` variant the prelude does not have"))
    }

    /// A value of the prelude's `DayCount` (v0.73).
    fn pop_day_count(&mut self, span: Span) -> Rt<DayCount> {
        let variant = self.pop_variant("DayCount", span)?;
        DayCount::from_name(&variant)
            .ok_or_else(|| self.internal(span, "a `DayCount` variant the prelude does not have"))
    }

    /// `min` and `max` of two dates: the earlier and the later.
    pub(super) fn date_min_max(&mut self, which: Builtin, span: Span) -> Rt<Value> {
        let b = self.pop_date(span)?;
        let a = self.pop_date(span)?;
        Ok(Value::Date(if which == Builtin::Min {
            a.min(b)
        } else {
            a.max(b)
        }))
    }
}
