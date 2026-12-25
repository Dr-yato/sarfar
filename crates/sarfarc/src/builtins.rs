//! The built-in functions: names, arities, and which ones change their first
//! argument. Typing is in `types/builtins.rs`, running in
//! `interpreter/builtins.rs`. Since v0.74 a program cannot declare a
//! function with one of these names (`SFR-E0007`); a type or a constant
//! declared with one still takes the name, and a call of it is an error.

/// A built-in function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    /// `len(x)`: elements of an array or Unicode scalars of a string (v0.8),
    /// or the numbers of a range (v0.58).
    Len,
    /// `push(&mut xs, v)`: append `v`, return the new length (v0.10).
    Push,
    /// `pop(&mut xs)`: remove and return the last element (v0.10).
    Pop,
    /// `contains(xs, v)` for an element, `contains(s, part)` for a substring
    /// (v0.10, strings since v0.15), `contains(r, n)` for a number of a
    /// range (v0.58).
    Contains,
    /// `slice(x, start, end)`: copy of elements or scalars `start..end` (v0.10).
    Slice,
    /// `to_string(x)`: any value, printed as `echo` prints it (v0.15).
    ToString,
    /// `split(s, sep) -> [string]`; `sep` must not be empty (v0.15).
    /// `split(m: money, n: int, leftover: Leftover) -> [money]`: `n` parts
    /// that add up to `m` (v0.46); since v0.70 the call names where the
    /// left-over minor units go.
    Split,
    /// `join(parts: [string], sep) -> string` (v0.15).
    Join,
    /// `trim(s)`: without leading and trailing whitespace (v0.15).
    Trim,
    /// `chars(s) -> [string]`: one string per Unicode scalar (v0.15).
    Chars,
    /// `upper(s)` / `lower(s)`: Unicode case mapping (v0.15).
    Upper,
    Lower,
    /// `starts_with(s, prefix)` / `ends_with(s, suffix) -> bool` (v0.15).
    StartsWith,
    EndsWith,
    /// `replace(s, from, to)`: every occurrence; `from` must not be empty (v0.15).
    Replace,
    /// `abs(n)`, `min(a, b)`, `max(a, b)`, `pow(base, exp)` on `int` (v0.15),
    /// and on `float` since v0.26.
    Abs,
    Min,
    Max,
    Pow,
    /// `sort(&mut xs)` / `reverse(&mut xs)`: in place; return the length (v0.15).
    Sort,
    Reverse,
    /// `parse_int(s) -> Result[int, string]` (v0.17).
    ParseInt,
    /// `find(s, part) -> Option[int]`: scalar index of the first match (v0.17).
    Find,
    /// `args() -> [string]`: the program's arguments (v0.18).
    Args,
    /// `read_line() -> Option[string]`: the next line of standard input,
    /// without its line ending; `None` at the end (v0.18).
    ReadLine,
    /// `read_input() -> Result[string, string]` (v0.78): all of
    /// standard input that is left, as one string, or an `Err` that says
    /// where it is not UTF-8. Nothing is cut short without a word.
    ReadInput,
    /// The arguments of a call of an `@entry` function (v0.78),
    /// as the JSON text the host passed. Only the code the compiler
    /// writes for a call can name it: its name is no SARFAR name.
    EntryInput,
    /// Hands the JSON text of a call's result to the host (v0.78).
    /// Like [`Builtin::EntryInput`], only the compiler's code names it.
    EntryOutput,
    /// `print(x)`: like `echo` without the newline; returns the scalars
    /// written (v0.18).
    Print,
    /// `read_file(path) -> Result[string, string]` (v0.18). Needs read access.
    ReadFile,
    /// `write_file(path, text) -> Result[int, string]`: bytes written (v0.18).
    /// Needs write access.
    WriteFile,
    /// `env(name) -> Option[string]` (v0.67): an environment variable of
    /// the process, `None` when it is not set. Needs `--allow-env`.
    Env,
    /// `to_float(n: int) -> float` (v0.26).
    ToFloat,
    /// `to_int(x: float) -> int`: toward zero; outside `int` is `SFR-E0020`.
    /// Since v0.71 also `to_int(d: decimal, r: Rounding)`.
    ToInt,
    /// `floor`, `ceil`, `round` (half away from zero), and `sqrt` on `float`.
    Floor,
    Ceil,
    Round,
    Sqrt,
    /// `parse_float(s) -> Result[float, string]` (v0.26).
    ParseFloat,
    /// `to_fixed(x: float, places: int) -> string`: `places` decimals.
    /// Since v0.61 also of a `decimal`, rounded half away from zero like
    /// `round_to`; since v0.71 `to_fixed(d, places, r)` names the rounding.
    ToFixed,
    /// `to_decimal(n: int) -> decimal` (v0.30).
    ToDecimal,
    /// `round_to(d: decimal, places: int) -> decimal`: half away from zero,
    /// or padded with zeros (v0.30). Since v0.70 also
    /// `round_to(d, places, r: Rounding)`, and
    /// `round_to(m: money, places, r: Rounding) -> money` for a coarser
    /// unit than the currency's.
    RoundTo,
    /// `parse_decimal(s) -> Result[decimal, string]` (v0.30).
    ParseDecimal,
    /// `money(amount: decimal, code: string) -> money` (v0.46): an unknown
    /// code, or an amount finer than the currency's minor unit, is
    /// `SFR-E0071`. `money(amount, code, r: Rounding)` (v0.70) rounds the
    /// amount to the minor unit instead.
    Money,
    /// `parse_money(s) -> Result[money, string]`: the printed form,
    /// `USD 19.99`.
    ParseMoney,
    /// `amount(m) -> decimal` with the currency's places, and
    /// `currency(m) -> string`.
    Amount,
    Currency,
    /// `allocate(m, ratios: [int]) -> [money]`: parts that add up to `m`.
    /// Since v0.70 the weights may be `[decimal]` or `[money]` too.
    /// `split(m, n, leftover)` is [`Builtin::Split`] on `money`.
    Allocate,
    /// `convert(m, to: string, rate: decimal, r: Rounding) -> money`: the
    /// rounding is named since v0.70.
    Convert,
    /// `convert_div(m, to: string, rate: decimal, r: Rounding) -> money`
    /// (v0.70): `m` divided by `rate`, in the currency `to`. The rate is
    /// how many units of `m`'s currency one unit of `to` costs, the other
    /// way round from `convert`'s.
    ConvertDiv,
    /// Money arithmetic that says how it rounds (v0.70).
    /// `mul(m: money, by: decimal or int, r: Rounding) -> money`: the exact
    /// product, rounded once to the currency's minor unit. Since v0.71
    /// also `mul(a: decimal, b: decimal, places: int, r: Rounding) ->
    /// decimal`, the exact product of two decimals rounded once.
    Mul,
    /// `div(m: money, by: decimal or int, r: Rounding) -> money`: the exact
    /// quotient, rounded once. A zero `by` is `SFR-E0019`. Since v0.71
    /// also `div(a: decimal, b: decimal, places: int, r: Rounding) ->
    /// decimal`, the exact quotient of two decimals rounded once.
    Div,
    /// `prorate(m: money, part: T, whole: T, r: Rounding) -> money`:
    /// `m * part / whole`, exact and rounded once, for two `int`s, two
    /// `decimal`s, or two `money` values in one currency.
    Prorate,
    /// `ratio(a: money, b: money, places: int, r: Rounding) -> decimal`:
    /// `a / b` within one currency, the exact quotient rounded once to
    /// `places` (v0.71; v0.70's `ratio(a, b)` rounded to 18 places
    /// without saying so).
    Ratio,
    /// `sign(x) -> int`: -1, 0, or 1 for an `int`, a `decimal`, or `money`.
    Sign,
    /// Dates (v0.73). `date(year, month, day) -> date`: a day the
    /// calendar does not have stops the program (`SFR-E0103`).
    Date,
    /// `parse_date(s) -> Result[date, string]`: strict `YYYY-MM-DD`.
    ParseDate,
    /// `year(d)`, `month(d)`, `day(d) -> int`.
    Year,
    Month,
    Day,
    /// `weekday(d) -> int`: 1 for Monday to 7 for Sunday (ISO 8601).
    Weekday,
    /// `day_of_year(d) -> int`: 1 for 1 January.
    DayOfYear,
    /// `days_in_month(d) -> int`: 28 to 31.
    DaysInMonth,
    /// `is_leap_year(y: int) -> bool`.
    IsLeapYear,
    /// `start_of_month(d)` / `end_of_month(d) -> date`.
    StartOfMonth,
    EndOfMonth,
    /// `days_between(a, b) -> int`: the calendar days from `a` to `b`,
    /// negative when `b` is earlier.
    DaysBetween,
    /// `add_days(d, n: int) -> date`.
    AddDays,
    /// `add_months(d, n: int, rule: MonthEnd) -> date` and
    /// `add_years(d, n, rule)`: the rule says what happens to a day the
    /// month does not have.
    AddMonths,
    AddYears,
    /// `months_between(a, b, rule: MonthEnd) -> int`: whole months from
    /// `a` to `b`, with `Clamp` the most `n` with `add_months(a, n, Clamp)`
    /// not after `b`, with `Reject` by the day of the month.
    MonthsBetween,
    /// `day_count(a, b, convention: DayCount) -> int`: the days of an
    /// interest period, `b` not before `a`.
    DayCount,
    /// `sum(xs) -> T` of an `[int]`, a `[decimal]`, or a `[money]` (v0.74):
    /// every element added up, checked like `+`. No `int`s or `decimal`s
    /// add up to zero; no money has no currency, so that stops the
    /// program. `sum(xs, zero)` starts from `zero` instead.
    Sum,
    /// Typed JSON (v0.77, `docs/json.md`). `from_json(text) -> Result[T,
    /// string]`: `text` read as one JSON document of the type `T`, which
    /// the place the result goes names, or the call itself when it is
    /// written `T.from_json(text)`. Strict: nothing is converted,
    /// defaulted, rounded, or ignored.
    FromJson,
    /// `to_json(value) -> string`: `value` as one line of JSON, with
    /// `decimal` values and the amounts of `money` written as strings.
    ToJson,
    /// `to_json_numbers(value) -> string`: as `to_json`, with `decimal`
    /// values and amounts written as JSON numbers, every digit.
    ToJsonNumbers,
    /// More string built-ins (v0.34). `lines(s)`: split on `\n`, without a
    /// trailing `\r` on each line or an empty line after a final `\n`.
    Lines,
    /// `words(s)`: split on runs of Unicode whitespace, no empty strings.
    Words,
    /// `pad_start(s, width, fill)` / `pad_end(...)`: add the one-scalar
    /// `fill` until `s` is `width` scalars long; never shortens `s`.
    PadStart,
    PadEnd,
    /// `repeated(s, n)`: `n` copies of `s`, at most 1,000,000 scalars.
    Repeated,
    /// `last_find(s, part) -> Option[int]`: scalar index of the last match.
    LastFind,
    /// `strip_prefix(s, p)` / `strip_suffix(s, p) -> Option[string]`.
    StripPrefix,
    StripSuffix,
    /// `char_code(c) -> int` and `from_char_code(n) -> string`: one scalar.
    CharCode,
    FromCharCode,
    /// `is_digit(s)`, `is_alpha(s)`, `is_space(s) -> bool`: `s` is not
    /// empty and every scalar is an ASCII digit, an ASCII letter, or
    /// whitespace.
    IsDigit,
    IsAlpha,
    IsSpace,
    /// Formatting (v0.61). `pad_center(s, width, fill)`: like `pad_start`,
    /// with the fill split around `s`, the extra one after it.
    PadCenter,
    /// `trim_start(s)` / `trim_end(s)`: `trim` on one side.
    TrimStart,
    TrimEnd,
    /// `group_digits(x, sep) -> string` of an `int`, `decimal`, or `money`:
    /// `sep` between each three digits of the whole part.
    GroupDigits,
    /// `to_base(n: int, base: int) -> string`: lower-case digits, base 2
    /// to 36, and a `-` for a negative `n`.
    ToBase,
    /// `parse_int_base(s, base) -> Result[int, string]`: what `to_base`
    /// writes, with either case of letter.
    ParseIntBase,
    /// `panic(message)`: stop the program with `SFR-E0061` (v0.35). It never
    /// returns, so it has whatever type its place needs.
    Panic,
    /// `assert(cond) -> bool`: stop with `SFR-E0059` unless `cond` holds
    /// (v0.24). Returns `true`.
    Assert,
    /// `assert_eq(left, right) -> bool`: stop with `SFR-E0059`, showing both
    /// values, unless they are equal (v0.24). Returns `true`.
    AssertEq,
    /// `step(r: range, n: int) -> range` (v0.58): `r` counting by `n`,
    /// down when `n` is negative. A literal `0` is `SFR-E0082`; a `0` at
    /// run time is `SFR-E0047`.
    Step,
    /// `to_array(r: range) -> [int]` (v0.58): the numbers of `r`, at most
    /// 1,000,000 (`SFR-E0047` otherwise).
    ToArray,
    /// Secret values (v0.76, `docs/secrets.md`). `secret(v: T) ->
    /// secret[T]`: `v` wrapped so that no display, text built-in, or write
    /// can read it.
    Secret,
    /// `reveal(s: secret[T]) -> T`: the one way out. A file that calls it
    /// declares `@allow(reveal)` (`SFR-E0118`).
    Reveal,
    /// `mask(s: secret[string], keep: int) -> string`: `****` and the last
    /// `keep` characters, which may be at most half of them (`SFR-E0119`).
    Mask,
    /// `redact(v) -> string`: `v` as `echo` prints it, with every secret
    /// inside it written `<secret>`.
    Redact,
    /// `env_secret(name) -> Option[secret[string]]`: `env` whose value is
    /// a secret from the start. Needs `--allow-env` and `@allow(env...)`
    /// exactly as `env` does.
    EnvSecret,
    /// Databases (v0.86, `docs/databases.md`). The first argument names a
    /// database and the second is the SQL, both literals; a value follows for
    /// each `$1`, `$2`. `db_query(database, sql, ...) -> Result[[T],
    /// string]`: every row, as a `T`, which the place the result goes names,
    /// as for `from_json`.
    DbQuery,
    /// `db_query_one(...) -> Result[T, string]`: the one row there is.
    DbQueryOne,
    /// `db_query_optional(...) -> Result[Option[T], string]`: one row or none.
    DbQueryOptional,
    /// `db_execute(...) -> Result[int, string]`: the rows changed.
    DbExecute,
    /// The ends of a transaction, for the prelude's `db_transaction` alone:
    /// their names are no SARFAR names.
    DbBegin,
    DbCommit,
    DbRollback,
    /// `require_approval(text, values...)` (v0.87, `docs/approvals.md`): goes
    /// on only when a person approved exactly this text and these values, and
    /// stops the program otherwise. The text is a literal.
    RequireApproval,
    /// `expect_approved(text)` and `expect_denied(text)`, in a test only: what
    /// the test answers the next question of the code it runs.
    ExpectApproved,
    ExpectDenied,
    /// Map methods (v0.19), named `Map.name`, which no program can write, so
    /// they are only reached through `m.name(...)`.
    MapInsert,
    MapRemove,
    MapGet,
    MapHas,
    MapLen,
    MapKeys,
    MapValues,
    /// Set methods (v0.38), named `Set.name` like the map methods.
    SetInsert,
    SetRemove,
    SetHas,
    SetLen,
    SetValues,
    SetUnion,
    SetIntersection,
    SetDifference,
}

/// The name of [`Builtin::EntryInput`]: `<` cannot start a name in
/// source, so no program can call it or declare it.
pub const ENTRY_INPUT: &str = "<entry input>";

/// The name of [`Builtin::EntryOutput`].
pub const ENTRY_OUTPUT: &str = "<entry output>";

/// Name, number of arguments, and whether the built-in only reads its
/// arguments. A built-in with a longer form (v0.70) has it in [`EXTRA`].
const TABLE: &[(Builtin, &str, usize, bool)] = &[
    (Builtin::Len, "len", 1, true),
    (Builtin::Push, "push", 2, false),
    (Builtin::Pop, "pop", 1, false),
    (Builtin::Contains, "contains", 2, true),
    (Builtin::Slice, "slice", 3, true),
    (Builtin::ToString, "to_string", 1, true),
    (Builtin::Split, "split", 2, true),
    (Builtin::Join, "join", 2, true),
    (Builtin::Trim, "trim", 1, true),
    (Builtin::Chars, "chars", 1, true),
    (Builtin::Upper, "upper", 1, true),
    (Builtin::Lower, "lower", 1, true),
    (Builtin::StartsWith, "starts_with", 2, true),
    (Builtin::EndsWith, "ends_with", 2, true),
    (Builtin::Replace, "replace", 3, true),
    (Builtin::Abs, "abs", 1, true),
    (Builtin::Min, "min", 2, true),
    (Builtin::Max, "max", 2, true),
    (Builtin::Pow, "pow", 2, true),
    (Builtin::Sort, "sort", 1, false),
    (Builtin::Reverse, "reverse", 1, false),
    (Builtin::ParseInt, "parse_int", 1, true),
    (Builtin::Find, "find", 2, true),
    (Builtin::Args, "args", 0, true),
    (Builtin::ReadLine, "read_line", 0, true),
    (Builtin::ReadInput, "read_input", 0, true),
    (Builtin::EntryInput, ENTRY_INPUT, 0, true),
    (Builtin::EntryOutput, ENTRY_OUTPUT, 1, true),
    (Builtin::Print, "print", 1, true),
    (Builtin::ReadFile, "read_file", 1, true),
    (Builtin::WriteFile, "write_file", 2, true),
    (Builtin::Env, "env", 1, true),
    (Builtin::ToFloat, "to_float", 1, true),
    (Builtin::ToInt, "to_int", 1, true),
    (Builtin::Floor, "floor", 1, true),
    (Builtin::Ceil, "ceil", 1, true),
    (Builtin::Round, "round", 1, true),
    (Builtin::Sqrt, "sqrt", 1, true),
    (Builtin::ParseFloat, "parse_float", 1, true),
    (Builtin::ToFixed, "to_fixed", 2, true),
    (Builtin::ToDecimal, "to_decimal", 1, true),
    (Builtin::RoundTo, "round_to", 2, true),
    (Builtin::ParseDecimal, "parse_decimal", 1, true),
    (Builtin::Money, "money", 2, true),
    (Builtin::ParseMoney, "parse_money", 1, true),
    (Builtin::Amount, "amount", 1, true),
    (Builtin::Currency, "currency", 1, true),
    (Builtin::Allocate, "allocate", 2, true),
    (Builtin::Convert, "convert", 4, true),
    (Builtin::ConvertDiv, "convert_div", 4, true),
    (Builtin::Mul, "mul", 3, true),
    (Builtin::Div, "div", 3, true),
    (Builtin::Prorate, "prorate", 4, true),
    (Builtin::Ratio, "ratio", 4, true),
    (Builtin::Sign, "sign", 1, true),
    (Builtin::Date, "date", 3, true),
    (Builtin::ParseDate, "parse_date", 1, true),
    (Builtin::Year, "year", 1, true),
    (Builtin::Month, "month", 1, true),
    (Builtin::Day, "day", 1, true),
    (Builtin::Weekday, "weekday", 1, true),
    (Builtin::DayOfYear, "day_of_year", 1, true),
    (Builtin::DaysInMonth, "days_in_month", 1, true),
    (Builtin::IsLeapYear, "is_leap_year", 1, true),
    (Builtin::StartOfMonth, "start_of_month", 1, true),
    (Builtin::EndOfMonth, "end_of_month", 1, true),
    (Builtin::DaysBetween, "days_between", 2, true),
    (Builtin::AddDays, "add_days", 2, true),
    (Builtin::AddMonths, "add_months", 3, true),
    (Builtin::AddYears, "add_years", 3, true),
    (Builtin::MonthsBetween, "months_between", 3, true),
    (Builtin::DayCount, "day_count", 3, true),
    (Builtin::Sum, "sum", 1, true),
    (Builtin::FromJson, "from_json", 1, true),
    (Builtin::ToJson, "to_json", 1, true),
    (Builtin::ToJsonNumbers, "to_json_numbers", 1, true),
    (Builtin::Lines, "lines", 1, true),
    (Builtin::Words, "words", 1, true),
    (Builtin::PadStart, "pad_start", 3, true),
    (Builtin::PadEnd, "pad_end", 3, true),
    (Builtin::Repeated, "repeated", 2, true),
    (Builtin::LastFind, "last_find", 2, true),
    (Builtin::StripPrefix, "strip_prefix", 2, true),
    (Builtin::StripSuffix, "strip_suffix", 2, true),
    (Builtin::CharCode, "char_code", 1, true),
    (Builtin::FromCharCode, "from_char_code", 1, true),
    (Builtin::IsDigit, "is_digit", 1, true),
    (Builtin::IsAlpha, "is_alpha", 1, true),
    (Builtin::IsSpace, "is_space", 1, true),
    (Builtin::PadCenter, "pad_center", 3, true),
    (Builtin::TrimStart, "trim_start", 1, true),
    (Builtin::TrimEnd, "trim_end", 1, true),
    (Builtin::GroupDigits, "group_digits", 2, true),
    (Builtin::ToBase, "to_base", 2, true),
    (Builtin::ParseIntBase, "parse_int_base", 2, true),
    (Builtin::Panic, "panic", 1, true),
    (Builtin::Assert, "assert", 1, true),
    (Builtin::AssertEq, "assert_eq", 2, true),
    (Builtin::Step, "step", 2, true),
    (Builtin::ToArray, "to_array", 1, true),
    (Builtin::Secret, "secret", 1, false),
    (Builtin::Reveal, "reveal", 1, false),
    (Builtin::Mask, "mask", 2, true),
    (Builtin::Redact, "redact", 1, true),
    (Builtin::EnvSecret, "env_secret", 1, true),
    (Builtin::DbQuery, "db_query", 2, true),
    (Builtin::DbQueryOne, "db_query_one", 2, true),
    (Builtin::DbQueryOptional, "db_query_optional", 2, true),
    (Builtin::DbExecute, "db_execute", 2, true),
    (Builtin::DbBegin, "<db_begin>", 1, true),
    (Builtin::DbCommit, "<db_commit>", 1, true),
    (Builtin::DbRollback, "<db_rollback>", 1, true),
    (Builtin::RequireApproval, "require_approval", 1, true),
    (Builtin::ExpectApproved, "expect_approved", 1, true),
    (Builtin::ExpectDenied, "expect_denied", 1, true),
    (Builtin::MapInsert, "Map.insert", 3, false),
    (Builtin::MapRemove, "Map.remove", 2, false),
    (Builtin::MapGet, "Map.get", 2, true),
    (Builtin::MapHas, "Map.has", 2, true),
    (Builtin::MapLen, "Map.len", 1, true),
    (Builtin::MapKeys, "Map.keys", 1, true),
    (Builtin::MapValues, "Map.values", 1, true),
    (Builtin::SetInsert, "Set.insert", 2, false),
    (Builtin::SetRemove, "Set.remove", 2, false),
    (Builtin::SetHas, "Set.has", 2, true),
    (Builtin::SetLen, "Set.len", 1, true),
    (Builtin::SetValues, "Set.values", 1, true),
    (Builtin::SetUnion, "Set.union", 2, true),
    (Builtin::SetIntersection, "Set.intersection", 2, true),
    (Builtin::SetDifference, "Set.difference", 2, true),
];

/// The built-ins that take one more argument in a second form (v0.70), a
/// `Rounding` or a `Leftover` at the end: `split(m, n, leftover)`,
/// `round_to(x, places, r)`, and `money(d, code, r)`. Since v0.71 also
/// `mul(a, b, places, r)` and `div(a, b, places, r)` of two decimals
/// beside `mul(m, by, r)` and `div(m, by, r)`,
/// `to_int(d, r)`, and `to_fixed(d, places, r)`.
/// Since v0.74 also `sum(xs, zero)`, whose second argument is the value the sum starts from.
const EXTRA: &[Builtin] = &[
    Builtin::Split,
    Builtin::RoundTo,
    Builtin::Money,
    Builtin::Mul,
    Builtin::Div,
    Builtin::ToInt,
    Builtin::ToFixed,
    Builtin::Sum,
];

impl Builtin {
    /// Every built-in a program can call, in table order (v0.39: editor
    /// completion). The two a call of an entry uses (v0.78) are
    /// not among them: no program can name them.
    pub fn all() -> impl Iterator<Item = Builtin> {
        TABLE.iter().map(|row| row.0).filter(|b| !b.is_hidden())
    }

    /// The built-ins only the compiler's code (v0.78) and the prelude
    /// (v0.86) name.
    pub fn is_hidden(self) -> bool {
        matches!(
            self,
            Builtin::EntryInput
                | Builtin::EntryOutput
                | Builtin::DbBegin
                | Builtin::DbCommit
                | Builtin::DbRollback
        )
    }

    pub fn from_name(name: &str) -> Option<Builtin> {
        TABLE.iter().find(|row| row.1 == name).map(|row| row.0)
    }

    fn row(self) -> &'static (Builtin, &'static str, usize, bool) {
        TABLE
            .iter()
            .find(|row| row.0 == self)
            .expect("every built-in has a table row")
    }

    pub fn name(self) -> &'static str {
        self.row().1
    }

    /// The number of arguments of the built-in, or of its first form.
    pub fn arity(self) -> usize {
        self.row().2
    }

    /// The most arguments a call takes: one more than [`Builtin::arity`]
    /// for a built-in with a second form (v0.70).
    pub fn max_arity(self) -> usize {
        if self.is_sql() {
            // A value for each parameter of the SQL.
            return self.arity() + crate::db::sql::MAX_PARAMETERS;
        }
        if self == Builtin::RequireApproval {
            return self.arity() + crate::approvals::MAX_VALUES;
        }
        self.arity() + usize::from(EXTRA.contains(&self))
    }

    /// The built-ins of approvals (v0.87).
    pub fn is_approval(self) -> bool {
        matches!(
            self,
            Builtin::RequireApproval | Builtin::ExpectApproved | Builtin::ExpectDenied
        )
    }

    /// The built-ins that send a statement to a database (v0.86).
    pub fn is_sql(self) -> bool {
        matches!(
            self,
            Builtin::DbQuery | Builtin::DbQueryOne | Builtin::DbQueryOptional | Builtin::DbExecute
        )
    }

    /// The built-ins of v0.70 whose last argument names a rounding or a
    /// left-over rule. A call that leaves it out is `SFR-E0098`. Since
    /// v0.71 also `ratio(a, b, places, r)`.
    pub fn names_its_rounding(self) -> bool {
        matches!(
            self,
            Builtin::Mul
                | Builtin::Div
                | Builtin::Prorate
                | Builtin::Convert
                | Builtin::ConvertDiv
                | Builtin::Ratio
        )
    }

    /// The fewest arguments a call may have and still be checked as this
    /// built-in, the rest reported as `SFR-E0098`: one less than
    /// [`Builtin::arity`] for a built-in that names its rounding or (v0.73)
    /// its calendar rule, and for
    /// `ratio(a, b)` (v0.71) two less, its places and its rounding.
    pub fn fewest_args(self) -> usize {
        match self {
            Builtin::Ratio => 2,
            _ => {
                self.arity()
                    - usize::from(self.names_its_rounding() || self.names_its_calendar_rule())
            }
        }
    }

    /// The date built-ins of v0.73 whose last argument names a calendar
    /// rule: a `MonthEnd` for `add_months`, `add_years`, and
    /// `months_between`, a `DayCount` for `day_count`. A call that leaves it out is `SFR-E0098`, like a
    /// money built-in without its rounding.
    pub fn names_its_calendar_rule(self) -> bool {
        matches!(
            self,
            Builtin::AddMonths | Builtin::AddYears | Builtin::MonthsBetween | Builtin::DayCount
        )
    }

    /// Built-ins that only read their arguments. The others take `&mut` first,
    /// so the borrow rules apply to them like to any call.
    pub fn reads_only(self) -> bool {
        self.row().3
    }

    /// The JSON built-ins (v0.77), whose names no method, associated
    /// function, or function-typed field of a program may take
    /// (`SFR-E0007`): `v.to_json()` and `T.from_json(text)` are always
    /// the built-in.
    pub fn is_json(self) -> bool {
        matches!(
            self,
            Builtin::FromJson | Builtin::ToJson | Builtin::ToJsonNumbers
        )
    }

    /// The map methods (v0.19).
    pub fn is_map(self) -> bool {
        self.row().1.starts_with("Map.")
    }

    /// The set methods (v0.38).
    pub fn is_set(self) -> bool {
        self.row().1.starts_with("Set.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_are_unique() {
        for row in TABLE {
            assert_eq!(Builtin::from_name(row.1), Some(row.0));
            assert_eq!(TABLE.iter().filter(|other| other.1 == row.1).count(), 1);
        }
    }

    #[test]
    fn the_longer_forms_of_v0_70_take_one_more_argument() {
        for (name, fewest, most) in [
            ("split", 2, 3),
            ("round_to", 2, 3),
            ("money", 2, 3),
            ("convert", 4, 4),
            ("convert_div", 4, 4),
            ("mul", 3, 4),
            ("div", 3, 4),
            ("prorate", 4, 4),
            ("ratio", 4, 4),
            ("to_int", 1, 2),
            ("to_fixed", 2, 3),
            ("sign", 1, 1),
            ("allocate", 2, 2),
            ("len", 1, 1),
            ("sum", 1, 2),
        ] {
            let builtin = Builtin::from_name(name).unwrap();
            assert_eq!(
                (builtin.arity(), builtin.max_arity()),
                (fewest, most),
                "{name}"
            );
            assert!(builtin.reads_only(), "{name}");
        }
        let named: Vec<&str> = Builtin::all()
            .filter(|b| b.names_its_rounding())
            .map(Builtin::name)
            .collect();
        assert_eq!(
            named,
            ["convert", "convert_div", "mul", "div", "prorate", "ratio"]
        );
        // v0.71: `ratio(a, b)` and `div(a, b)` are checked as far as they
        // go, then reported as `SFR-E0098`.
        assert_eq!(Builtin::Ratio.fewest_args(), 2);
        assert_eq!(Builtin::Div.fewest_args(), 2);
        assert_eq!(Builtin::Mul.fewest_args(), 2);
        assert_eq!(Builtin::Len.fewest_args(), 1);
    }

    #[test]
    fn the_date_built_ins_of_v0_73_name_their_calendar_rule() {
        let named: Vec<&str> = Builtin::all()
            .filter(|b| b.names_its_calendar_rule())
            .map(Builtin::name)
            .collect();
        assert_eq!(
            named,
            ["add_months", "add_years", "months_between", "day_count"]
        );
        for (name, arity) in [
            ("date", 3),
            ("parse_date", 1),
            ("year", 1),
            ("weekday", 1),
            ("is_leap_year", 1),
            ("days_between", 2),
            ("add_days", 2),
            ("add_months", 3),
            ("months_between", 3),
            ("day_count", 3),
        ] {
            let builtin = Builtin::from_name(name).unwrap();
            assert_eq!((builtin.arity(), builtin.max_arity()), (arity, arity));
            assert!(builtin.reads_only(), "{name}");
            assert!(!builtin.names_its_rounding(), "{name}");
        }
    }
}
