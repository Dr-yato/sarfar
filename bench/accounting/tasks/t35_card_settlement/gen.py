"""Input rows of t35 (the first two are the public examples) and how the reference is called.
A contract is [percent, fixed, minimum, chargeback fee]; a transaction is [reference, kind, amount]."""
from decimal import Decimal


def call(m, inp):
    p, f, mn, cb = inp["contract"]
    s = m.settle_day(m.Contract(Decimal(p), Decimal(f), Decimal(mn), Decimal(cb)),
                     [m.Transaction(r, k, Decimal(a)) for r, k, a in inp["transactions"]], Decimal(inp["carried"]))
    return [str(x) for x in s.fees] + [str(x) for x in (s.sales, s.refunds, s.chargebacks, s.total_fees, s.payout, s.carried_forward)]


STD = ["1.40", "0.10", "0.25", "15.00"]


def day(contract, *txs, carried="0.00"):
    return {"contract": list(contract), "transactions": [list(t) for t in txs], "carried": carried}


ROWS = [
 ("public example 1", [], day(STD, ("S1", "sale", "100.00"), ("S2", "sale", "10.00"), ("R1", "refund", "20.00"))),
 ("public example 2", [], day(["2.50", "0.00", "0.00", "20.00"], ("A", "sale", "200.00"), ("B", "chargeback", "50.00"), carried="-30.00")),
 ("1.50% of 35.00 is 0.525 and rounds to 0.53 (banker's rounding gives 0.52)",
  ["R1", "R2"], day(["1.50", "0.00", "0.00", "15.00"], ("S1", "sale", "35.00"))),
 ("three sales of 12.30: each fee is 0.17 + 0.10 = 0.27, total 0.81 (rounding the percentage on the total gives 0.82)",
  ["R1", "R3"], day(STD, ("S1", "sale", "12.30"), ("S2", "sale", "12.30"), ("S3", "sale", "12.30"))),
 ("ten sales of 17.50: 0.245 rounds up to 0.25 on each, fee 0.35 each and 3.50 in all (on the total: 3.45; half-even: 3.40)",
  ["R1", "R2", "R3"], day(STD, *[(f"S{i}", "sale", "17.50") for i in range(1, 11)])),
 ("the minimum applies to the whole fee: 8.00 gives 0.11 + 0.10 = 0.21, so 0.25 (not 0.11 raised to 0.25 plus 0.10 = 0.35)",
  ["R4"], day(STD, ("S1", "sale", "8.00"))),
 ("a fee just above the minimum stays as it is: 11.10 gives 0.16 + 0.10 = 0.26",
  ["R1", "R4"], day(STD, ("S1", "sale", "11.10"))),
 ("a sale refunded the same day: the fee 0.80 stays, the refund carries no negative fee, so 0.80 is carried forward",
  ["R5", "R7", "R8"], day(STD, ("S1", "sale", "50.00"), ("R1", "refund", "50.00"))),
 ("a chargeback costs its amount plus the flat chargeback fee, with no percentage fee on it",
  ["R6", "R7"], day(STD, ("S1", "sale", "500.00"), ("C1", "chargeback", "120.00"))),
 ("the amount owed from earlier is larger than today's net: pay nothing and carry the rest (-0.65)",
  ["R7", "R8"], day(STD, ("S1", "sale", "25.00"), ("S2", "sale", "1.20"), carried="-26.15")),
 ("the amount owed from earlier is exactly today's net: payout 0.00 and nothing carried",
  ["R7", "R8"], day(STD, ("S1", "sale", "100.00"), carried="-98.50")),
 ("refunds larger than the day's sales with an earlier debt: the two negatives add up in the amount carried forward",
  ["R5", "R7", "R8"], day(STD, ("S1", "sale", "30.00"), ("R1", "refund", "45.00"), carried="-10.00")),
 ("no transactions on the day: the amount owed is carried forward unchanged",
  ["R7", "R8"], day(STD, carried="-12.00")),
 ("contract without a fixed part and a minimum of 0.50: a 5.00 sale pays 0.50; a 40.00 sale pays 2.9% = 1.16",
  ["R1", "R4"], day(["2.90", "0.00", "0.50", "25.00"], ("S1", "sale", "5.00"), ("S2", "sale", "40.00"))),
 ("a large sale: 1.75% of 12,345.67 is 216.049225, so 216.05 + 0.25 = 216.30",
  ["R1"], day(["1.75", "0.25", "0.50", "15.00"], ("S1", "sale", "12345.67"))),
 ("a mixed day: sales, a refund and two chargebacks in any order, fees per line and all totals positive",
  ["R1", "R3", "R5", "R6", "R7", "R9"], day(["0.95", "0.08", "0.20", "17.50"], ("S1", "sale", "64.99"), ("C1", "chargeback", "89.00"),
                                             ("S2", "sale", "1234.56"), ("R1", "refund", "19.99"), ("S3", "sale", "9.95"),
                                             ("C2", "chargeback", "15.00"), ("S4", "sale", "310.40"))),
 ("chargebacks alone make the day negative: payout 0.00 and the shortfall, fees included, carried forward",
  ["R6", "R8"], day(STD, ("S1", "sale", "40.00"), ("C1", "chargeback", "60.00"), carried="-5.00")),
]
