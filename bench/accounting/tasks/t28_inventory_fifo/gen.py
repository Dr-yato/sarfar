"""Input rows of t28 (the first two are the public examples) and how the reference is called.
A movement is [kind, reference, quantity, invoice_amount]."""
from decimal import Decimal


def call(m, inp):
    try:
        f = m.fifo_month([m.Movement(k, ref, q, Decimal(a)) for k, ref, q, a in inp["movements"]])
    except ValueError:
        return "ERROR"
    return [str(c) for c in f.sale_costs] + [str(f.cost_of_sales), f"{f.closing_quantity} {f.closing_value}"]


def P(ref, q, a):
    return ["purchase", ref, q, a]


def S(ref, q):
    return ["sale", ref, q, "0.00"]


def R(sale, q):
    return ["return", sale, q, "0.00"]


def month(*mvs):
    return {"movements": list(mvs)}


ROWS = [
 ("public example 1", [], month(P("P1", 10, "50.00"), P("P2", 10, "60.00"), S("S1", 15))),
 ("public example 2", [], month(P("P1", 4, "20.00"), P("P2", 6, "36.00"), S("S1", 6), R("S1", 2))),
 ("3 units for 10.00 sold one at a time: 3.33, 3.33, then 3.34 because the last unit takes what is left of the lot",
  ["R1", "R3", "R4"], month(P("P1", 3, "10.00"), S("S1", 1), S("S2", 1), S("S3", 1))),
 ("the second unit of a 3-for-10.00 lot is 3.33 at the lot's unit cost, not 3.34 from the average of what is left",
  ["R1", "R3"], month(P("P1", 3, "10.00"), S("S1", 1), S("S2", 1))),
 ("4 of 7 units for 100.00 cost 57.14; rounding the unit cost to 14.29 first gives 57.16",
  ["R1", "R3"], month(P("P1", 7, "100.00"), S("S1", 4))),
 ("1 of 2 units for 10.01 is 5.005 and rounds up to 5.01 (half-even gives 5.00)",
  ["R3", "R9"], month(P("P1", 2, "10.01"), S("S1", 1))),
 ("one sale empties a partly used lot (6.66 left of 10.00 after two sales of 1.67), takes a whole lot, and part of a third: 49.06, not 49.07",
  ["R2", "R3", "R4"], month(P("P1", 6, "10.00"), S("S1", 1), S("S2", 1), P("P2", 4, "26.00"), P("P3", 5, "41.00"), S("S3", 10))),
 ("a sale of 7 when only 6 are left rejects the whole month, even after a good sale",
  ["R5"], month(P("P1", 10, "50.00"), S("S1", 4), S("S2", 7))),
 ("a sale of exactly the stock on hand is allowed and empties it to 0.00",
  ["R4", "R5"], month(P("P1", 5, "12.34"), P("P2", 3, "9.99"), S("S1", 8))),
 ("a return after a new purchase queues behind it: the next sale takes the purchase at 12.00 first (36.00), not the returned units",
  ["R6", "R7"], month(P("P1", 5, "50.00"), S("S1", 5), P("P2", 5, "60.00"), R("S1", 2), S("S2", 3))),
 ("a return before a new purchase is sold before it: 2 returned at 10.00 plus 1 new at 12.00",
  ["R6", "R7"], month(P("P1", 5, "50.00"), S("S1", 5), R("S1", 2), P("P2", 5, "60.00"), S("S2", 3))),
 ("1 unit back from a sale of 6 costing 32.00 is worth 5.33 (the sale's average), not 6.00 or 5.00 from a lot",
  ["R7"], month(P("P1", 4, "20.00"), P("P2", 6, "36.00"), S("S1", 6), R("S1", 1))),
 ("a return names an earlier sale: valued at S1's 10.00 a unit, not at the latest sale's 15.00",
  ["R7", "R8"], month(P("P1", 2, "20.00"), S("S1", 2), P("P2", 4, "60.00"), S("S2", 3), R("S1", 1))),
 ("1 unit back from a sale of 2 costing 10.01 is 5.005 and rounds up to 5.01",
  ["R7", "R9"], month(P("P1", 2, "10.01"), S("S1", 2), R("S1", 1))),
 ("a returned lot of 3 units worth 10.00 sold as 2 (6.67) and then 1 (what is left, 3.33)",
  ["R3", "R4", "R6", "R7"], month(P("P1", 6, "20.00"), S("S1", 6), R("S1", 3), S("S2", 2), S("S3", 1))),
 ("returned units are stock and can be sold again",
  ["R5", "R6"], month(P("P1", 5, "50.00"), S("S1", 5), R("S1", 2), S("S2", 2))),
 ("after a return of 2 only 2 units are in stock, so a sale of 3 rejects the month",
  ["R5", "R6"], month(P("P1", 5, "50.00"), S("S1", 5), R("S1", 2), S("S2", 3))),
 ("a full month: odd unit costs, a sale across two lots, a return of a third of it, and a sale through the returned lot",
  ["R1", "R2", "R3", "R4", "R6", "R7", "R10"],
  month(P("P1", 12, "101.00"), P("P2", 20, "175.30"), S("S1", 1), S("S2", 4), S("S3", 9), R("S3", 3), P("P3", 10, "90.00"), S("S4", 20))),
]
