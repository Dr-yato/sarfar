"""Builds tasks/*/cases.json from the inputs below and the Python reference solutions.
The SARFAR reference solutions must then agree (harness.py --check-refs)."""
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

def write(task, cases):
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
