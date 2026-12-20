#!/usr/bin/env python3
"""Write the expected results of SARFAR's date built-ins (v0.73) from
Python's `datetime` and `calendar` modules.

Usage:
    python3 scripts/date_vectors.py > crates/sarfarc/tests/data/date-vectors.txt

Each line is a SARFAR expression, a tab, and what `echo` must print for it.
`crates/sarfarc/tests/dates.rs` runs every expression and compares. The
expected values come from `datetime.date` (ordinals, weekdays, adding days)
and `calendar` (leap years, month lengths); the month arithmetic, the whole
months between two dates, and the 30/360 day counts are written here from
their definitions in docs/grammar.md and the ISDA 2006 Definitions, section
4.16, without SARFAR's code. Years 1 to 9999, the leap years 1900, 2000,
2024, and 2100, month ends, year ends, negative spans, and both ends of the
range. Standard library only; a fixed seed, so the output is the same on
every run.
"""

import calendar
import random
from datetime import date, timedelta

random.seed(73)

MIN = date(1, 1, 1)
MAX = date(9999, 12, 31)


def lit(d):
    return f"date({d.year}, {d.month}, {d.day})"


def iso(d):
    return f"{d.year:04d}-{d.month:02d}-{d.day:02d}"


def emit(expr, expected):
    print(f"{expr}\t{expected}")


def add_months(d, n, clamp):
    """`n` months after `d` on the same day; None when that day does not
    exist and `clamp` is false, or when the year leaves 1 to 9999."""
    index = d.year * 12 + (d.month - 1) + n
    year, month = divmod(index, 12)
    month += 1
    if not 1 <= year <= 9999:
        return None
    last = calendar.monthrange(year, month)[1]
    if d.day > last:
        if not clamp:
            return None
        return date(year, month, last)
    return date(year, month, d.day)


def months_between(a, b, clamp):
    """With `clamp`, the most whole months `k` such that `add_months(a, k,
    Clamp)` is not after `b`, counted one at a time. Without it, the most
    `k` such that the day `k` months after `a`, on `a`'s day of the month,
    is not after `b`, compared as (year, month, day) even when that day does
    not exist. The same count negated when `b` is earlier."""
    if b < a:
        return -months_between(b, a, clamp)
    k = 0
    if clamp:
        while add_months(a, k + 1, True) is not None and add_months(a, k + 1, True) <= b:
            k += 1
        return k
    while True:
        index = a.year * 12 + (a.month - 1) + k + 1
        y, m = divmod(index, 12)
        if (y, m + 1, a.day) <= (b.year, b.month, b.day):
            k += 1
        else:
            return k


def last_of_february(d):
    return d.month == 2 and d.day == calendar.monthrange(d.year, 2)[1]


def day_count(a, b, convention):
    """ISDA 2006, 4.16(f) "30/360" (Bond Basis) and 4.16(g) "30E/360"
    (Eurobond Basis), and 30/360 US of the SIA's Standard Securities
    Calculation Methods (1993), as numbers of days (the fraction times 360),
    and the actual days."""
    if convention == "Actual":
        return (b - a).days
    y1, m1, d1 = a.year, a.month, a.day
    y2, m2, d2 = b.year, b.month, b.day
    if convention == "Thirty360European":
        # "if D1 is 31, then D1 = 30"; "if D2 is 31, then D2 = 30".
        if d1 == 31:
            d1 = 30
        if d2 == 31:
            d2 = 30
    elif convention == "Thirty360BondBasis":
        # "if D1 is 31, then D1 = 30"; "if D2 is 31 and D1 is 30 or 31,
        # then D2 = 30".
        if d2 == 31 and d1 in (30, 31):
            d2 = 30
        if d1 == 31:
            d1 = 30
    else:
        # SIA, in order: both last of February, D2 = 30; D1 last of
        # February, D1 = 30; D2 = 31 and D1 30 or 31, D2 = 30; D1 = 31,
        # D1 = 30.
        if last_of_february(a) and last_of_february(b):
            d2 = 30
        if last_of_february(a):
            d1 = 30
        if d2 == 31 and d1 in (30, 31):
            d2 = 30
        if d1 == 31:
            d1 = 30
    return 360 * (y2 - y1) + 30 * (m2 - m1) + (d2 - d1)


YEARS = [1, 2, 4, 100, 400, 1600, 1899, 1900, 1999, 2000, 2023, 2024, 2025, 2026, 2099, 2100, 2400, 9998, 9999]


def base_dates():
    out = []
    for y in YEARS:
        for m in range(1, 13):
            last = calendar.monthrange(y, m)[1]
            for d in sorted({1, 15, 28, last}):
                if d <= last:
                    out.append(date(y, m, d))
    for _ in range(60):
        out.append(MIN + timedelta(days=random.randrange((MAX - MIN).days + 1)))
    return out


def near_dates():
    """Dates in 1999 to 2101, where pairs of dates are close."""
    start = date(1999, 1, 1)
    span = (date(2101, 12, 31) - start).days
    return [start + timedelta(days=random.randrange(span + 1)) for _ in range(300)]


def main():
    bases = base_dates()
    # Reading a date.
    for d in bases:
        emit(lit(d), iso(d))
        emit(f"year({lit(d)})", d.year)
        emit(f"month({lit(d)})", d.month)
        emit(f"day({lit(d)})", d.day)
        emit(f"weekday({lit(d)})", d.isoweekday())
        emit(f"day_of_year({lit(d)})", d.timetuple().tm_yday)
        emit(f"days_in_month({lit(d)})", calendar.monthrange(d.year, d.month)[1])
        emit(f"start_of_month({lit(d)})", iso(d.replace(day=1)))
        last = calendar.monthrange(d.year, d.month)[1]
        emit(f"end_of_month({lit(d)})", iso(d.replace(day=last)))
    for y in sorted(set(YEARS + list(range(1896, 1905)) + list(range(1996, 2005)) + list(range(2096, 2105)))):
        emit(f"is_leap_year({y})", "true" if calendar.isleap(y) else "false")
    # Text.
    for d in bases[::3]:
        emit(f'parse_date("{iso(d)}").unwrap_or(date(1, 1, 1))', iso(d))
        emit(f"parse_date(to_string({lit(d)})).is_ok()", "true")
    for text in [
        "2026-02-29", "2024-02-29", "1900-02-29", "2000-02-29", "2100-02-29",
        "2026-04-31", "2026-13-01", "2026-00-10", "2026-01-00", "0000-01-01",
        "2026-1-5", "2026-01-5", "26-01-05", " 2026-01-05", "2026-01-05 ",
        "2026/01/05", "20260105", "2026-01-05T00:00", "", "abcd-ef-gh",
        "+026-01-05", "-026-01-05", "2026--1-05", "9999-12-31", "0001-01-01",
        "2026-12-15", "1999-12-31", "2026-06-30", "2026-06-31",
    ]:
        try:
            ok = (
                len(text) == 10 and text[4] == "-" and text[7] == "-"
                and all(c in "0123456789" for i, c in enumerate(text) if i not in (4, 7))
                and date(int(text[0:4]), int(text[5:7]), int(text[8:10])) is not None
            )
        except ValueError:
            ok = False
        emit(f'parse_date("{text}").is_ok()', "true" if ok else "false")
    # Adding days, months, and years: every month end of the leap years
    # and their neighbors, and a share of the rest.
    some = [
        d for i, d in enumerate(bases)
        if i % 7 == 0 or (d.month == 2 and d.day >= 28) or d.year in (1, 9999)
        or (d.year in (1900, 2000, 2024, 2100) and d.day >= 28)
    ]
    for d in some:
        for n in [-36525, -366, -365, -1, 0, 1, 28, 29, 365, 366, 1461]:
            try:
                result = d + timedelta(days=n)
            except OverflowError:
                continue
            emit(f"add_days({lit(d)}, {n})", iso(result))
    for d in some:
        for n in [-1200, -13, -12, -1, 0, 1, 3, 11, 12, 13, 48]:
            clamped = add_months(d, n, True)
            if clamped is None:
                continue
            emit(f"add_months({lit(d)}, {n}, MonthEnd.Clamp)", iso(clamped))
            exact = add_months(d, n, False)
            if exact is not None:
                emit(f"add_months({lit(d)}, {n}, MonthEnd.Reject)", iso(exact))
        for n in [-100, -4, -1, 1, 4]:
            clamped = add_months(d, 12 * n, True)
            if clamped is None:
                continue
            emit(f"add_years({lit(d)}, {n}, MonthEnd.Clamp)", iso(clamped))
            exact = add_months(d, 12 * n, False)
            if exact is not None:
                emit(f"add_years({lit(d)}, {n}, MonthEnd.Reject)", iso(exact))
    # Spans: month ends against each other, and random pairs.
    ends = []
    for y in [1900, 2000, 2023, 2024, 2100]:
        for m in [1, 2, 3, 6, 8, 12]:
            last = calendar.monthrange(y, m)[1]
            ends += [date(y, m, 1), date(y, m, min(28, last)), date(y, m, last)]
    pairs = [(a, b) for a in ends[::3] for b in ends[1::4]]
    near = near_dates()
    pairs += list(zip(near, reversed(near)))
    pairs += [(MIN, MAX), (MAX, MIN), (MIN, MIN), (MAX, MAX)]
    # The ends of February against month ends, where the 30/360 rules
    # differ.
    feb = [date(y, 2, d) for y in [1900, 2000, 2023, 2024] for d in [27, 28, 29] if d <= calendar.monthrange(y, 2)[1]]
    month_ends = [date(y, m, d) for y in [2023, 2024, 2025] for m in [2, 3, 8] for d in [28, 29, 30, 31] if d <= calendar.monthrange(y, m)[1]]
    pairs += [(a, b) for a in feb for b in month_ends if a <= b]
    for a, b in pairs:
        emit(f"days_between({lit(a)}, {lit(b)})", (b - a).days)
        emit(f"months_between({lit(a)}, {lit(b)}, MonthEnd.Clamp)", months_between(a, b, True))
        emit(f"months_between({lit(a)}, {lit(b)}, MonthEnd.Reject)", months_between(a, b, False))
        if a <= b:
            for convention in ["Actual", "Thirty360European", "Thirty360BondBasis", "Thirty360US"]:
                emit(f"day_count({lit(a)}, {lit(b)}, DayCount.{convention})", day_count(a, b, convention))
    # Comparing.
    for a, b in pairs[::5]:
        emit(f"{lit(a)} < {lit(b)}", "true" if a < b else "false")
        emit(f"{lit(a)} == {lit(b)}", "true" if a == b else "false")
        emit(f"{lit(a)} >= {lit(b)}", "true" if a >= b else "false")


if __name__ == "__main__":
    main()
