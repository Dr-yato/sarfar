"""The documents of t55 (see make_rules_cases.py). The expected results come from ref.py.

Worked out by hand, from the ticket alone, before the reference was run (tolerances 5.00 and 1%):

* PUBLIC 1: 1,397.00 - 1,000.00 = 397.00 for R-2, 3.00 short; 1% of 400.00 is 4.00, less than 5.00: written off.
* BUSINESS 1 (by due date): R-2 is due first and gets 500.00, R-1 the other 200.00 of 700.00; 400.00 stays open.
* BUSINESS 2 (exact amount): 450.00 pays R-2 although R-1 is due first. R-1 stays open with 300.00.
* BUSINESS 4 (the lesser tolerance): originals of 300.00, so 3.00. 296.99 leaves 3.01 open, 297.00 writes 3.00 off.
* BUSINESS 5 (percentage of the original amount): 1% of 1,000.00 is 10.00, so 5.00. 200.00 open, 195.50 paid, 4.50 off.
  Of the open amount it would be 2.00, and 4.50 would stay open.
* BUSINESS 6 (no money, no write-off): R-1 takes all of the 100.00; the 3.00 on R-2 (1% of 400.00 is 4.00) stay open.
* BUSINESS 8 (double payment): the second 200.00 for R-1 stays unapplied, R-2 stays open with 700.00.
* BUSINESS 10 (in two lines): 1,000.00 - 600.00 = 400.00; 396.00 leaves 4.00, written off.
* BUSINESS 13 (half a cent): 1% of 250.50 is 2.505 -> 2.51, so 2.51 short is written off.
"""
import copy, json


def eur(s):
    return {"amount": s, "currency": "EUR"}


def line(number, amount, *references, by=None):
    return {"line_id": number, "customer_id": by, "amount": eur(amount), "references": list(references)}


def inv(number, customer, due, original, still_open=None):
    return {"number": number, "customer_id": customer, "due_on": due, "original": eur(original), "open": eur(still_open or original)}


def cents(s):
    return round(float(s) * 100)


def req(lines, invoices, opening="2500.00", amount="5.00", pct="1", closing=None):
    end = cents(opening) + sum(cents(l["amount"]["amount"]) for l in lines)
    return {"opening_balance": eur(opening), "closing_balance": eur(closing or f"{'-' if end < 0 else ''}{abs(end) // 100}.{abs(end) % 100:02}"),
            "tolerance_amount": eur(amount), "tolerance_pct": pct, "lines": lines, "invoices": invoices}


PUBLIC = [
 ("one payment for two invoices, 3.00 short, and a bank fee",
  req([line("L1", "1397.00", "R-1", "R-2", by="C-1"), line("L2", "-12.50")], [inv("R-1", "C-1", "2026-03-10", "1000.00"), inv("R-2", "C-1", "2026-03-20", "400.00")])),
 ("a part payment without a reference",
  req([line("L1", "250.00", by="C-2")], [inv("R-5", "C-2", "2026-03-12", "600.00")])),
 ("the balances do not fit the lines: refused",
  req([line("L1", "250.00", by="C-2")], [inv("R-5", "C-2", "2026-03-12", "600.00")], closing="2760.00")),
]


def morning():
    """26 lines and 20 invoices of 5 customers."""
    invoices = []
    for i in range(20):
        original = 14000 + (i * 7331) % 90000
        still_open = original if i % 4 else original - 5000
        invoices.append(inv(f"R-{700 + i}", f"C-{i % 5}", f"2026-0{1 + (i * 3) % 4}-{1 + (i * 11) % 28:02}", f"{original // 100}.{original % 100:02}",
                            f"{still_open // 100}.{still_open % 100:02}"))
    lines = []
    for i in range(26):
        of = invoices[(i * 7) % 20]
        c = cents(of["open"]["amount"])
        kind = i % 8
        if kind == 0:
            l = line(f"B{i:02}", of["open"]["amount"], by=of["customer_id"])                     # exactly one invoice, no reference
        elif kind == 1:
            l = line(f"B{i:02}", f"{(c - 180) // 100}.{(c - 180) % 100:02}", of["number"])        # 1.80 short
        elif kind == 2:
            l = line(f"B{i:02}", f"-{17 + i}.35")
        elif kind == 3:
            other = invoices[(i * 7 + 5) % 20]
            l = line(f"B{i:02}", f"{(c + cents(other['open']['amount'])) // 100 - 60}.10", of["number"], other["number"], by=of["customer_id"])
        elif kind == 4:
            l = line(f"B{i:02}", f"{310 + i * 9}.07", "2026/14", by=of["customer_id"])
        elif kind == 5:
            l = line(f"B{i:02}", f"{(c + 120) // 100}.{(c + 120) % 100:02}", of["number"], by=of["customer_id"])
        elif kind == 6:
            l = line(f"B{i:02}", f"{90 + i}.00", "PO 4711")
        else:
            l = line(f"B{i:02}", f"{880 + i}.40", by=of["customer_id"])
        lines.append(l)
    return req(lines, invoices, opening="18250.75", amount="4.00", pct="0.5")


TWO = [inv("R-1", "C-1", "2026-03-10", "300.00"), inv("R-2", "C-1", "2026-03-20", "450.00")]
BUSINESS = [
 ("the invoices are paid by due date, not in the order in which the payer names them",
  ["R1"], req([line("L1", "700.00", "R-1", "R-2", by="C-1")], [inv("R-1", "C-1", "2026-03-10", "600.00"), inv("R-2", "C-1", "2026-03-01", "500.00")])),
 ("no reference, but exactly the amount of the later invoice (tempting: the earliest first)",
  ["R2"], req([line("L1", "450.00", by="C-1")], TWO)),
 ("no reference and no such amount: the earliest first, the rest on the next",
  ["R2"], req([line("L1", "500.00", by="C-1")], TWO[::-1])),
 ("the tolerance is the lesser of 5.00 and 1% of 300.00: 3.01 stays open, 3.00 is written off (tempting: up to 5.00)",
  ["R4"], req([line("L1", "296.99", "R-1"), line("L2", "297.00", "R-3")], [inv("R-1", "C-1", "2026-03-10", "300.00"), inv("R-3", "C-3", "2026-03-10", "300.00")])),
 ("the percentage is of the original amount, not of what is open: 4.50 is written off (tempting: 1% of 200.00)",
  ["R4"], req([line("L1", "195.50", "R-1")], [inv("R-1", "C-1", "2026-03-10", "1000.00", "200.00")])),
 ("the money ends exactly with the first invoice; the 3.00 open on the second are not written off (tempting: within the tolerance)",
  ["R4", "R5"], req([line("L1", "100.00", "R-1", "R-2")], [inv("R-1", "C-1", "2026-03-10", "100.00"), inv("R-2", "C-1", "2026-03-20", "400.00", "3.00")])),
 ("overpaid with a reference: the surplus stays unapplied, large or small (tempting: on to the next invoice, or a gain)",
  ["R1", "R3"], req([line("L1", "380.00", "R-1", by="C-1"), line("L2", "120.40", "R-3", by="C-3")], TWO + [inv("R-3", "C-3", "2026-03-10", "120.00")])),
 ("an invoice paid twice: the second payment stays unapplied (tempting: use it for the customer's other invoice)",
  ["R1", "R3"], req([line("L1", "200.00", "R-1", by="C-1"), line("L2", "200.00", "R-1", by="C-1")], [inv("R-1", "C-1", "2026-03-10", "200.00"), inv("R-2", "C-1", "2026-03-20", "700.00")])),
 ("the rest of an invoice was written off; what comes in for it later stays unapplied",
  ["R3", "R4"], req([line("L1", "446.00", "R-2"), line("L2", "4.00", "R-2")], TWO)),
 ("an invoice paid in two lines, the last 4.00 written off",
  ["R4"], req([line("L1", "600.00", "R-1"), line("L2", "396.00", by="C-1")], [inv("R-1", "C-1", "2026-03-10", "1000.00")])),
 ("somebody else pays, and names the invoice (tempting: only the customer's own)",
  ["R1"], req([line("L1", "300.00", "R-1", by="C-9"), line("L2", "100.00", "R-2")], TWO)),
 ("unknown numbers: ignored next to a known one; alone, the line goes by the customer",
  ["R1", "R2"], req([line("L1", "310.00", "4500012", "R-1", by="C-1"), line("L2", "450.00", "R-20", by="C-1")], TWO)),
 ("short by exactly 1% of 250.50, 2.505 rounded to 2.51; short by exactly 5.00, and by 5.01 (boundary)",
  ["R4"], req([line("L1", "247.99", "R-1"), line("L2", "795.00", "R-2"), line("L3", "794.99", "R-3")],
      [inv("R-1", "C-1", "2026-03-10", "250.50"), inv("R-2", "C-2", "2026-03-10", "800.00"), inv("R-3", "C-3", "2026-03-10", "800.00")])),
 ("nobody knows who paid, and nothing is named: all unapplied; money out with a reference pays nothing",
  ["R2", "R6"], req([line("L1", "300.00"), line("L2", "-300.00", "R-1", by="C-1"), line("L3", "450.00", by="C-7")], TWO, opening="100.00")),
 ("three invoices of the same amount: the earliest due, on the same day the first in the request",
  ["R2", "R7"], req([line("L1", "80.00", by="C-1"), line("L2", "80.00", by="C-1")],
      [inv("Z-3", "C-1", "2026-04-02", "80.00"), inv("Z-2", "C-1", "2026-03-15", "80.00"), inv("Z-1", "C-1", "2026-03-15", "80.00")])),
 ("exactly the amount still open after an earlier line, not of the original (tempting: compare the original amount)",
  ["R2"], req([line("L1", "150.00", "R-2"), line("L2", "300.00", by="C-1")],
      [inv("R-1", "C-1", "2026-03-10", "350.00"), inv("R-2", "C-1", "2026-03-20", "450.00"), inv("R-3", "C-1", "2026-03-30", "300.00", "299.00")])),
 ("no tolerance: a cent short stays open", ["R4"], req([line("L1", "299.99", "R-1")], TWO, amount="0.00")),
 ("the account is overdrawn, no invoices", ["R6"], req([line("L1", "-80.00"), line("L2", "20.00", "R-1", by="C-1")], [], opening="50.00")),
 ("a morning with 26 lines and 20 invoices", ["R1", "R2", "R3", "R4", "R5", "R6", "R7"], morning()),
]


def changed(document, *path_and_value):
    *path, value = path_and_value
    d = copy.deepcopy(document)
    at = d
    for k in path[:-1]:
        at = at[k]
    if value is None:
        del at[path[-1]]
    else:
        at[path[-1]] = value
    return d


GOOD = PUBLIC[0][1]
BAD = [
 ("amount as number", "the open amount of an invoice written as a number", changed(GOOD, "invoices", 1, "open", "amount", 400)),
 ("third decimal", "a bank fee finer than a cent", changed(changed(GOOD, "lines", 1, "amount", "amount", "-12.505"), "closing_balance", "amount", "3884.495")),
 ("unknown field", "a text on a line, which the document does not have", changed(GOOD, "lines", 0, "purpose", "invoices March")),
 ("key twice", "the tolerance percentage written twice", json.dumps(GOOD, indent=1).replace('"lines"', '"tolerance_pct": "2",\n "lines"')),
 ("other currency", "an invoice in Swiss francs", changed(GOOD, "invoices", 0, "original", "currency", "CHF")),
 ("missing field", "a line without its list of references", changed(GOOD, "lines", 1, "references", None)),
 ("broken rule", "the balances are a cent apart from the lines", changed(GOOD, "closing_balance", "amount", "3884.51")),
 ("broken rule", "a line that is there twice", req([line("L1", "100.00", "R-1"), line("L1", "100.00", "R-1")], TWO)),
 ("broken rule", "a line that names an invoice twice", req([line("L1", "100.00", "R-1", "R-1")], TWO)),
 ("broken rule", "more open than the invoice was for", changed(GOOD, "invoices", 0, "open", "amount", "1000.01")),
 ("broken rule", "an invoice with nothing open", changed(GOOD, "invoices", 0, "open", "amount", "0.00")),
 ("broken rule", "a negative tolerance amount", changed(GOOD, "tolerance_amount", "amount", "-5.00")),
 ("impossible date", "due on 31 April", changed(GOOD, "invoices", 0, "due_on", "2026-04-31")),
 ("null", "a line without an amount: null", json.dumps(req([line("L1", "0.00")], TWO), indent=1).replace('{\n    "amount": "0.00",\n    "currency": "EUR"\n   }', "null")),
]
