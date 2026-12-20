"""Input rows of t25 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    v = m.commission_statement(inp["quarter"], [Decimal(a) for a in inp["sales"]],
                               [m.SalesReturn(Decimal(a), q) for a, q in inp["returns"]],
                               {q: Decimal(a) for q, a in inp["earlier_sales"].items()}, Decimal(inp["brought_forward"]))
    return [str(x) for x in (v.net_sales, v.commission, v.clawback, v.payout, v.carried_forward)]


def st(quarter, sales, returns=(), earlier=None, bf="0.00"):
    return {"quarter": quarter, "sales": list(sales), "returns": [list(r) for r in returns],
            "earlier_sales": earlier or {}, "brought_forward": bf}


ROWS = [
 ("public example 1", [], st("2025-Q3", ["80000.00", "95000.00", "45000.00"])),
 ("public example 2", [], st("2025-Q3", ["60000.00", "30000.00"], [("5000.00", "2025-Q3"), ("20000.00", "2025-Q2")], {"2025-Q2": "110000.00"})),
 ("first band: 2% of 50,000.25 is exactly 1,000.005 and rounds up to 1,000.01 (half-even gives 1,000.00); boundary on commercial rounding",
  ["R1", "R3"], st("2025-Q1", ["20000.10", "30000.15"])),
 ("second band: 3.5% of the 3.00 above 100,000.00 is exactly 0.105, so 2,000.11 (half-even gives 2,000.10); boundary on commercial rounding",
  ["R1", "R3"], st("2025-Q1", ["100003.00"])),
 ("the bands apply to the quarter's total, not to each invoice: 3 x 60,000.00 earns 4,800.00 (2% of each invoice would be 3,600.00)",
  ["R1"], st("2025-Q2", ["60000.00", "60000.00", "60000.00"])),
 ("over the cap: 400,000.00 would earn 14,750.00 and is capped at 12,000.00",
  ["R1", "R2"], st("2025-Q4", ["180000.00", "220000.00"])),
 ("a return of this quarter's goods reduces the sales before the bands: 120,000.00 - 30,000.00 = 90,000.00 earns 1,800.00, and there is no clawback",
  ["R4"], st("2025-Q2", ["70000.00", "50000.00"], [("30000.00", "2025-Q2")])),
 ("a return of last quarter's goods comes off the top of that quarter: 2,700.00 - 1,800.00 = 900.00 (not 600.00 at 2% or 1,050.00 at 3.5%), and this quarter's sales stay 150,000.00",
  ["R5"], st("2025-Q2", ["150000.00"], [("30000.00", "2025-Q1")], {"2025-Q1": "120000.00"})),
 ("two returns to the same earlier quarter are taken out together: 3,050.00 - 1,700.00 = 1,350.00 (each on its own from 130,000.00 gives 700.00 + 875.00 = 1,575.00)",
  ["R5", "R6"], st("2025-Q3", ["90000.00", "35500.00"], [("20000.00", "2025-Q2"), ("25000.00", "2025-Q2")], {"2025-Q2": "130000.00"})),
 ("returns to two earlier quarters and one of this quarter's goods, in mixed order: each earlier quarter is recalculated on its own (380.00 + 400.00)",
  ["R4", "R5", "R6"], st("2025-Q4", ["200000.00"], [("12000.00", "2025-Q2"), ("8000.00", "2025-Q3"), ("2500.00", "2025-Q4"), ("4000.00", "2025-Q2")],
                         {"2025-Q2": "104000.00", "2025-Q3": "260000.00"})),
 ("the earlier quarter was far over the cap: 370,000.00 still earns 12,000.00, so nothing is clawed back (5% of 30,000.00 would be 1,500.00)",
  ["R7"], st("2026-Q1", ["80000.00"], [("30000.00", "2025-Q4")], {"2025-Q4": "400000.00"})),
 ("the earlier quarter was over the cap and the return brings it under: 12,000.00 was paid and 300,000.00 earns 9,750.00, so 2,250.00 (not 14,750.00 - 9,750.00 = 5,000.00)",
  ["R7"], st("2026-Q1", ["210000.00"], [("100000.00", "2025-Q4")], {"2025-Q4": "400000.00"})),
 ("the cap comes before the deductions: 365,000.00 earns 13,000.00, capped at 12,000.00, less the clawback of 900.00 = 11,100.00 (capping after the deduction gives 12,000.00)",
  ["R2", "R8"], st("2025-Q2", ["365000.00"], [("30000.00", "2025-Q1")], {"2025-Q1": "120000.00"})),
 ("the clawback (900.00) is more than the commission (250.00): the payout is 0.00 and 650.00 is carried forward",
  ["R5", "R9"], st("2025-Q2", ["12500.00"], [("30000.00", "2025-Q1")], {"2025-Q1": "120000.00"})),
 ("a shortfall brought forward is deducted from the commission: 1,900.00 - 650.00",
  ["R10"], st("2025-Q3", ["95000.00"], [], {}, "650.00")),
 ("shortfall brought forward plus a new clawback are more than the commission: 600.00 - 200.00 - 450.50 leaves 50.50 to carry forward",
  ["R9", "R10"], st("2025-Q3", ["30000.00"], [("10000.00", "2025-Q1")], {"2025-Q1": "60000.00"}, "450.50")),
 ("the clawback is the difference of two commissions as paid: 1,200.01 - 1,000.00 = 200.01 (2% of the 10,000.10 returned is 200.002, which rounds to 200.00)",
  ["R3", "R5"], st("2025-Q2", ["75000.00"], [("10000.10", "2025-Q1")], {"2025-Q1": "60000.30"})),
 ("no sales this quarter, only a return of last quarter's goods: nothing is paid and the clawback of 120.00 is carried forward",
  ["R5", "R9"], st("2025-Q2", [], [("6000.00", "2025-Q1")], {"2025-Q1": "40000.00"})),
]
