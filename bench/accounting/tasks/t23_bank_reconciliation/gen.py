"""Rows for t23_bank_reconciliation: (why, [rule ids], input). The first two are the public examples.
A statement line is [id, received, reference]; an invoice is [number, open amount]."""
from decimal import Decimal


def call(m, inp):
    x = m.reconcile([m.StatementLine(i, Decimal(a), ref) for i, a, ref in inp["lines"]],
                    [m.OpenInvoice(n, Decimal(a)) for n, a in inp["invoices"]])
    return ([f"{l.id} {','.join(l.invoices) or '-'} {l.charges}" for l in x.lines]
            + [f"open {','.join(x.still_open) or '-'}", f"charges {x.charges}"])


def rec(lines, invoices):
    return {"lines": lines, "invoices": invoices}


ROWS = [
 ("public example 1", [], rec([[1, "1190.00", "Invoice INV-2001"], [2, "250.00", ""]],
                             [["INV-2001", "1190.00"], ["INV-2002", "250.00"], ["INV-2003", "99.00"]])),
 ("public example 2", [], rec([[1, "488.50", "INV-3005 INV-3007"]],
                             [["INV-3005", "300.00"], ["INV-3006", "75.00"], ["INV-3007", "200.00"]])),
 ("reference in lower case still matches",
  ["R1", "R2"], rec([[7, "640.00", "inv-4410 thank you"]], [["INV-4410", "640.00"], ["INV-4411", "640.00"]])),
 ("INV-1043 is not INV-104: the whole number must match (a substring test settles INV-104 too)",
  ["R1", "R2"], rec([[1, "120.00", "payment INV-1043"]], [["INV-104", "80.00"], ["INV-1043", "120.00"]])),
 ("short by exactly 15.00: still within the bank-charge limit",
  ["R3", "R8"], rec([[3, "985.00", "INV-5001"]], [["INV-5001", "1000.00"]])),
 ("short by 15.01: left for us, and not matched by amount to the 984.99 invoice either",
  ["R3", "R4"], rec([[3, "984.99", "INV-5001"]], [["INV-5001", "1000.00"], ["INV-5002", "984.99"]])),
 ("overpayment by reference: left for us, the invoice stays open",
  ["R3", "R4"], rec([[4, "510.00", "INV-6001"]], [["INV-6001", "500.00"]])),
 ("references first: the line without a reference must not take the invoice a later line names",
  ["R5", "R6"], rec([[1, "500.00", ""], [2, "500.00", "INV-7002"]], [["INV-7001", "450.00"], ["INV-7002", "500.00"]])),
 ("after the reference step only one 300.00 invoice is left, so the line without a reference gets it",
  ["R5", "R6"], rec([[1, "300.00", ""], [2, "300.00", "Rechnung INV-7102"]], [["INV-7101", "300.00"], ["INV-7102", "300.00"]])),
 ("two open invoices with the same amount: no guess, both stay open",
  ["R6"], rec([[1, "99.00", "monthly fee"]], [["INV-7201", "99.00"], ["INV-7202", "99.00"]])),
 ("by amount only the exact amount counts, no bank-charge allowance (5.00 short)",
  ["R6", "R3"], rec([[1, "395.00", ""]], [["INV-7301", "400.00"]])),
 ("duplicate payment: the second line naming a settled invoice is left for us, not matched to the other 200.00 invoice",
  ["R4", "R7"], rec([[1, "200.00", "INV-8001"], [2, "200.00", "INV-8001"]], [["INV-8001", "200.00"], ["INV-8002", "200.00"]])),
 ("reference to an invoice that is not open: left for us even though the amount fits another invoice",
  ["R4"], rec([[1, "150.00", "INV-0999"]], [["INV-1000", "150.00"]])),
 ("several invoices named, one of them not open: the whole payment is left for us",
  ["R2", "R4"], rec([[1, "300.00", "INV-9001 INV-9009"]], [["INV-9001", "100.00"], ["INV-9002", "200.00"]])),
 ("invoices listed in the order of the open items, not of the reference; charges add up over lines",
  ["R2", "R3", "R8"], rec([[1, "735.10", "INV-9103 and INV-9101"], [2, "49.00", "INV-9102"]],
                          [["INV-9101", "500.00"], ["INV-9102", "60.00"], ["INV-9103", "245.10"]])),
 ("no payments: every invoice stays open",
  ["R8"], rec([], [["INV-9201", "10.00"], ["INV-9202", "20.00"]])),
 ("a mixed statement: reference with charges, lower case, amount and unmatched lines",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R8"],
  rec([[11, "80.00", ""], [12, "1487.30", "Inv-9301 Inv-9302"], [13, "75.00", "payment"], [14, "35.00", "INV-9304"], [15, "220.00", "rent"]],
      [["INV-9301", "1000.00"], ["INV-9302", "500.00"], ["INV-9303", "80.00"], ["INV-9304", "40.00"], ["INV-9305", "220.00"]])),
]
