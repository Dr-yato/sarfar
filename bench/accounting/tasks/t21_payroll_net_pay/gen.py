"""Rows for t21_payroll_net_pay: (why, [rule ids], input). The first two are the public examples."""
from decimal import Decimal


def call(m, inp):
    p = m.payslip(Decimal(inp["cash"]), Decimal(inp["benefit"]), Decimal(inp["refunds"]), Decimal(inp["allowance"]))
    return [str(p.social), str(p.taxable), str(p.tax), str(p.net)]


def pay(cash, allowance, benefit="0.00", refunds="0.00"):
    return {"cash": cash, "benefit": benefit, "refunds": refunds, "allowance": allowance}


ROWS = [
 ("public example 1", [], pay("3000.00", "1000.00")),
 ("public example 2", [], pay("4200.00", "900.00")),
 ("pay above the ceiling: contribution on 6,000.00 only (558.00, not 744.00); all three bands",
  ["R2", "R4", "R5"], pay("8000.00", "1000.00")),
 ("benefit in kind pushes gross over the ceiling: 558.00 (cash only would give 539.40)",
  ["R1", "R2", "R7"], pay("5800.00", "1000.00", benefit="450.00")),
 ("benefit in kind is taxed and carries contribution but is not paid out",
  ["R1", "R3", "R7"], pay("2500.00", "1000.00", benefit="380.00")),
 ("expense refund: no contribution, no tax, added to net pay",
  ["R6", "R7"], pay("3100.00", "1000.00", refunds="245.60")),
 ("allowance larger than pay: taxable 0, tax 0 (never a negative tax)",
  ["R3", "R7"], pay("900.00", "1200.00")),
 ("contribution half cent: 3,225.00 x 9.3% = 299.925 -> 299.93 (half-even gives 299.92)",
  ["R2"], pay("3225.00", "1000.00")),
 ("taxable 1,377.52 drops the cents to 1,377 (rounding gives 1,378)",
  ["R3", "R5"], pay("2345.67", "750.00")),
 ("tax 250.825 rounds down to 250.82",
  ["R4", "R5"], pay("3300.00", "990.00")),
 ("no allowance, first band only",
  ["R3", "R4"], pay("1500.00", "0.00")),
 ("high earner with benefit and refund: ceiling, three bands, net without the benefit",
  ["R1", "R2", "R4", "R5", "R6", "R7"], pay("12345.67", "1150.00", benefit="512.30", refunds="89.90")),
 ("benefit in kind alone lifts taxable pay into the second band",
  ["R1", "R4", "R7"], pay("2600.00", "450.00", benefit="275.50")),
 ("allowance with cents; taxable 4,998.79 drops to 4,998",
  ["R3", "R4", "R5"], pay("6100.00", "543.21")),
 ("zero cash pay with only a refund: nothing deducted",
  ["R6", "R7"], pay("0.00", "1000.00", refunds="120.00")),
 ("refund and benefit together, contribution half cent below the ceiling (5,535.00 x 9.3% = 514.755 -> 514.76)",
  ["R1", "R2", "R6", "R7"], pay("5200.00", "1100.00", benefit="335.00", refunds="42.10")),
]
