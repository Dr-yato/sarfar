from decimal import Decimal


def asset(cost, residual, life, year, month):
    return {"cost": cost, "residual": residual, "life": life, "year": year, "month": month}


def call(m, inp):
    r = m.depreciation_schedule(Decimal(inp["cost"]), Decimal(inp["residual"]), inp["life"], inp["year"], inp["month"])
    return [f"{y.year} {y.depreciation} {y.book_value}" for y in r]


ROWS = [
 ("public example 1", [], asset("12000.00", "0.00", 5, 2025, 3)),
 ("public example 2", [], asset("30000.00", "6000.00", 6, 2024, 1)),
 ("a cost of exactly 800.00 is a low-value asset: expensed in full in the year of purchase", ["R7"],
  asset("800.00", "0.00", 5, 2025, 6)),
 ("800.01 is over the limit and is depreciated normally", ["R7", "R1", "R5"],
  asset("800.01", "0.00", 3, 2025, 1)),
 ("the limit looks at the cost (850.00), not the depreciable amount (750.00)", ["R7", "R1"],
  asset("850.00", "100.00", 5, 2025, 1)),
 ("a low-value asset bought in December is still expensed in full, not for one month", ["R7"],
  asset("799.99", "0.00", 3, 2025, 12)),
 ("bought in December: one month in the first year (not zero), and the schedule runs into a fourth year", ["R2", "R3", "R5"],
  asset("3600.00", "0.00", 3, 2025, 12)),
 ("bought in July: July to December is six months (not five)", ["R2", "R3"],
  asset("2400.00", "0.00", 2, 2025, 7)),
 ("the last year takes the rest, 833.34, so the book value ends at 0.00 (pro rata 833.33 would leave 0.01)", ["R5", "R2", "R4"],
  asset("10000.00", "0.00", 3, 2025, 4)),
 ("January, 1,000.00 over 3 years: 333.33 a year, the rest 333.34 in the last; monthly rounding (27.78 x 12) gives 333.36", ["R4", "R5", "R6"],
  asset("1000.00", "0.00", 3, 2025, 1)),
 ("rounded once per year: 5,000.00 x 9 / 84 = 535.71 (rounding the annual 714.29 first gives 535.72, the monthly 59.52 gives 535.68)", ["R4"],
  asset("5000.00", "0.00", 7, 2025, 4)),
 ("first year 2,400.60 x 2 / 48 = 100.025 rounds up to 100.03 (half-even gives 100.02); boundary on commercial rounding", ["R4", "R5"],
  asset("2400.60", "0.00", 4, 2025, 11)),
 ("full years exactly on half a cent: 1,000.05 / 2 = 500.025 gives 500.03, the last year 500.02; boundary on commercial rounding", ["R4", "R5"],
  asset("1000.05", "0.00", 2, 2024, 1)),
 ("residual value with a part first year: depreciate 20,000.00 and end at 5,000.00", ["R1", "R2", "R5"],
  asset("25000.00", "5000.00", 4, 2025, 8)),
 ("useful life 1 year, bought in November: 2 months then 10 months", ["R2", "R3", "R5"],
  asset("1200.00", "0.00", 1, 2025, 11)),
 ("useful life 1 year, bought in January: one year only", ["R3", "R5"],
  asset("999.99", "0.00", 1, 2026, 1)),
 ("long life with a residual value: 13 years from September, 14 calendar years", ["R1", "R2", "R3", "R4", "R5"],
  asset("47500.00", "2500.00", 13, 2024, 9)),
]
