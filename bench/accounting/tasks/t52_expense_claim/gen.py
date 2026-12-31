"""The documents of t52 (see make_rules_cases.py). The expected results come from ref.py.

Worked out by hand, from the ticket alone, before the reference was run (rates 28.00 and 14.00, caps 110.00 and 40.00,
limits 500.00 and 2,000.00, unless the case says otherwise):

* PUBLIC 1: 14.00 + (28.00 - 5.60) + 14.00 = 50.40; 89.90 + 210.00 (cap 220.00) = 299.90; total 350.30, less 200.00.
* BUSINESS 1 (a reduction on a partial day is of the full rate): first day 14.00 - 5.60 = 8.40; last day, breakfast and
  lunch, 14.00 - 5.60 - 11.20 < 0 -> 0.00. Of the partial rate it would be 11.20 and 5.60. Total 8.40, all owed.
* BUSINESS 3 (each reduction rounded): full rate 28.34. Lunch and dinner are 11.336 -> 11.34 each: 28.34 - 22.68 = 5.66
  (rounded together 22.672 -> 22.67, 5.67). Breakfast 5.668 -> 5.67: 22.67. With 14.17 twice: 56.67.
* BUSINESS 4 (local cap for a day): 25.00, then 15.00 of 22.50, then 0 of 6.00 on the 10th; 39.99 on the 11th.
* BUSINESS 5 (a hotel cap for each receipt): 90.00 for one night in full, 260.00 for two nights cut to 220.00.
* BUSINESS 6 (approval by the amount claimed): meals of 501.00 are not paid, still `manager`; total 28.00.
* BUSINESS 8 (90 days): submitted 2026-07-01. 2026-04-02 is 90 days before (28 + 31 + 30 + 1): paid. 2026-04-01 is 91.
"""
import copy, json
from datetime import date, timedelta


def eur(s):
    return {"amount": s, "currency": "EUR"}


def rates(full="28.00", partial="14.00", hotel="110.00", local="40.00", manager="500.00", director="2000.00"):
    return dict(zip(("full_rate", "partial_rate", "hotel_cap", "local_cap", "manager_limit", "director_limit"),
                    map(eur, (full, partial, hotel, local, manager, director))))


def meals(day, which):
    """`which` holds some of the letters b, l, d."""
    return {"day": day, "breakfast": "b" in which, "lunch": "l" in which, "dinner": "d" in which}


def rec(number, day, kind, amount, nights=0):
    return {"receipt_id": number, "day": day, "kind": kind, "amount": eur(amount), "nights": nights}


def claim(first, last, submitted, receipts, provided=(), advance="0.00", **r):
    return {"first_day": first, "last_day": last, "submitted_on": submitted, "rates": rates(**r), "advance": eur(advance),
            "meals": list(provided), "receipts": receipts}


PUBLIC = [
 ("three days with a train, a hotel, and one breakfast provided",
  claim("2026-03-09", "2026-03-11", "2026-03-16", [rec("B-1", "2026-03-09", "ticket", "89.90"), rec("B-2", "2026-03-09", "hotel", "210.00", 2)],
        [meals("2026-03-10", "b")], "200.00")),
 ("one day, a restaurant bill that is not paid, money back to the company",
  claim("2026-04-14", "2026-04-14", "2026-04-20", [rec("B-1", "2026-04-14", "local", "31.50"), rec("B-2", "2026-04-14", "meal", "46.00")], advance="100.00")),
 ("a taxi the day after the trip: refused",
  claim("2026-04-21", "2026-04-22", "2026-04-27", [rec("B-1", "2026-04-23", "local", "18.00")])),
]


def long_trip():
    """24 days, 30 receipts: every kind, taxis on the same days, hotels above and below the cap."""
    first = date(2026, 1, 12)
    on = lambda n: (first + timedelta(days=n)).isoformat()
    receipts = [rec("L-01", "2025-12-18", "ticket", "412.30"), rec("L-02", on(0), "hotel", "545.00", 5), rec("L-03", on(5), "hotel", "560.10", 5),
                rec("L-04", on(10), "hotel", "109.99", 1), rec("L-05", on(11), "hotel", "1331.00", 12)]
    for i in range(25):
        kind = ["local", "local", "meal", "local", "ticket"][i % 5]
        receipts.append(rec(f"L-{i + 6:02}", on((i * 7) % 12 * 2 % 24), kind, f"{9 + (i * 13) % 31}.{(i * 37) % 100:02}"))
    provided = [meals(on(n), w) for n, w in ((0, "d"), (1, "bl"), (4, "bld"), (7, "b"), (12, "ld"), (23, "b"))]
    return claim(on(0), on(23), "2026-04-01", receipts, provided, "2500.00", full="33.33", partial="16.67", director="3000.00")


BUSINESS = [
 ("meals provided on the first and the last day: the reduction is a percentage of the full rate, and not below zero (tempting: of the partial rate)",
  ["R1", "R2"], claim("2026-03-09", "2026-03-10", "2026-03-16", [], [meals("2026-03-09", "b"), meals("2026-03-10", "bl")], "50.00")),
 ("a one-day trip with breakfast provided: one partial day (tempting: two partial days, or a full one)",
  ["R1", "R2"], claim("2026-03-09", "2026-03-09", "2026-03-16", [rec("B-1", "2026-03-09", "ticket", "64.10")], [meals("2026-03-09", "b")])),
 ("each reduction is rounded by itself (tempting: round the sum of the day)",
  ["R2"], claim("2026-03-09", "2026-03-12", "2026-03-16", [], [meals("2026-03-10", "ld"), meals("2026-03-11", "b")], full="28.34", partial="14.17")),
 ("the local cap is for the day, used up in the order of the claim (tempting: the cap for each receipt)",
  ["R4"], claim("2026-03-10", "2026-03-11", "2026-03-16", [rec("B-1", "2026-03-10", "local", "25.00"), rec("B-2", "2026-03-11", "local", "39.99"),
        rec("B-3", "2026-03-10", "local", "22.50"), rec("B-4", "2026-03-10", "local", "6.00")])),
 ("the hotel cap is for each receipt: 90.00 and 260.00 for one and two nights (tempting: 350.00 against 330.00 for three nights)",
  ["R3", "R7"], claim("2026-03-09", "2026-03-12", "2026-03-16", [rec("B-1", "2026-03-09", "hotel", "90.00", 1), rec("B-2", "2026-03-10", "hotel", "260.00", 2)])),
 ("receipts we do not pay still count for the approval (tempting: approval by what is paid)",
  ["R5", "R7"], claim("2026-03-09", "2026-03-10", "2026-03-16", [rec("B-1", "2026-03-09", "meal", "501.00")])),
 ("the allowance does not count for the approval: 500.00 claimed is exactly the limit (tempting: add the allowances)",
  ["R7"], claim("2026-03-09", "2026-03-13", "2026-03-16", [rec("B-1", "2026-03-09", "ticket", "500.00")])),
 ("90 days before the submission is paid, 91 days is late (tempting: count to the end of the trip)",
  ["R6"], claim("2026-04-01", "2026-04-02", "2026-07-01", [rec("B-1", "2026-04-01", "local", "12.00"), rec("B-2", "2026-04-02", "local", "13.00")])),
 ("an early ticket is late though the trip is not, and still counts for the approval",
  ["R5", "R6", "R7"], claim("2026-06-15", "2026-06-16", "2026-06-20", [rec("B-1", "2026-03-10", "ticket", "480.00"), rec("B-2", "2026-06-15", "ticket", "35.00")])),
 ("one hotel receipt cut by a cent: the manager must approve, small as the claim is (tempting: none)",
  ["R3", "R7"], claim("2026-03-09", "2026-03-10", "2026-03-16", [rec("B-1", "2026-03-09", "hotel", "110.01", 1)])),
 ("a late hotel receipt above the cap: nothing is paid, the manager must approve",
  ["R3", "R6", "R7"], claim("2026-01-05", "2026-01-07", "2026-04-30", [rec("B-1", "2026-01-05", "hotel", "230.00", 2)], advance="150.00")),
 ("above the director limit by a cent; a cut hotel does not bring it back to the manager",
  ["R7"], claim("2026-03-09", "2026-03-11", "2026-03-16", [rec("B-1", "2026-03-09", "hotel", "240.00", 2), rec("B-2", "2026-03-02", "ticket", "1760.01")], advance="2000.00")),
 ("exactly the director limit is still for the manager (tempting: director at the limit)",
  ["R7"], claim("2026-03-09", "2026-03-11", "2026-03-16", [rec("B-1", "2026-03-09", "hotel", "220.00", 2), rec("B-2", "2026-03-02", "ticket", "1780.00")])),
 ("the total is exactly the advance: nobody owes anything",
  ["R8"], claim("2026-03-09", "2026-03-10", "2026-03-10", [rec("B-1", "2026-03-10", "local", "22.00")], advance="50.00")),
 ("all meals provided every day over the turn of the month",
  ["R1", "R2"], claim("2026-02-26", "2026-03-02", "2026-03-05", [], [meals(d, "bld") for d in ("2026-02-26", "2026-02-27", "2026-02-28", "2026-03-01", "2026-03-02")], full="28.01", partial="14.01")),
 ("a trip of 24 days with 30 receipts",
  ["R1", "R2", "R3", "R4", "R5", "R7", "R8"], long_trip()),
 ("the same trip submitted three weeks later: the first weeks are late",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"], {**long_trip(), "submitted_on": "2026-04-22"}),
]


def changed(document, *path_and_value):
    *path, value = path_and_value
    d = copy.deepcopy(document)
    at = d
    for k in path[:-1]:
        at = at[k]
    if value is None:
        del at[path[-1]]
    else:
        at[path[-1]] = value
    return d


GOOD = PUBLIC[0][1]
BAD = [
 ("amount as number", "a receipt amount written as a number", changed(GOOD, "receipts", 0, "amount", "amount", 89.9)),
 ("third decimal", "a receipt amount finer than a cent", changed(GOOD, "receipts", 0, "amount", "amount", "89.905")),
 ("unknown field", "a comment on a receipt, which the document does not have", changed(GOOD, "receipts", 0, "comment", "return trip")),
 ("key twice", "the advance written twice", json.dumps(GOOD, indent=1).replace('"meals"', '"advance": {"amount": "0.00", "currency": "EUR"},\n "meals"')),
 ("other currency", "a receipt in Swiss francs", changed(GOOD, "receipts", 0, "amount", "currency", "CHF")),
 ("missing field", "a receipt without its number of nights", changed(GOOD, "receipts", 0, "nights", None)),
 ("broken rule", "a hotel dated before the trip: only a ticket may be", changed(GOOD, "receipts", 1, "day", "2026-03-08")),
 ("broken rule", "a ticket dated after the trip", changed(GOOD, "receipts", 0, "day", "2026-03-12")),
 ("broken rule", "a ticket with nights", changed(GOOD, "receipts", 0, "nights", 1)),
 ("broken rule", "meals provided on a day after the trip", changed(GOOD, "meals", 0, "day", "2026-03-12")),
 ("broken rule", "a receipt number that is there twice", changed(GOOD, "receipts", 1, "receipt_id", "B-1")),
 ("impossible date", "a claim submitted on 31 April", changed(PUBLIC[1][1], "submitted_on", "2026-04-31")),
 ("text as yes or no", "breakfast written as a text", changed(GOOD, "meals", 0, "breakfast", "true")),
]
