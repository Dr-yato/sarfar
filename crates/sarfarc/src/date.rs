//! `date` (v0.73): a calendar day of the proleptic Gregorian calendar,
//! from 0001-01-01 to 9999-12-31, the range of Python's `datetime.date`.
//! A value is its ordinal, the number of the day counted from 0001-01-01 as
//! day 1, as Python's `date.toordinal()` counts, so comparing, adding days,
//! and counting days are integer operations, and every result is checked
//! against the range. Nothing here guesses: a day the month does not have
//! is an error unless the caller says [`MonthEnd::Clamp`], and the 30/360
//! day counts follow the ISDA 2006 Definitions, section 4.16.

/// The first and the last year a `date` can have.
pub const MIN_YEAR: i64 = 1;
pub const MAX_YEAR: i64 = 9999;

/// The ordinal of 9999-12-31.
const MAX_ORDINAL: i64 = 3_652_059;

/// A calendar day. Ordered and compared by its ordinal, which is the order
/// of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(i32);

/// Why a date could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateError {
    /// A month outside 1 to 12.
    NoSuchMonth(i64),
    /// A year outside 1 to 9999.
    YearOutOfRange(i64),
    /// A day the month does not have: the year, the month, the day, and
    /// how many days the month has.
    NoSuchDay {
        year: i64,
        month: i64,
        day: i64,
        days: i64,
    },
    /// Arithmetic that leaves 0001-01-01 to 9999-12-31.
    OutOfRange,
}

impl DateError {
    /// One sentence, without the operation.
    pub fn message(&self) -> String {
        match self {
            DateError::NoSuchMonth(m) => format!("a month is from 1 to 12, found {m}"),
            DateError::YearOutOfRange(y) => format!("a year is from 1 to 9999, found {y}"),
            DateError::NoSuchDay {
                year,
                month,
                day,
                days,
            } if *day < 1 => format!(
                "a day of the month is from 1 to {days} in {} {year}, found {day}",
                month_name(*month)
            ),
            DateError::NoSuchDay {
                year,
                month,
                day,
                days,
            } => format!(
                "{year:04}-{month:02}-{day:02} is not a date: {} {year} has {days} days",
                month_name(*month)
            ),
            DateError::OutOfRange => {
                "the result is outside the dates SARFAR has, 0001-01-01 to 9999-12-31".to_string()
            }
        }
    }
}

impl DateError {
    /// The suggested fix: the call to write instead, where there is one.
    pub fn fix(&self) -> String {
        match self {
            DateError::NoSuchMonth(_) => {
                "Pass a month from 1 to 12: January is 1 and December is 12.".to_string()
            }
            DateError::YearOutOfRange(_) => "Pass a year from 1 to 9999.".to_string(),
            DateError::NoSuchDay {
                year,
                month,
                day,
                days,
            } if *day < 1 => format!(
                "Pass a day from 1 to {days}, such as `date({year}, {month}, 1)` for the first."
            ),
            DateError::NoSuchDay {
                year, month, days, ..
            } => format!(
                "{} {year} has {days} days: for its last day, write `date({year}, {month}, {days})` or `end_of_month(date({year}, {month}, 1))`. A date that comes from input is checked with `parse_date(s)`, which returns a `Result` instead of stopping.",
                month_name(*month)
            ),
            DateError::OutOfRange => "Dates run from 0001-01-01 to 9999-12-31. Check the number of days, months, or years added: it is not the one meant.".to_string(),
        }
    }
}

/// The English name of month `m`, 1 to 12.
pub fn month_name(m: i64) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    usize::try_from(m - 1)
        .ok()
        .and_then(|i| NAMES.get(i))
        .copied()
        .unwrap_or("?")
}

/// What `add_months` and `add_years` do when the day they land on does not
/// exist, as 31 January plus one month (v0.73). The prelude's `MonthEnd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonthEnd {
    /// Move to the last day of the month: 2026-01-31 plus one month is
    /// 2026-02-28.
    Clamp,
    /// Stop the program.
    Reject,
}

impl MonthEnd {
    /// Every rule, in the order the prelude declares them.
    pub const ALL: [MonthEnd; 2] = [MonthEnd::Clamp, MonthEnd::Reject];

    /// The variant's name in the prelude.
    pub fn name(self) -> &'static str {
        match self {
            MonthEnd::Clamp => "Clamp",
            MonthEnd::Reject => "Reject",
        }
    }

    pub fn from_name(name: &str) -> Option<MonthEnd> {
        MonthEnd::ALL.into_iter().find(|r| r.name() == name)
    }
}

/// How `day_count` counts the days of an interest period (v0.73). The
/// prelude's `DayCount`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayCount {
    /// The calendar days, as `days_between`.
    Actual,
    /// 30E/360, "Eurobond Basis" (ISDA 2006, 4.16(g)): a day 31 counts as
    /// 30, at either end.
    Thirty360European,
    /// 30/360, "Bond Basis" (ISDA 2006, 4.16(f)): a first day 31 counts as
    /// 30, and a last day 31 counts as 30 when the first day is then 30.
    /// No rule for the end of February.
    Thirty360BondBasis,
    /// 30/360 US, of the SIA's Standard Securities Calculation Methods
    /// (1993), with its end-of-February rules, in this order: when both
    /// days are the last day of February, the last day counts as 30; when
    /// the first day is the last day of February, it counts as 30; a last
    /// day 31 counts as 30 when the first day is then 30 or 31; a first day
    /// 31 counts as 30.
    Thirty360US,
}

impl DayCount {
    /// Every convention, in the order the prelude declares them.
    pub const ALL: [DayCount; 4] = [
        DayCount::Actual,
        DayCount::Thirty360European,
        DayCount::Thirty360BondBasis,
        DayCount::Thirty360US,
    ];

    /// The variant's name in the prelude.
    pub fn name(self) -> &'static str {
        match self {
            DayCount::Actual => "Actual",
            DayCount::Thirty360European => "Thirty360European",
            DayCount::Thirty360BondBasis => "Thirty360BondBasis",
            DayCount::Thirty360US => "Thirty360US",
        }
    }

    pub fn from_name(name: &str) -> Option<DayCount> {
        DayCount::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// True for a leap year of the Gregorian calendar: divisible by 4, and not
/// by 100 unless by 400.
pub fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// The days of month `month` (1 to 12) of `year`.
pub fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days of the year before month `month`.
fn days_before_month(year: i64, month: i64) -> i64 {
    (1..month).map(|m| month_days(year, m)).sum()
}

/// The days before 1 January of `year`, counted from 0001-01-01.
fn days_before_year(year: i64) -> i64 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400
}

fn check_year(year: i64) -> Result<(), DateError> {
    if (MIN_YEAR..=MAX_YEAR).contains(&year) {
        Ok(())
    } else {
        Err(DateError::YearOutOfRange(year))
    }
}

impl Date {
    /// The date `year`-`month`-`day`, if the calendar has it.
    pub fn from_ymd(year: i64, month: i64, day: i64) -> Result<Date, DateError> {
        check_year(year)?;
        if !(1..=12).contains(&month) {
            return Err(DateError::NoSuchMonth(month));
        }
        let days = month_days(year, month);
        if !(1..=days).contains(&day) {
            return Err(DateError::NoSuchDay {
                year,
                month,
                day,
                days,
            });
        }
        let ordinal = days_before_year(year) + days_before_month(year, month) + day;
        Ok(Date(ordinal as i32))
    }

    /// The date with this ordinal, 1 for 0001-01-01.
    pub fn from_ordinal(ordinal: i64) -> Result<Date, DateError> {
        if (1..=MAX_ORDINAL).contains(&ordinal) {
            Ok(Date(ordinal as i32))
        } else {
            Err(DateError::OutOfRange)
        }
    }

    /// The day's number counted from 0001-01-01 as 1, as Python's
    /// `date.toordinal()`.
    pub fn ordinal(self) -> i64 {
        i64::from(self.0)
    }

    /// Year, month, and day.
    pub fn ymd(self) -> (i64, i64, i64) {
        let n = self.ordinal();
        // The year: a first guess from the average year, corrected by at
        // most one either way.
        let mut year = (n * 400) / 146_097 + 1;
        while days_before_year(year) >= n {
            year -= 1;
        }
        while days_before_year(year + 1) < n {
            year += 1;
        }
        let mut rest = n - days_before_year(year);
        let mut month = 1;
        while rest > month_days(year, month) {
            rest -= month_days(year, month);
            month += 1;
        }
        (year, month, rest)
    }

    pub fn year(self) -> i64 {
        self.ymd().0
    }

    pub fn month(self) -> i64 {
        self.ymd().1
    }

    pub fn day(self) -> i64 {
        self.ymd().2
    }

    /// 1 for Monday to 7 for Sunday, as ISO 8601 and Python's
    /// `isoweekday()` number them. 0001-01-01 was a Monday.
    pub fn weekday(self) -> i64 {
        (self.ordinal() - 1) % 7 + 1
    }

    /// 1 for 1 January.
    pub fn day_of_year(self) -> i64 {
        self.ordinal() - days_before_year(self.year())
    }

    /// The days of this date's month.
    pub fn days_in_month(self) -> i64 {
        let (y, m, _) = self.ymd();
        month_days(y, m)
    }

    pub fn start_of_month(self) -> Date {
        let (y, m, _) = self.ymd();
        Date::from_ymd(y, m, 1).expect("the first of a month exists")
    }

    pub fn end_of_month(self) -> Date {
        let (y, m, _) = self.ymd();
        Date::from_ymd(y, m, month_days(y, m)).expect("the last day of a month exists")
    }

    /// `n` calendar days later, or earlier for a negative `n`.
    pub fn add_days(self, n: i64) -> Result<Date, DateError> {
        let ordinal = self.ordinal().checked_add(n).ok_or(DateError::OutOfRange)?;
        Date::from_ordinal(ordinal)
    }

    /// The calendar days from `self` to `later`: negative when `later` is
    /// earlier.
    pub fn days_until(self, later: Date) -> i64 {
        later.ordinal() - self.ordinal()
    }

    /// `n` months later, or earlier for a negative `n`, on the same day of
    /// the month. When that month is too short, `rule` says what happens:
    /// [`MonthEnd::Clamp`] takes its last day, and [`MonthEnd::Reject`]
    /// returns [`DateError::NoSuchDay`].
    pub fn add_months(self, n: i64, rule: MonthEnd) -> Result<Date, DateError> {
        let (y, m, d) = self.ymd();
        let index = (y * 12 + (m - 1))
            .checked_add(n)
            .ok_or(DateError::OutOfRange)?;
        let year = index.div_euclid(12);
        let month = index.rem_euclid(12) + 1;
        if !(MIN_YEAR..=MAX_YEAR).contains(&year) {
            return Err(DateError::OutOfRange);
        }
        let days = month_days(year, month);
        let day = match rule {
            MonthEnd::Clamp => d.min(days),
            MonthEnd::Reject => d,
        };
        Date::from_ymd(year, month, day)
    }

    /// `n` years later: `add_months` of `12 * n` months, so 29 February
    /// follows `rule` in a year that has none.
    pub fn add_years(self, n: i64, rule: MonthEnd) -> Result<Date, DateError> {
        let months = n.checked_mul(12).ok_or(DateError::OutOfRange)?;
        self.add_months(months, rule)
    }

    /// The whole months from `self` to `later`. Counting from `self`, a
    /// month is whole when `later`'s day of the month is at least
    /// `self`'s: 2026-01-15 to 2026-02-15 is 1, to 2026-02-14 is 0, and
    /// 2026-01-31 to 2026-02-28 is 0. Negative when `later` is earlier,
    /// with the same count as the other way round, so
    /// `months_between(a, b) == -months_between(b, a)`.
    /// The whole months from `self` to `later` under `rule` (v0.73), the
    /// count negated when `later` is the earlier date: with `Clamp`, the
    /// largest `n` such that `add_months(self, n, Clamp)` is not after
    /// `later`; with `Reject`, [`Date::months_until`].
    pub fn months_between(self, later: Date, rule: MonthEnd) -> i64 {
        if later < self {
            return -later.months_between(self, rule);
        }
        match rule {
            MonthEnd::Reject => self.months_until(later),
            MonthEnd::Clamp => {
                let (y1, m1, _) = self.ymd();
                let (y2, m2, _) = later.ymd();
                let months = (y2 * 12 + m2) - (y1 * 12 + m1);
                // `months` lands in `later`'s month, which is in range.
                match self.add_months(months, MonthEnd::Clamp) {
                    Ok(landed) if landed <= later => months,
                    _ => months - 1,
                }
            }
        }
    }

    /// The whole months from `self` to `later` by the day of the month:
    /// `later`'s day must reach `self`'s, even when `self`'s day does not
    /// exist in `later`'s month. Negated when `later` is the earlier date.
    pub fn months_until(self, later: Date) -> i64 {
        if later < self {
            return -later.months_until(self);
        }
        let (y1, m1, d1) = self.ymd();
        let (y2, m2, d2) = later.ymd();
        let months = (y2 * 12 + m2) - (y1 * 12 + m1);
        if d2 < d1 {
            months - 1
        } else {
            months
        }
    }

    /// The days from `self` to `end` under `convention`. `end` must not be
    /// earlier than `self`; the caller reports that.
    pub fn day_count(self, end: Date, convention: DayCount) -> i64 {
        let (y1, m1, d1) = self.ymd();
        let (y2, m2, d2) = end.ymd();
        let (d1, d2) = match convention {
            DayCount::Actual => return self.days_until(end),
            DayCount::Thirty360European => (d1.min(30), d2.min(30)),
            DayCount::Thirty360BondBasis => {
                let d1 = d1.min(30);
                let d2 = if d2 == 31 && d1 == 30 { 30 } else { d2 };
                (d1, d2)
            }
            DayCount::Thirty360US => {
                let feb_end = |d: Date, day: i64| d.month() == 2 && day == d.days_in_month();
                let (mut d1, mut d2) = (d1, d2);
                if feb_end(self, d1) && feb_end(end, d2) {
                    d2 = 30;
                }
                if feb_end(self, d1) {
                    d1 = 30;
                }
                if d2 == 31 && d1 >= 30 {
                    d2 = 30;
                }
                if d1 == 31 {
                    d1 = 30;
                }
                (d1, d2)
            }
        };
        360 * (y2 - y1) + 30 * (m2 - m1) + (d2 - d1)
    }

    /// Strict `YYYY-MM-DD`: four digits, `-`, two digits, `-`, two digits,
    /// nothing before or after, and a day the calendar has.
    pub fn parse(text: &str) -> Result<Date, String> {
        let bytes = text.as_bytes();
        let shape = bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
        if !shape {
            return Err(format!(
                "`{text}` is not a date: write it as YYYY-MM-DD, such as 2026-12-15"
            ));
        }
        let number = |range: std::ops::Range<usize>| -> i64 {
            text[range].parse().expect("checked to be ASCII digits")
        };
        Date::from_ymd(number(0..4), number(5..7), number(8..10)).map_err(|e| match e {
            DateError::NoSuchDay {
                year,
                month,
                day,
                days,
            } if day >= 1 => format!(
                "`{text}` is not a date: {} {year} has {days} days",
                month_name(month)
            ),
            other => format!("`{text}` is not a date: {}", other.message()),
        })
    }

    /// ISO 8601: `2026-12-15`.
    pub fn to_text(self) -> String {
        let (y, m, d) = self.ymd();
        format!("{y:04}-{m:02}-{d:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_round_trips_through_its_ordinal() {
        let mut expected = 1;
        for year in [1, 2, 3, 4, 99, 100, 400, 1600, 1900, 2000, 2024, 2100, 9999] {
            for month in 1..=12 {
                for day in 1..=month_days(year, month) {
                    let date = Date::from_ymd(year, month, day).unwrap();
                    assert_eq!(date.ymd(), (year, month, day));
                    if year == 1 {
                        assert_eq!(date.ordinal(), expected);
                        expected += 1;
                    }
                }
            }
        }
        assert_eq!(Date::from_ymd(9999, 12, 31).unwrap().ordinal(), MAX_ORDINAL);
        assert_eq!(Date::from_ymd(2026, 12, 15).unwrap().ordinal(), 739_965);
        assert_eq!(Date::from_ordinal(0), Err(DateError::OutOfRange));
        assert_eq!(
            Date::from_ordinal(MAX_ORDINAL + 1),
            Err(DateError::OutOfRange)
        );
    }

    #[test]
    fn months_between_with_clamp_undoes_add_months_with_clamp() {
        let mut a = Date::from_ymd(1999, 1, 1).unwrap();
        let last = Date::from_ymd(2001, 12, 31).unwrap();
        while a <= last {
            for n in 0..=60 {
                let b = a.add_months(n, MonthEnd::Clamp).unwrap();
                assert_eq!(a.months_between(b, MonthEnd::Clamp), n, "{a:?} {n}");
                assert_eq!(b.months_between(a, MonthEnd::Clamp), -n, "{a:?} {n}");
                // The largest such n: one more month passes `b`.
                assert!(a.add_months(n + 1, MonthEnd::Clamp).unwrap() > b);
            }
            a = a.add_days(1).unwrap();
        }
    }

    #[test]
    fn names_match_the_prelude_order() {
        assert_eq!(MonthEnd::from_name("Clamp"), Some(MonthEnd::Clamp));
        assert_eq!(
            DayCount::from_name("Thirty360US"),
            Some(DayCount::Thirty360US)
        );
        assert_eq!(DayCount::from_name("thirty360us"), None);
    }
}
