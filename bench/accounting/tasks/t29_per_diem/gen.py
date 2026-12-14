"""Input rows of t29 (the first two are the public examples) and how the reference is called.
A meal is [date, kind]."""
from decimal import Decimal


def call(m, inp):
    a = m.per_diem(inp["departure"], inp["back_home"], Decimal(inp["full_day"]), Decimal(inp["reduced"]),
                   [m.Meal(d, k) for d, k in inp["meals"]])
    return [str(d) for d in a.days] + [str(a.total)]


def trip(dep, back, *meals, full="28.00", reduced="14.00"):
    return {"departure": dep, "back_home": back, "full_day": full, "reduced": reduced, "meals": [list(x) for x in meals]}


ROWS = [
 ("public example 1", [], trip("2025-05-12 06:30", "2025-05-14 19:10", ("2025-05-13", "breakfast"), ("2025-05-13", "lunch"))),
 ("public example 2", [], trip("2025-06-03 07:15", "2025-06-03 18:40")),
 ("a day trip of exactly 8 hours earns nothing: it must be more than 8 hours (boundary of 'more than')",
  ["R1"], trip("2025-07-01 08:00", "2025-07-01 16:00")),
 ("a day trip of 8 hours and 1 minute earns the reduced rate",
  ["R1"], trip("2025-07-01 08:00", "2025-07-01 16:01")),
 ("a day trip of 6 hours with a lunch given earns 0.00, not -11.20",
  ["R1", "R5"], trip("2025-07-02 09:00", "2025-07-02 15:00", ("2025-07-02", "lunch"))),
 ("a day trip of 10 hours with a lunch given: 14.00 less 40% of the full-day rate = 2.80",
  ["R1", "R4"], trip("2025-07-03 07:00", "2025-07-03 17:00", ("2025-07-03", "lunch"))),
 ("leaving at 21:00 and back the next afternoon: both days earn the reduced rate, the 3-hour first day too",
  ["R2"], trip("2025-09-08 21:00", "2025-09-09 17:30")),
 ("back home at 00:40 after a long trip: the day of return still earns the reduced rate",
  ["R2"], trip("2025-02-10 13:00", "2025-02-13 00:40")),
 ("breakfast on the day of return is cut by 20% of the full-day rate (5.60), not of the reduced rate (2.80)",
  ["R2", "R4"], trip("2025-05-12 06:30", "2025-05-14 19:10", ("2025-05-13", "breakfast"), ("2025-05-14", "breakfast"))),
 ("France 53.00/36.00: a dinner on the departure day and a lunch on the return day each cut 21.20 from 36.00",
  ["R2", "R3", "R4"], trip("2025-10-06 14:00", "2025-10-07 20:00", ("2025-10-06", "dinner"), ("2025-10-07", "lunch"), full="53.00", reduced="36.00")),
 ("lunch and dinner on the departure day wipe it out (0.00, not -8.40), and the other days keep their full allowance (total 42.00, not 33.60)",
  ["R4", "R5"], trip("2025-11-03 06:00", "2025-11-05 18:00", ("2025-11-03", "lunch"), ("2025-11-03", "dinner"))),
 ("all three meals on a full day: 28.00 less 5.60, 11.20 and 11.20 is exactly 0.00",
  ["R4", "R5"], trip("2025-11-10 07:00", "2025-11-12 21:00", ("2025-11-11", "breakfast"), ("2025-11-11", "lunch"), ("2025-11-11", "dinner"))),
 ("rate 33.34: each 40% cut is 13.336 and rounds to 13.34 on its own, so lunch and dinner leave 6.66 (rounding the 80% together leaves 6.67)",
  ["R4", "R6"], trip("2025-03-17 08:00", "2025-03-19 12:00", ("2025-03-18", "lunch"), ("2025-03-18", "dinner"), full="33.34", reduced="22.23")),
 ("leap year: 28 February to 1 March 2024 is three days, with 29 February a full day",
  ["R2", "R7"], trip("2024-02-28 08:00", "2024-03-01 17:00")),
 ("UK 66.00/44.00 over New Year with hotel breakfasts, listed out of order: 44.00, 52.80, 52.80, 52.80, 30.80",
  ["R2", "R3", "R4", "R7"], trip("2025-12-29 10:00", "2026-01-02 15:00", ("2026-01-02", "breakfast"), ("2025-12-30", "breakfast"),
                                 ("2026-01-01", "breakfast"), ("2025-12-31", "breakfast"), full="66.00", reduced="44.00")),
 ("Switzerland 64.00/43.00: lunch and dinner on the day of return cut 51.20, so that day is 0.00",
  ["R3", "R4", "R5"], trip("2025-04-07 05:45", "2025-04-08 22:10", ("2025-04-08", "lunch"), ("2025-04-08", "dinner"), full="64.00", reduced="43.00")),
 ("USA 59.00/40.00: breakfast on the day of return is cut by 11.80 (20% of 59.00), leaving 28.20",
  ["R3", "R4"], trip("2025-08-18 09:00", "2025-08-22 23:30", ("2025-08-19", "breakfast"), ("2025-08-22", "breakfast"), full="59.00", reduced="40.00")),
]
