"""Rows for t17_three_way_match: (why, [rule ids], input). The first two are the public examples.
A PO line is [line_no, price, received, invoiced before]; an invoice line is [po_line, quantity, price]."""
from decimal import Decimal


def call(m, inp):
    po = [m.PoLine(n, Decimal(p), r, i) for n, p, r, i in inp["po"]]
    inv = [m.InvoiceLine(n, q, Decimal(p)) for n, q, p in inp["invoice"]]
    r = m.match_invoice(po, inv, Decimal(inp["pct"]), Decimal(inp["abs"]))
    return [f"{l.status} {l.approved}" for l in r.lines] + [f"{r.decision} {r.approved}"]


def tw(po, invoice, pct="2", abs_="10.00"):
    return {"po": po, "invoice": invoice, "pct": pct, "abs": abs_}


ROWS = [
 ("public example 1", [], tw([[1, "25.00", 100, 0], [2, "4.00", 50, 0]], [[1, 100, "25.00"], [2, 50, "4.05"]])),
 ("public example 2", [], tw([[1, "12.00", 40, 30], [2, "80.00", 5, 0]], [[1, 20, "12.00"], [2, 5, "84.00"]])),
 ("51.00 on a PO price of 50.00 is exactly 2%: accepted; 51.01 is over",
  ["R1", "R3", "R9"], tw([[1, "50.00", 5, 0], [2, "50.00", 5, 0]], [[1, 5, "51.00"], [2, 5, "51.01"]])),
 ("extra cost of exactly 10.00 (1,000 x 0.01) is accepted; 10.01 (1,001 x 0.01) is over, although the price is only 0.01% up",
  ["R2", "R3", "R8", "R9"], tw([[1, "100.00", 1000, 0], [2, "100.00", 1001, 0]], [[1, 1000, "100.01"], [2, 1001, "100.01"]])),
 ("PO price 9.99: 10.18 is within 2%, 10.19 is 2.002% and over (a limit price rounded to the cent, 10.19, would let it pass)",
  ["R1", "R9"], tw([[1, "9.99", 10, 0], [2, "9.99", 10, 0]], [[1, 10, "10.18"], [2, 10, "10.19"]])),
 ("one cent on a PO price of 0.33 is 3%: PRICE, and with nothing approved the invoice is on HOLD",
  ["R1", "R8", "R10"], tw([[1, "0.33", 500, 0]], [[1, 500, "0.34"]])),
 ("one piece at 11.00 instead of 10.00: the extra cost is only 1.00 but the price is 10% up, and both limits apply",
  ["R1", "R2", "R9"], tw([[1, "10.00", 1, 0], [2, "45.00", 4, 0]], [[1, 1, "11.00"], [2, 4, "45.00"]])),
 ("a price far below the PO price is fine",
  ["R4", "R9"], tw([[1, "20.00", 10, 0]], [[1, 10, "15.00"]])),
 ("100 received, 60 invoiced before, 41 billed: one more than the open 40; no line is OK but 40 pieces are approved, so PARTIAL",
  ["R5", "R7", "R10"], tw([[1, "7.50", 100, 60]], [[1, 41, "7.50"]])),
 ("everything received was invoiced before: QUANTITY with 0.00 approved, so the invoice is on HOLD",
  ["R5", "R7", "R10"], tw([[1, "19.90", 30, 30]], [[1, 10, "19.90"]])),
 ("a line over the open quantity and 10% over the PO price is BOTH and gets nothing",
  ["R1", "R5", "R8", "R9"], tw([[1, "60.00", 8, 0], [2, "15.00", 20, 0]], [[1, 10, "66.00"], [2, 20, "15.00"]])),
 ("the same PO line on three invoice lines, 10 open: 6 are OK, the next 6 get the last 4, the next 3 get nothing (not a negative amount)",
  ["R6", "R7"], tw([[1, "32.00", 10, 0]], [[1, 6, "32.00"], [1, 6, "32.00"], [1, 3, "32.00"]])),
 ("a line held for its price still uses up 6 of the 10 open pieces, so the next line for that PO line gets only 4",
  ["R6", "R7", "R8"], tw([[1, "10.00", 10, 0]], [[1, 6, "12.00"], [1, 6, "10.00"]])),
 ("a quantity-only line is approved at the invoiced price, 50 x 8.10 (not at the PO price of 8.00)",
  ["R3", "R7"], tw([[1, "8.00", 50, 0]], [[1, 60, "8.10"]])),
 ("the extra cost counts the invoiced quantity: 25 x 0.50 = 12.50 is over, although only 10 pieces are open, so BOTH",
  ["R2", "R5", "R8", "R10"], tw([[1, "100.00", 10, 0]], [[1, 25, "100.50"]])),
 ("tolerance 0.5% and 5.00: 2.01 on 2.00 is exactly 0.5%; 2.00 on 1.99 is 0.5025% and over",
  ["R1", "R3", "R11"], tw([[1, "2.00", 100, 0], [2, "1.99", 100, 0]], [[1, 100, "2.01"], [2, 100, "2.00"]], "0.5", "5.00")),
 ("every line OK: part deliveries, lines in a different order than the PO, quantity exactly equal to the open quantity",
  ["R3", "R4", "R5", "R9", "R10"], tw([[10, "3.20", 500, 200], [20, "18.75", 40, 0], [30, "149.00", 3, 1]],
                                     [[20, 25, "18.75"], [10, 150, "3.25"], [30, 2, "148.00"]])),
 ("five lines with every status; the last line bills a PO line that an earlier line has used up",
  ["R1", "R2", "R5", "R6", "R7", "R8", "R9", "R10"],
  tw([[1, "12.40", 200, 50], [2, "99.00", 10, 10], [3, "0.85", 1000, 0], [4, "250.00", 2, 0]],
     [[3, 1200, "0.86"], [1, 150, "12.45"], [4, 2, "262.50"], [2, 4, "99.00"], [1, 10, "12.40"]])),
]
