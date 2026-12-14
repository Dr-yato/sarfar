"""Rows for t07_credit_note: (why, [rule ids], input). The first two are the public examples."""
from decimal import Decimal


def call(m, inp):
    lines = [m.InvoiceLine(q, Decimal(p), v) for q, p, v in inp["lines"]]
    try:
        c = m.credit_note(lines, Decimal(inp["discount"]), inp["earlier"], inp["returned"])
    except ValueError:
        return "ERROR"
    return [str(x) for x in c.line_credits] + [str(x) for x in (c.net_19, c.vat_19, c.net_7, c.vat_7, c.gross)]


def cn(lines, returned, discount="0", earlier=None):
    return {"discount": discount, "lines": lines, "earlier": earlier or [], "returned": returned}


ROWS = [
 ("public example 1", [], cn([[6, "12.99", 19], [4, "7.50", 7]], [2, 0], "5")),
 ("public example 2", [], cn([[4, "24.90", 19], [10, "3.20", 7]], [3, 2], "0", [[1, 0]])),
 ("part return with a half cent: 1 of 2 units of a 2.25 line is 1.125 -> 1.13 (half-even gives 1.12)",
  ["R2", "R8"], cn([[2, "1.25", 19]], [1], "10")),
 ("three single-unit returns of a 3-unit line charged 8.99: the last one gets the 2.99 left (pro rata gives 3.00)",
  ["R3", "R4"], cn([[3, "3.33", 19]], [1], "10", [[1], [1]])),
 ("two lines, two earlier notes: line 1 ends with the 2.99 left of 8.99, line 2 completes with 6.35 - 2.12 = 4.23",
  ["R3", "R4", "R6"], cn([[3, "3.33", 19], [3, "2.35", 7]], [1, 2], "10", [[1, 1], [1, 0]])),
 ("a line completed by an earlier credit note cannot be returned again: rejected",
  ["R5"], cn([[2, "10.00", 19], [3, "5.00", 7]], [1, 1], "0", [[2, 0]])),
 ("earlier returns plus this one exceed the line (3 + 3 of 5): rejected",
  ["R5"], cn([[5, "8.00", 19]], [3], "0", [[1], [2]])),
 ("too many units on the second line rejects the whole credit note",
  ["R5"], cn([[4, "10.00", 19], [2, "6.00", 7]], [1, 3])),
 ("whole line back at once: the credit is the charged line, 1 x 0.05 at 50% = 0.025 -> 0.03",
  ["R1", "R3", "R8"], cn([[1, "0.05", 19], [3, "4.00", 7]], [1, 0], "50")),
 ("pro rata from the rounded line (2/3 of 3.29 = 2.19), not from the discounted unit price (2 x 1.098 = 2.20)",
  ["R1", "R2"], cn([[3, "1.22", 7]], [2], "10")),
 ("pro rata on the whole line, not on what is left: after 4.63, 1 of 4 units of 18.50 is 4.63 (1/3 of the 13.87 left gives 4.62)",
  ["R2", "R4"], cn([[4, "5.14", 19]], [1], "10", [[1]])),
 ("VAT per rate on the credit note total: 3 x 0.33 at 19% gives 0.19 (per line gives 0.18)",
  ["R6"], cn([[1, "0.33", 19], [1, "0.33", 19], [1, "0.33", 19]], [1, 1, 1])),
 ("VAT halves round up: 1.50 at 19% = 0.285 -> 0.29 and 1.50 at 7% = 0.105 -> 0.11",
  ["R6", "R8"], cn([[2, "1.50", 19], [2, "1.50", 7]], [1, 1])),
 ("discount 12.5%: line 7 x 2.99 = 18.31375 -> 18.31; returning the last 4 after 3 credits 18.31 - 7.85",
  ["R1", "R2", "R3", "R4"], cn([[7, "2.99", 19]], [4], "12.5", [[3]])),
 ("large quantities over three notes add up exactly to the charged line",
  ["R1", "R2", "R3", "R4", "R7"], cn([[1000, "12.34", 19], [250, "0.99", 7]], [334, 250], "2.5", [[333, 0], [333, 0]])),
 ("lines with nothing returned now are 0.00 and leave the 7% bucket empty",
  ["R7", "R9"], cn([[2, "19.99", 7], [5, "4.40", 19], [1, "99.00", 7]], [0, 2, 0], "3", [[1, 0, 0]])),
 ("mixed: one line completed, one partial, one untouched, both rates",
  ["R2", "R3", "R4", "R6", "R7"], cn([[6, "4.17", 19], [9, "1.11", 7], [2, "30.00", 19], [7, "0.89", 7]], [2, 4, 0, 3], "7.5", [[2, 1, 0, 0], [2, 0, 0, 0]])),
]
