"""Rows for t15_cost_split. A key row is [code, percent, vat_exempt]."""
from decimal import Decimal


def call(m, inp):
    key = [m.CostShare(c, Decimal(p), x) for c, p, x in inp["key"]]
    try:
        v = m.split_invoice(Decimal(inp["net"]), Decimal(inp["vat"]), key)
    except ValueError:
        return "ERROR"
    return [f"{b.code} {b.net} {b.vat} {b.cost}" for b in v.bookings] + [str(v.recoverable_vat)]


def inv(net, vat, *key):
    return {"net": net, "vat": vat, "key": [list(k) for k in key]}


def cc(code, pct, exempt=False):
    return (code, pct, exempt)


SEVEN = [cc(f"CC{i}", "14.28") for i in range(1, 7)] + [cc("CC7", "14.32")]

ROWS = [
 ("public example 1", [], inv("1000.00", "190.00", cc("ADMIN", "50"), cc("SALES", "30"), cc("ACADEMY", "20", True))),
 ("public example 2", [], inv("500.00", "95.00", cc("ADMIN", "60"), cc("SALES", "30"))),
 ("the left-over cent goes to the largest percentage, not the largest remainder (B 4.54; largest remainder gives C)", ["R2", "R3"],
  inv("10.07", "1.91", cc("A", "20"), cc("B", "45"), cc("C", "35"))),
 ("both halves round up (50.005): the extra cent comes off the first of two equal largest shares", ["R2", "R3", "R4"],
  inv("100.01", "19.00", cc("ADMIN", "50"), cc("SALES", "50"))),
 ("thirds of a key with 33.34 first: the VAT difference also goes to 33.34", ["R2", "R3", "R5"],
  inv("100.00", "19.00", cc("ADMIN", "33.34"), cc("SALES", "33.33"), cc("IT", "33.33"))),
 ("a key of 3 x 33.33 adds up to 99.99: rejected", ["R1"],
  inv("300.00", "57.00", cc("ADMIN", "33.33"), cc("SALES", "33.33"), cc("IT", "33.33"))),
 ("a key adding up to 100.01: rejected", ["R1"],
  inv("300.00", "57.00", cc("ADMIN", "50.01"), cc("SALES", "50"))),
 ("decimal percentages that add up to exactly 100 are accepted", ["R1", "R2"],
  inv("840.00", "159.60", cc("ADMIN", "12.5"), cc("SALES", "37.5", True), cc("IT", "50"))),
 ("the exempt share of the VAT is its split of the printed VAT, and the difference lands on an exempt centre", ["R5", "R6", "R7"],
  inv("999.99", "190.01", cc("ADMIN", "30"), cc("ACADEMY", "40", True), cc("SALES", "30"))),
 ("every cost centre is exempt: nothing is recoverable, cost = gross", ["R6", "R7", "R8"],
  inv("250.00", "47.50", cc("ACAD1", "60", True), cc("ACAD2", "40", True))),
 ("no exempt cost centre: all VAT is recoverable", ["R6", "R8"],
  inv("1234.56", "234.57", cc("ADMIN", "25"), cc("SALES", "25"), cc("IT", "50"))),
 ("a credit note splits the same way; halves round away from zero and the cent goes back to the first", ["R2", "R3", "R4", "R9"],
  inv("-100.01", "-19.00", cc("ADMIN", "50"), cc("SALES", "50", True))),
 ("credit note with an exempt centre: its negative VAT share lowers its cost", ["R6", "R9"],
  inv("-420.00", "-79.80", cc("ADMIN", "70"), cc("ACADEMY", "30", True))),
 ("invoice without VAT", ["R5", "R8"],
  inv("80.00", "0.00", cc("ADMIN", "75"), cc("ACADEMY", "25", True))),
 ("one cost centre at 100%", ["R1", "R6"],
  inv("59.90", "11.38", cc("ACADEMY", "100", True))),
 ("seven centres: three cents of difference all go to the largest (largest remainder spreads them)", ["R2", "R3"],
  inv("1000.03", "190.01", *SEVEN)),
 ("a cent short on both net and VAT: both go to the largest centre, which sits in the middle and is exempt", ["R2", "R3", "R5", "R7"],
  inv("200.03", "38.02", cc("ADMIN", "15"), cc("ACADEMY", "55", True), cc("SALES", "15"), cc("IT", "15"))),
]
