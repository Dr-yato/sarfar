"""The documents of t53 (see make_rules_cases.py). The expected results come from ref.py.

Worked out by hand, from the ticket alone:

* PUBLIC 2: 12,000.00 / 48 = 250.00 a month from July 2024. 18 months by the end of 2025: 7,500.00 left. January to
  April: 1,000.00. 6,500.00 left on 5 May, 6,000.00 received: -500.00.
* BUSINESS 1 (the 15th): 1,200.00 over 12 months. Bought 15 March: March to December, 1,000.00. 16 March: 900.00.
* BUSINESS 2 (accumulated, then rounded): 1,000.00 over 36 months. 12 months 333.33, 24 months 666.67: 333.34 in 2025.
* BUSINESS 3 (the new life is the whole life): 12,000.00 over 48 months from January 2023, 24 months = 6,000.00 by the end
  of 2024. New life 72, so 48 are left: 125.00 a month, 1,500.00 in 2025, closing 4,500.00. Read as 72 months still to
  come: 1,000.00. From the month of the decision: 1,250.00 + 7 x 107.14.
* BUSINESS 4 (rounding afresh after the change): from April 2023, 21 months by the end of 2024: 9,000.01 x 21 / 84 =
  2,250.0025 -> 2,250.00; book value 7,750.00. 6,750.01 over 60 - 21 = 39 months: 12
  months 2,076.926 -> 2,076.93, 24 months 4,153.852 -> 4,153.85. So 2026: opening 5,673.07, depreciation 2,076.92,
  closing 3,596.15.
* BUSINESS 17, added later (afresh from the rounded value): 333.33 in 2024, 666.67 over 72 - 12 = 60 months, 12 months 133.334 ->
  133.33, closing 533.34.
* BUSINESS 7 (sold in January): 18,000.00 over 60 months, 24 gone: 10,800.00 left, no depreciation, gain 200.00.
* BUSINESS 12 (change and sale in one year): 9,600.00 over 48 months: 2,400.00 in 2024. 7,200.00 over 36 - 12 = 24
  months: 300.00. January to August 2,400.00; 4,800.00 left, 5,000.00 received: 200.00.
"""
import copy, json


def eur(s):
    return {"amount": s, "currency": "EUR"}


def asset(number, cost, residual, bought, months, change=None, sale=None):
    return {"asset_id": number, "cost": eur(cost), "residual": eur(residual), "bought_on": bought, "life_months": months,
            "life_change": change and {"decided_on": change[0], "life_months": change[1]},
            "sale": sale and {"sold_on": sale[0], "proceeds": eur(sale[1])}}


def req(year, *assets):
    return {"for_year": year, "assets": list(assets)}


PUBLIC = [
 ("a van bought in the year", req(2025, asset("F-100 Van", "24000.00", "6000.00", "2025-03-10", 60))),
 ("a press sold in the year at a loss", req(2026, asset("F-200 Press", "12000.00", "0.00", "2024-06-20", 48, sale=("2026-05-05", "6000.00")))),
 ("sold before it was bought: refused", req(2026, asset("F-200 Press", "12000.00", "0.00", "2024-06-20", 48, sale=("2023-05-05", "6000.00")))),
]


def register():
    """28 assets of every kind."""
    out = []
    for i in range(28):
        year, month, day = 2019 + (i * 5) % 7, 1 + (i * 7) % 12, 1 + (i * 11) % 28
        months = [36, 60, 48, 96, 156, 72][i % 6]
        change = sale = None
        if i % 4 == 1:
            change = (f"{2025 if i % 8 == 1 else 2026}-{[5, 9, 2][i % 3]:02}-17", 120 + i)
        if i % 5 == 2:
            sale = (f"{[2025, 2026, 2025][i % 3]}-{2 + (i * 5) % 11:02}-{1 + i:02}", f"{100 * i + 37}.50")
        out.append(asset(f"R-{i + 1:03}", f"{900 + (i * 1733) % 20011}.{(i * 29) % 100:02}", f"{(i % 3) * 125}.00",
                         f"{year}-{month:02}-{day:02}", months, change, sale))
    return out


BUSINESS = [
 ("bought on the 15th and on the 16th: the month counts for the first only (boundary)",
  ["R1"], req(2025, asset("A-1", "1200.00", "0.00", "2025-03-15", 12), asset("A-2", "1200.00", "0.00", "2025-03-16", 12))),
 ("a third of a cent: 333.34 in the second year (tempting: a rounded monthly or yearly amount, 333.33)",
  ["R2"], req(2025, asset("A-1", "1000.00", "0.00", "2024-01-10", 36))),
 ("a longer useful life is counted from the first month and works from 1 January (tempting: 72 months from now on, or from the month of the decision, or from the start)",
  ["R3"], req(2025, asset("A-1", "12000.00", "0.00", "2023-01-05", 48, ("2025-06-20", 72)))),
 ("the year after a shorter useful life was decided: accumulation starts afresh at the change",
  ["R2", "R3"], req(2026, asset("A-1", "10000.00", "999.99", "2023-03-28", 84, ("2025-11-03", 60)))),
 ("a change decided the year after does not affect the schedule yet (tempting: use it)",
  ["R4"], req(2025, asset("A-1", "12000.00", "0.00", "2023-01-05", 48, ("2026-01-02", 72)))),
 ("a change decided in the year of purchase replaces the old life",
  ["R3"], req(2025, asset("A-1", "8400.00", "0.00", "2025-05-04", 60, ("2025-12-30", 84)))),
 ("sold in January: no depreciation in the year (tempting: the month of the sale counts)",
  ["R5"], req(2026, asset("A-1", "18000.00", "0.00", "2024-01-12", 60, sale=("2026-01-31", "11000.00")))),
 ("bought and sold in one year, and bought and sold in one month",
  ["R5", "R6"], req(2025, asset("A-1", "3000.00", "0.00", "2025-02-14", 30, sale=("2025-07-01", "2000.00")), asset("A-2", "500.00", "20.00", "2025-08-01", 24, sale=("2025-08-29", "500.00")))),
 ("fully depreciated and still owned: on the schedule at the residual value (tempting: left out)",
  ["R6"], req(2025, asset("A-1", "7000.00", "1.00", "2018-04-02", 60), asset("A-2", "650.00", "0.00", "2020-10-20", 36))),
 ("sold the year before, bought the year after: neither is on the schedule",
  ["R6"], req(2025, asset("A-1", "4000.00", "0.00", "2022-01-02", 60, sale=("2024-12-31", "1000.00")), asset("A-2", "5000.00", "0.00", "2024-02-01", 50), asset("A-3", "900.00", "0.00", "2026-01-01", 36))),
 ("sold only after the year: on the schedule, no gain or loss yet (tempting: show it)",
  ["R5", "R6"], req(2025, asset("A-1", "4800.00", "0.00", "2024-02-01", 48, sale=("2026-02-10", "1500.00")))),
 ("change of life and sale in the same year",
  ["R3", "R5"], req(2025, asset("A-1", "9600.00", "0.00", "2024-01-02", 48, ("2025-03-01", 36), ("2025-09-12", "5000.00")))),
 ("bought on 20 December: an addition without depreciation; the last months of another asset's life",
  ["R1", "R2"], req(2025, asset("A-1", "3600.00", "0.00", "2025-12-20", 36), asset("A-2", "2000.00", "150.00", "2022-05-16", 36))),
 ("the same asset a year later: the first month is January, a change decided then finds no month gone",
  ["R1", "R3"], req(2026, asset("A-1", "3600.00", "0.00", "2025-12-20", 36, ("2026-02-02", 24)))),
 ("a longer life for an asset already fully depreciated: nothing is left to spread (tempting: depreciation starts again)",
  ["R3"], req(2025, asset("A-1", "2400.00", "400.00", "2021-01-04", 24, ("2025-05-05", 120)))),
 ("sold after the end of its life for less than the residual value",
  ["R5"], req(2025, asset("A-1", "15000.00", "2500.00", "2019-06-01", 60, sale=("2025-10-08", "1999.99")))),
 ("the change starts from the rounded book value of 666.67: 133.33 (tempting: go on from the exact third of a cent, 133.34)",
  ["R2", "R3"], req(2025, asset("A-1", "1000.00", "0.00", "2024-01-10", 36, ("2025-04-01", 72)))),
 ("exactly half a cent is rounded up: 600.005 -> 600.01 (tempting: banker's rounding, 600.00)",
  ["R2"], req(2024, asset("A-1", "1200.01", "0.00", "2024-01-10", 24))),
 ("no assets at all", ["R7"], req(2025)),
 ("a register of 28 assets, schedule for 2025", ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], req(2025, *register())),
 ("the same register, schedule for 2026", ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], req(2026, *register())),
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


GOOD = PUBLIC[1][1]
BAD = [
 ("amount as number", "a cost written as a number", changed(GOOD, "assets", 0, "cost", "amount", 12000)),
 ("third decimal", "proceeds finer than a cent", changed(GOOD, "assets", 0, "sale", "proceeds", "amount", "6000.001")),
 ("unknown field", "a location, which the document does not have", changed(GOOD, "assets", 0, "location", "Hall 2")),
 ("key twice", "the useful life written twice", json.dumps(GOOD, indent=1).replace('"life_change"', '"life_months": 60,\n   "life_change"')),
 ("other currency", "a cost in US dollars", changed(GOOD, "assets", 0, "cost", "currency", "USD")),
 ("missing field", "an asset without a residual value", changed(GOOD, "assets", 0, "residual", None)),
 ("broken rule", "a new useful life of 24 months when exactly 24 have gone by", req(2025, asset("A-1", "12000.00", "0.00", "2023-01-05", 48, ("2025-06-20", 24)))),
 ("broken rule", "a new useful life that has run out, decided only after the year of the schedule (tempting: look at it only when it takes effect)",
  req(2022, asset("A-1", "12000.00", "0.00", "2020-01-05", 96, ("2024-06-20", 36)))),
 ("broken rule", "a new useful life that had run out, of an asset sold before the year (tempting: skip the asset first)",
  req(2025, asset("A-1", "500.00", "0.00", "2024-01-05", 48), asset("A-2", "12000.00", "0.00", "2019-01-05", 96, ("2023-06-20", 40), ("2023-08-01", "10.00")))),
 ("broken rule", "a change of life decided after the sale", req(2025, asset("A-1", "12000.00", "0.00", "2023-01-05", 48, ("2025-06-20", 60), ("2025-06-19", "4000.00")))),
 ("broken rule", "a residual value above the cost", changed(GOOD, "assets", 0, "residual", "amount", "12000.01")),
 ("broken rule", "an asset that is there twice", req(2025, asset("A-1", "500.00", "0.00", "2024-01-05", 48), asset("A-1", "500.00", "0.00", "2024-01-05", 48))),
 ("impossible date", "bought on 29 February 2025", changed(GOOD, "assets", 0, "bought_on", "2025-02-29")),
 ("decimal point in a whole number", "a useful life of 48.0 months", changed(GOOD, "assets", 0, "life_months", 48.0)),
]
