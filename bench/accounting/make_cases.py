"""Builds tasks/*/cases.json from input rows and the Python reference solutions.
The SARFAR reference solutions must then agree (harness.py check-refs).

  python3 -I make_cases.py                 # every task
  python3 -I make_cases.py t07_x t08_y     # only these tasks

The rows of t01-t06 are below. Later tasks keep theirs in tasks/<id>/gen.py, which defines
ROWS = [(why, [rule ids], input), ...] (the first two rows are the public examples) and
call(m, inp), which calls the reference module `m` and returns the expected output lines
or "ERROR"."""
import importlib.util, json, sys
from decimal import Decimal
from pathlib import Path

HERE = Path(__file__).resolve().parent

def load(task):
    spec = importlib.util.spec_from_file_location(task, HERE / "tasks" / task / "ref.py")
    m = importlib.util.module_from_spec(spec); sys.modules[task] = m; spec.loader.exec_module(m); return m

def fmt(d): return str(d)

T1 = [  # (why, currency, lines[qty, price, discount, rate]), first two are public
 ("public example 1", "EUR", [[2,"10.00","0",19],[1,"5.50","10",7]]),
 ("public example 2: empty", "JPY", []),
 ("VAT per rate, not per line (3 x 0.99 at 19%)", "EUR", [[1,"0.99","0",19],[1,"0.99","0",19],[1,"0.99","0",19]]),
 ("line net exactly half a cent: 0.05 at 50% = 0.025 -> 0.03", "EUR", [[1,"0.05","50",0]]),
 ("VAT exactly half a cent, even digit (0.50 x 5% = 0.025 -> 0.03)", "EUR", [[1,"0.50","0",5]]),
 ("100% discount", "EUR", [[3,"49.99","100",19]]),
 ("credit lines only", "EUR", [[-1,"19.99","0",19],[-2,"5.00","0",7]]),
 ("negative half cent rounds away from zero", "EUR", [[-1,"0.05","50",0]]),
 ("negative VAT half cent at even digit (-0.50 x 5%)", "EUR", [[-1,"0.50","0",5]]),
 ("credit cancels a sale at the same rate", "EUR", [[2,"12.34","0",19],[-2,"12.34","0",19],[1,"1.00","0",7]]),
 ("decimal discount 12.5%", "EUR", [[3,"19.99","12.5",19]]),
 ("JPY with discount (0 places)", "JPY", [[3,"333","15",10]]),
 ("JPY half yen: 1 at 50% = 0.5 -> 1", "JPY", [[1,"1","50",0]]),
 ("JPY VAT half yen: 25 x 10% = 2.5 -> 3", "JPY", [[1,"25","0",10]]),
 ("USD, three rates, mixed", "USD", [[7,"3.33","0",0],[2,"14.95","5",7],[1,"199.00","33.3",19],[4,"0.15","0",19]]),
 ("large quantity", "EUR", [[1000000,"12345.67","2.5",19]]),
 ("only zero rate", "EUR", [[5,"2.20","0",0]]),
 ("many small lines at 7% where per-line rounding differs", "EUR", [[1,"0.07","0",7]] * 10),
]
T2 = [
 ("public example 1", "100.00", [1,1,1]),
 ("public example 2: no weights", "50.00", []),
 ("one cent three ways", "0.01", [1,1,1]),
 ("two cents three ways: tie goes to earlier parts", "0.02", [1,1,1]),
 ("1.00 by 1:2", "1.00", [1,2]),
 ("zero weight gets nothing", "0.01", [0,1,1]),
 ("all zero weights", "10.00", [0,0]),
 ("negative weight", "10.00", [-1,2]),
 ("refund three ways", "-100.00", [1,1,1]),
 ("refund 3:2", "-0.05", [3,2]),
 ("zero total", "0.00", [1,2]),
 ("single weight", "123.45", [5]),
 ("remainders 6/7, 6/7, 2/7: the two small parts get the cents", "10.00", [1,1,5]),
 ("10.01 by 5:3:2", "10.01", [5,3,2]),
 ("tie between later parts", "0.04", [3,1,1,1]),
 ("seven parts of a prime", "1000.03", [1,2,3,4,5,6,7]),
 ("large total", "98765432.10", [17,29,54]),
]
T3 = [
 ("public example 1", "120.00", "EUR", {}),
 ("public example 2", "1000.00", "USD", {"USD": "0.92"}),
 ("exactly 500.00 EUR", "500.00", "EUR", {}),
 ("499.99 EUR", "499.99", "EUR", {}),
 ("exactly 5000.00 EUR", "5000.00", "EUR", {}),
 ("5000.01 EUR", "5000.01", "EUR", {}),
 ("unrounded 499.995 rounds up to 500.00", "80000", "JPY", {"JPY": "0.0062499375"}),
 ("unrounded 5000.005 rounds to 5000.01 (half-even would give 5000.00)", "800000", "JPY", {"JPY": "0.00625000625"}),
 ("missing rate", "10.00", "GBP", {"USD": "0.92"}),
 ("zero amount", "0.00", "EUR", {}),
 ("negative amount", "-50.00", "EUR", {}),
 ("zero rate", "10.00", "USD", {"USD": "0"}),
 ("EUR entry in rates is ignored", "600.00", "EUR", {"EUR": "2"}),
 ("KWD, 3 places", "1700.000", "KWD", {"KWD": "2.98"}),
 ("tiny amount", "1", "JPY", {"JPY": "0.0061"}),
 ("large amount", "999999999.99", "USD", {"USD": "0.92"}),
 ("negative rate", "10.00", "USD", {"USD": "-0.92"}),
]

def run(fn, *a):
    try: return fn(*a)
    except ValueError: return "ERROR"

ONLY = set(sys.argv[1:])


def write(task, cases):
    if ONLY and task not in ONLY:
        return
    out = {"public": cases[:2], "hidden": cases[2:]}
    (HERE / "tasks" / task / "cases.json").write_text(json.dumps(out, indent=1) + "\n")

m1, m2, m3 = load("t01_invoice_vat"), load("t02_allocate"), load("t03_approvals")
c1 = []
for why, cur, lines in T1:
    r = m1.invoice_totals([m1.Line(q, Decimal(p), Decimal(d), v) for q, p, d, v in lines], cur)
    c1.append({"why": why, "input": {"currency": cur, "lines": lines}, "expected": [fmt(x) for x in r]})
write("t01_invoice_vat", c1)
c2 = []
for why, tot, w in T2:
    r = run(m2.allocate_payment, Decimal(tot), w)
    c2.append({"why": why, "input": {"total": tot, "weights": w}, "expected": r if r == "ERROR" else [fmt(x) for x in r]})
write("t02_allocate", c2)
c3 = []
for why, a, cur, rates in T3:
    r = run(m3.approvers, Decimal(a), cur, {k: Decimal(v) for k, v in rates.items()})
    c3.append({"why": why, "input": {"amount": a, "currency": cur, "rates": rates}, "expected": r})
write("t03_approvals", c3)


# ---------- main suite: each hidden test names the rules it checks (see the task's rules.md) ----------

def main_cases(task, rows, call):
    m = load(task)
    cases = []
    for why, rules, inp in rows:
        cases.append({"why": why, "rules": rules, "input": inp, "expected": call(m, inp)})
    write(task, cases)


def it(n, kind, d, a, pct="0", days=0):
    return [n, kind, d, a, pct, days]


def t04_call(m, inp):
    items = [m.OpenItem(n, k, d, Decimal(a), Decimal(p), dd) for n, k, d, a, p, dd in inp["items"]]
    r = m.apply_payment(Decimal(inp["payment"]), inp["date"], items)
    return [f"{l.number} {l.applied} {l.discount}" for l in r.lines] + [str(r.left_on_account)]


T4 = [
 ("public example 1", [], {"payment": "1000.00", "date": "2025-03-15", "items": [it(101, "invoice", "2025-03-01", "600.00"), it(102, "invoice", "2025-03-10", "400.00", "2", 10)]}),
 ("public example 2", [], {"payment": "300.00", "date": "2025-03-15", "items": [it(101, "invoice", "2025-03-01", "600.00")]}),
 ("invoices given out of order are paid oldest first", ["R2", "R9"], {"payment": "500.00", "date": "2025-05-20", "items": [it(7, "invoice", "2025-05-02", "300.00"), it(5, "invoice", "2025-04-15", "150.00")]}),
 ("same date: lower number first; the second is part-paid", ["R2", "R7"], {"payment": "100.00", "date": "2025-01-20", "items": [it(12, "invoice", "2025-01-10", "80.00"), it(11, "invoice", "2025-01-10", "80.00")]}),
 ("paid on day 5 of 2%/10: discount taken", ["R3", "R4", "R6", "R9"], {"payment": "1000.00", "date": "2025-06-06", "items": [it(1, "invoice", "2025-06-01", "1000.00", "2", 10)]}),
 ("paid on day 10 exactly: still in time", ["R3"], {"payment": "980.00", "date": "2025-06-11", "items": [it(1, "invoice", "2025-06-01", "1000.00", "2", 10)]}),
 ("paid on day 11: no discount, so 980.00 is only a part payment", ["R3", "R7", "R8"], {"payment": "980.00", "date": "2025-06-12", "items": [it(1, "invoice", "2025-06-01", "1000.00", "2", 10)]}),
 ("in time but not enough for the discounted amount: part payment, no discount", ["R7"], {"payment": "900.00", "date": "2025-06-04", "items": [it(1, "invoice", "2025-06-01", "1000.00", "2", 10)]}),
 ("a credit note is pooled with the payment", ["R1"], {"payment": "200.00", "date": "2025-02-01", "items": [it(9, "credit_note", "2025-01-15", "50.00"), it(8, "invoice", "2025-01-20", "250.00")]}),
 ("credit notes larger than the invoices: the rest stays on account", ["R1", "R9"], {"payment": "100.00", "date": "2025-02-01", "items": [it(3, "credit_note", "2025-01-05", "300.00"), it(4, "invoice", "2025-01-10", "150.00")]}),
 ("discount 2% of 100.25 = 2.005 rounds to 2.01 (half-even gives 2.00 and a part payment)", ["R4", "R6"], {"payment": "98.24", "date": "2025-07-03", "items": [it(20, "invoice", "2025-07-01", "100.25", "2", 10)]}),
 ("leap year: 2024-02-20 to 2024-03-02 is 11 days, so no discount", ["R11", "R3", "R8"], {"payment": "1000.00", "date": "2024-03-02", "items": [it(30, "invoice", "2024-02-20", "1000.00", "2", 10)]}),
 ("across a year end: 2024-12-28 to 2025-01-07 is 10 days", ["R11", "R3"], {"payment": "490.00", "date": "2025-01-07", "items": [it(40, "invoice", "2024-12-28", "500.00", "2", 10)]}),
 ("no invoices: everything stays on account", ["R9", "R10"], {"payment": "75.00", "date": "2025-04-01", "items": []}),
 ("money runs out exactly: the next invoice is not listed", ["R10"], {"payment": "400.00", "date": "2025-04-01", "items": [it(50, "invoice", "2025-03-01", "400.00"), it(51, "invoice", "2025-03-05", "100.00")]}),
 ("late, in-time 3%/14, and no-discount invoices in one payment", ["R2", "R3", "R6", "R7", "R8"], {"payment": "2000.00", "date": "2025-09-30", "items": [it(33, "invoice", "2025-09-25", "700.00"), it(31, "invoice", "2025-09-01", "500.00", "2", 10), it(32, "invoice", "2025-09-20", "1000.00", "3", 14)]}),
 ("a credit note makes the discounted amount reachable", ["R1", "R6"], {"payment": "450.00", "date": "2025-08-05", "items": [it(60, "invoice", "2025-08-01", "500.00", "2", 10), it(61, "credit_note", "2025-07-30", "40.00")]}),
]
main_cases("t04_cash_application", T4, t04_call)


def t05_call(m, inp):
    v = m.vat_invoice(inp["country"], inp["vat_id"], [m.InvoiceLine(Decimal(n), c) for n, c in inp["lines"]], Decimal(inp["shipping"]))
    return [v.treatment] + [str(getattr(v, f)) for f in ["net_19", "net_7", "net_0", "vat_19", "vat_7", "net", "vat", "gross"]]


def inv(country, vat_id, lines, shipping="0.00"):
    return {"country": country, "vat_id": vat_id, "lines": lines, "shipping": shipping}


T5 = [
 ("public example 1", [], inv("DE", "", [["100.00", "standard"], ["50.00", "reduced"]])),
 ("public example 2", [], inv("AT", "ATU12345678", [["200.00", "standard"]], "10.00")),
 ("German customer with a VAT ID still pays German VAT", ["R1", "R6", "R8"], inv("DE", "DE123456789", [["100.00", "standard"]], "5.95")),
 ("French private customer: German VAT; shipping follows reduced-rate goods", ["R3", "R6", "R8"], inv("FR", "", [["30.00", "reduced"]], "4.90")),
 ("French business customer with VAT ID: reverse charge", ["R2"], inv("FR", "FR12345678901", [["120.00", "standard"], ["80.00", "reduced"]], "6.00")),
 ("Greece is in the EU (VAT ID prefix EL)", ["R2", "R4"], inv("GR", "EL123456789", [["500.00", "standard"]])),
 ("Switzerland: export, even with a VAT number", ["R4"], inv("CH", "CHE-123.456.789", [["250.00", "standard"]], "15.00")),
 ("Norway is in the EEA but not the EU: export", ["R4"], inv("NO", "", [["99.00", "reduced"]])),
 ("United Kingdom after Brexit: export", ["R4"], inv("GB", "GB123456789", [["75.00", "standard"]], "7.50")),
 ("United States, no VAT ID: export", ["R4"], inv("US", "", [["42.00", "standard"]])),
 ("mixed goods, shipping splits evenly into 6.00 / 2.00", ["R6", "R7", "R8"], inv("DE", "", [["300.00", "standard"], ["100.00", "reduced"]], "8.00")),
 ("mixed goods, the left-over cent goes to the standard part (6.67 / 3.33)", ["R7"], inv("DE", "", [["200.00", "standard"], ["100.00", "reduced"]], "10.00")),
 ("left-over cent goes to the larger goods value even when the other part's remainder is bigger (0.05 / 0.02)", ["R7"], inv("DE", "", [["600.00", "standard"], ["400.00", "reduced"]], "0.07")),
 ("VAT halves round up: 1.50 x 19% = 0.285 -> 0.29 and 1.50 x 7% = 0.105 -> 0.11", ["R8"], inv("DE", "", [["1.50", "standard"], ["1.50", "reduced"]])),
 ("VAT per rate on the total, not per line (3 x 0.33 at 19%)", ["R8"], inv("DE", "", [["0.33", "standard"], ["0.33", "standard"], ["0.33", "standard"]])),
 ("German customer, reduced goods only: shipping at 7%", ["R1", "R6"], inv("DE", "", [["19.90", "reduced"], ["5.10", "reduced"]], "3.00")),
 ("Irish business customer, mixed goods and shipping: all at 0%", ["R2"], inv("IE", "IE1234567T", [["310.00", "standard"], ["90.00", "reduced"]], "12.00")),
 ("larger mixed invoice where the reduced goods are the larger part", ["R6", "R7", "R8"], inv("DE", "", [["1234.56", "standard"], ["2345.67", "reduced"], ["99.99", "standard"]], "19.99")),
]
main_cases("t05_vat_treatment", T5, t05_call)


def t06_call(m, inp):
    reqs = [m.Request(who, v, d, Decimal(a), c) for who, v, d, c, a in inp["requests"]]
    try:
        return [",".join(x) for x in m.approvals(reqs, {k: Decimal(x) for k, x in inp["rates"].items()})]
    except ValueError:
        return "ERROR"


def batch(reqs, rates=None):
    return {"requests": reqs, "rates": rates or {}}


T6 = [
 ("public example 1", [], batch([["alice", 7, "2025-03-01", "EUR", "800.00"], ["alice", 7, "2025-03-05", "EUR", "300.00"]])),
 ("public example 2", [], batch([["bob", 3, "2025-03-01", "GBP", "100.00"]])),
 ("exactly 1,000.00 is not over the limit", ["R1", "R2"], batch([["carol", 1, "2025-04-01", "EUR", "1000.00"]])),
 ("1,000.01 needs Finance", ["R2"], batch([["carol", 1, "2025-04-01", "EUR", "1000.01"]])),
 ("same person, same vendor, 3 days apart: the second needs Finance, the first keeps its approvals", ["R3", "R6"], batch([["dan", 5, "2025-04-01", "EUR", "600.00"], ["dan", 5, "2025-04-04", "EUR", "600.00"]])),
 ("same person, different vendor: not added", ["R10"], batch([["dan", 5, "2025-04-01", "EUR", "600.00"], ["dan", 6, "2025-04-04", "EUR", "600.00"]])),
 ("different person, same vendor: not added", ["R10"], batch([["dan", 5, "2025-04-01", "EUR", "600.00"], ["erin", 5, "2025-04-04", "EUR", "600.00"]])),
 ("31 days apart: not added", ["R4"], batch([["fay", 2, "2025-05-01", "EUR", "600.00"], ["fay", 2, "2025-06-01", "EUR", "600.00"]])),
 ("exactly 30 days apart: added", ["R4"], batch([["fay", 2, "2025-05-01", "EUR", "600.00"], ["fay", 2, "2025-05-31", "EUR", "600.00"]])),
 ("three requests of 4,000.00: the third crosses 10,000.00", ["R2", "R3", "R6"], batch([["gus", 9, "2025-06-01", "EUR", "4000.00"], ["gus", 9, "2025-06-05", "EUR", "4000.00"], ["gus", 9, "2025-06-10", "EUR", "4000.00"]])),
 ("a total of exactly 10,000.00 does not need the CFO", ["R2", "R3"], batch([["gus", 9, "2025-06-01", "EUR", "6000.00"], ["gus", 9, "2025-06-05", "EUR", "4000.00"]])),
 ("USD 1,086.96 x 0.92 = 1,000.0032 rounds to 1,000.00: no Finance", ["R7", "R2"], batch([["hal", 4, "2025-07-01", "USD", "1086.96"]], {"USD": "0.92"})),
 ("convert each request before adding: 500.01 + 500.00 = 1,000.01 (adding first gives 1,000.00)", ["R7", "R3"], batch([["hal", 4, "2025-07-01", "USD", "1000.01"], ["hal", 4, "2025-07-02", "USD", "999.99"]], {"USD": "0.5"})),
 ("the window slides: the third request only adds the second", ["R12", "R3", "R6"], batch([["ida", 8, "2025-01-01", "EUR", "900.00"], ["ida", 8, "2025-01-21", "EUR", "200.00"], ["ida", 8, "2025-02-05", "EUR", "200.00"]])),
 ("leap year: 2024-01-31 to 2024-03-02 is 31 days, so not added", ["R11", "R4"], batch([["jo", 1, "2024-01-31", "EUR", "800.00"], ["jo", 1, "2024-03-02", "EUR", "300.00"]])),
 ("missing rate later in the batch rejects the whole batch", ["R9"], batch([["kim", 1, "2025-02-01", "EUR", "50.00"], ["kim", 1, "2025-02-02", "CHF", "50.00"]], {"USD": "0.92"})),
 ("same-day requests: the earlier one counts for the later one only", ["R5", "R6"], batch([["lee", 3, "2025-03-03", "EUR", "700.00"], ["lee", 3, "2025-03-03", "EUR", "700.00"]])),
 ("interleaved people, vendors and currencies", ["R3", "R7", "R10"], batch([["max", 1, "2025-08-01", "EUR", "400.00"], ["nia", 1, "2025-08-02", "GBP", "500.00"], ["max", 2, "2025-08-03", "EUR", "900.00"], ["max", 1, "2025-08-04", "USD", "700.00"], ["nia", 1, "2025-08-10", "GBP", "400.00"]], {"USD": "0.92", "GBP": "1.17"})),
]
main_cases("t06_split_purchases", T6, t06_call)


for d in sorted((HERE / "tasks").iterdir()):
    if (d / "gen.py").exists() and (not ONLY or d.name in ONLY):
        spec = importlib.util.spec_from_file_location(f"gen_{d.name}", d / "gen.py")
        g = importlib.util.module_from_spec(spec); spec.loader.exec_module(g)
        main_cases(d.name, g.ROWS, g.call)
