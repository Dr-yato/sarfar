"""Input rows of t10 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    pays = [m.Payment(Decimal(a), Decimal(r)) for a, r in inp["payments"]]
    try:
        v = m.settle(m.Invoice(Decimal(inp["amount"]), inp["currency"], Decimal(inp["booked_eur"])), pays)
    except ValueError:
        return "ERROR"
    return [f"{l.eur_received} {l.cleared_eur} {l.difference}" for l in v.lines] + [f"{v.open_amount} {v.open_eur}"]


def inv(cur, amount, booked, *pays):
    return {"currency": cur, "amount": amount, "booked_eur": booked, "payments": [list(p) for p in pays]}


ROWS = [
 ("public example 1", [], inv("USD", "10000.00", "9199.63", ("4000.00", "1.0500"), ("6000.00", "1.1000"))),
 ("public example 2", [], inv("JPY", "1500000", "9202.45", ("600000", "165.20"))),
 ("one payment of the whole invoice at a weaker USD: the whole booked amount is cleared, and the difference is a loss",
  ["R1", "R4", "R6"], inv("USD", "2500.00", "2314.81", ("2500.00", "1.1050"))),
 ("paid in full at the booking-day rate: no difference",
  ["R1", "R4", "R6"], inv("USD", "10000.00", "9199.63", ("10000.00", "1.0870"))),
 ("three equal payments: the last one clears the 916.66 that is left, not another 916.67",
  ["R3", "R4"], inv("USD", "3000.00", "2750.00", ("1000.00", "1.0800"), ("1000.00", "1.0750"), ("1000.00", "1.0990"))),
 ("two part payments, invoice still open: the second clears 2,500/6,000 of the booked amount (2,304.15), not 2,500/4,500 of what was open (2,304.14)",
  ["R3", "R7"], inv("USD", "6000.00", "5529.95", ("1500.00", "1.0920"), ("2500.00", "1.0795"))),
 ("EUR received is exactly 2,500.025 and rounds to 2,500.03 (half-even gives 2,500.02)",
  ["R1", "R2"], inv("AUD", "10000.00", "6119.95", ("4000.04", "1.6000"))),
 ("booked amount cleared is exactly 2,883.505 and rounds to 2,883.51 (half-even gives 2,883.50)",
  ["R2", "R3"], inv("GBP", "5000.00", "5767.01", ("2500.00", "0.8500"))),
 ("a rate below 1 (GBP): the EUR received are more than the GBP paid",
  ["R1", "R3", "R4"], inv("GBP", "8450.00", "9837.02", ("3000.00", "0.8615"), ("5450.00", "0.8532"))),
 ("no payments yet: everything is still open",
  ["R7"], inv("USD", "4321.00", "3975.16")),
 ("a single payment one cent above the invoice amount is rejected",
  ["R5"], inv("USD", "2500.00", "2314.81", ("2500.01", "1.0850"))),
 ("the second payment is smaller than the invoice but larger than what is still open: rejected",
  ["R5"], inv("USD", "2500.00", "2314.81", ("1500.00", "1.0850"), ("1200.00", "1.0900"))),
 ("a payment after the invoice is already settled is rejected",
  ["R5"], inv("CHF", "7300.00", "7765.96", ("7300.00", "0.9550"), ("50.00", "0.9550"))),
 ("the last payment is exactly the open amount, to the cent: accepted, and it clears the rest",
  ["R4", "R5"], inv("USD", "1234.56", "1135.33", ("400.00", "1.0790"), ("834.56", "1.0912"))),
 ("JPY invoice (no decimals) paid in two parts",
  ["R1", "R3", "R4"], inv("JPY", "2480000", "15214.72", ("1000000", "161.35"), ("1480000", "166.10"))),
 ("KWD invoice (three decimals), part payment: the open amount keeps its fils",
  ["R1", "R3", "R7"], inv("KWD", "12500.000", "37313.43", ("4000.500", "0.3362"))),
 ("five payments of different sizes: each part payment is rounded on its own and the last one takes the rest",
  ["R2", "R3", "R4", "R6"], inv("USD", "18750.00", "17201.83", ("1250.00", "1.0885"), ("6250.00", "1.0790"), ("3125.00", "1.1010"), ("625.00", "1.0940"), ("7500.00", "1.0868"))),
 ("the difference is taken from the two rounded figures: 930.23 - 916.67 = 13.56 (rounding the unrounded difference gives 13.57)",
  ["R6"], inv("USD", "3000.00", "2750.00", ("1000.00", "1.0750"))),
]
