"""The samples and statements of the two cards of round 5 against each other, on the same data:

  SARFAR_BIN=/path/to/sarfar-v0.91.1 python3 -I cards/checks/across.py

1. The sample `invoice_totals` of both cards, on the same documents: the same result, or refused by both.
2. `allocate`, `add_months`, whole months, and the day counts of cards/python-5.md against the built-ins
   that cards/sarfar-0.91.md names, on random values (fixed seed).
3. `library.sfr` and `library.py`: one made-up task, solved from each card alone. A member borrows books:
   an adult has at most 4 loans, a child 2. Refused with fees above 10 EUR or an overdue loan. The wishes
   are lent in order while there is room; one for a title the member already has waits. A loan is due after
   its `days`, 28 when left out. The deposit is a rate of the sum of the prices, rounded half up to the cent.
The one difference that is known, and listed in cards/FAIRNESS-ROUND5.md, is asserted as it is: SARFAR reads
a decimal or an amount written as a JSON number or with an exponent, and the Python sample refuses it.
Prints one line per failure and a summary; exit code 1 on any failure."""
import importlib.util, json, os, random, re, subprocess, sys, tempfile
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path

HERE = Path(__file__).resolve().parent
BIN = os.environ["SARFAR_BIN"]
TMP = Path(tempfile.mkdtemp(dir=os.environ.get("BENCH_SCRATCH")))
bad = documents = values = 0


def fail(what, detail):
    global bad
    bad += 1
    print(f"FAIL {what}\n     {str(detail)[:500]}")


def sfr_call(src, fn, text):
    (TMP / "a.sfr").write_text(src)
    (TMP / "d.json").write_text(text)
    p = subprocess.run([BIN, "call", "a.sfr", fn, "--args-file", "d.json"], cwd=TMP, capture_output=True, text=True)
    if p.returncode in (4, 5):
        return "REFUSED"
    if p.returncode:
        return "STOPPED " + p.stderr
    out = json.loads(p.stdout)
    return out["Ok"]["value"] if set(out) == {"Ok"} else out


def py_call(fn, text):
    try:
        return json.loads(fn(text))
    except ValueError:
        return "REFUSED"
    except Exception as e:
        return "STOPPED " + repr(e)


def both(src, fn, py, what, text, want=None, number=False):
    """want: "REFUSED", "RESULT" or a value; number=True: SARFAR gives a result and Python refuses."""
    global documents
    documents += 1
    s, p = sfr_call(src, fn, text), py_call(py, text)
    if number:
        ok = isinstance(s, dict) and p == "REFUSED"
    else:
        ok = s == p and (want == s or want == "RESULT" and isinstance(s, dict))
    if not ok:
        fail(what, f"SARFAR: {s}\n     Python: {p}")


def edit(good, path, value):
    """The document with one value replaced (path "lines.0.quantity"); DROP takes the key away."""
    d = json.loads(json.dumps(good))
    *way, last = [int(p) if p.isdigit() else p for p in path.split(".")]
    at = d
    for p in way:
        at = at[p]
    if value is DROP:
        del at[last]
    else:
        at[last] = value
    return json.dumps(d)


DROP = object()
sfr_card = (HERE.parent / "sarfar-0.91.md").read_text()
py_card = (HERE.parent / "python-5.md").read_text()
sfr_blocks = re.findall(r"```sfr\n(.*?)```", sfr_card, re.S)
py = {}
sys.modules["cards"] = sys
for b in re.findall(r"```python\n(.*?)```", py_card, re.S):
    ns = {"__name__": "cards"}
    exec(re.sub(r"^print\(.*$", "", b, flags=re.M), ns)
    py.update(ns)

# ---- 1. the invoice of both cards
src = next(b for b in sfr_blocks if "invoice_totals(" in b)
eur = lambda a: {"amount": a, "currency": "EUR"}
inv = {"number": "R-1", "issued": "2026-03-01", "lines": [
    {"article": "A", "quantity": 2, "net": eur("100.00"), "tax_rate": "0.19", "delivered": "2026-03-05"},
    {"article": "B", "quantity": 1, "net": eur("0.50"), "tax_rate": "0.07"},
    {"article": "C", "quantity": 1, "net": eur("-5"), "tax_rate": "0", "delivered": None}]}


def invoice(what, text, *a, **k):
    both(src, "invoice_totals", py["invoice_totals"], "invoice: " + what, text, *a, **k)


invoice("good", json.dumps(inv), {"net": eur("95.50"), "tax": eur("19.04"), "last_delivery": "2026-03-05", "items": 3})
invoice("19.990 is 19.99", edit(inv, "lines.0.net.amount", "19.990"), "RESULT")
invoice("no lines", edit(inv, "lines", []), "REFUSED")
STRICT = [("quantity", 0), ("quantity", "2"), ("quantity", 2.0), ("quantity", True), ("quantity", None), ("quantity", DROP), ("net", "1.00"), ("net", 1), ("net", None), ("net", eur("1.005")),
          ("net", {"amount": "1.00", "currency": "USD"}), ("net", {"amount": "1.00"}), ("net", {**eur("1.00"), "x": 1}), ("article", 7), ("article", None), ("colour", "red"),
          ("delivered", "2026-02-30"), ("delivered", "20260305"), ("delivered", "2026-W01-1"), ("delivered", "05.03.2026"), ("delivered", 3)]
FORMS = ["abc", "NaN", "Infinity", " 1", "1 ", "+1", "01", "1_000", "1,5", ".5", "1.", "", "-", "0x1", "\u0661"]
for k, v in STRICT + [("net", eur(f)) for f in FORMS] + [("tax_rate", f) for f in FORMS]:
    invoice(f"{k} = {v}", edit(inv, f"lines.0.{k}", v), "REFUSED")
for k, v in [("issued", DROP), ("lines", {}), ("number", 1), ("note", "x")]:
    invoice(f"{k} = {v}", edit(inv, k, v), "REFUSED")
invoice("a key twice", json.dumps(inv).replace('"quantity": 2,', '"quantity": 2, "quantity": 2,'), "REFUSED")
for t in ("", "[]", "{}", "{", "null", json.dumps(inv) + "x", json.dumps(inv).replace('"100.00"', "NaN")):
    invoice(t[:20], t, "REFUSED")
for v in ("1e2", 100, 12.5):
    invoice(f"amount {v!r}", edit(inv, "lines.0.net.amount", v), number=True)
    invoice(f"tax_rate {v!r}", edit(inv, "lines.0.tax_rate", v), number=True)

# ---- the small sample of contracts and checks: result, refusal
loans = next(b for b in sfr_blocks if "plan(" in b)
for titles, limit in ((["a", "b"], 2), ([], 1), (["a", "b"], 1), (["a"], 0)):
    both(loans, "plan", lambda t: json.dumps([vars(l) for l in py["plan"](**json.loads(t))]) if t else "", f"plan {titles} {limit}",
         json.dumps({"titles": titles, "limit": limit}), [{"title": t, "days": 28} for t in titles] if len(titles) <= limit and limit > 0 else "REFUSED")

# ---- 2. the functions the Python card writes out, against the built-ins of the SARFAR card
rnd = random.Random(5)
prog, want = ["main {"], []
for _ in range(400):
    m, w = Decimal(rnd.randint(-20000, 20000)) / 100, [Decimal(rnd.randint(0, 40)) / rnd.choice((1, 10)) for _ in range(rnd.randint(1, 6))] + [Decimal(1)]
    prog.append(f'    echo(allocate(money({m:f}d, "EUR"), [{", ".join(f"{x:f}d" for x in w)}]))')
    want.append("[" + ", ".join(f"EUR {x + 0:.2f}" for x in py["allocate"](m, w)) + "]")
lit = lambda d: f"date({d.year}, {d.month}, {d.day})"
for i in range(600):
    a = date(2023, 1, 1) + timedelta(days=rnd.randint(0, 1500))
    if i % 2:
        a = (a.replace(day=1) - timedelta(days=rnd.randint(1, 2)))           # many month ends
    b, n = a + timedelta(days=rnd.randint(0, 900)), rnd.randint(-30, 30)
    if i % 3 == 0:
        b = max(a, b.replace(day=1) - timedelta(days=1))
    prog.append(f"    echo(add_months({lit(a)}, {n}, MonthEnd.Clamp))")
    want.append(str(py["add_months"](a, n)))
    prog.append(f"    echo(months_between({lit(a)}, {lit(b)}, MonthEnd.Clamp))")
    want.append(str(max(k for k in range(40) if py["add_months"](a, k) <= b)))
    base = 360 * (b.year - a.year) + 30 * (b.month - a.month)
    for name, days in (("Actual", (b - a).days), ("Thirty360European", base + min(b.day, 30) - min(a.day, 30)),
                       ("Thirty360BondBasis", base + (min(b.day, 30) if a.day >= 30 else b.day) - min(a.day, 30))):
        prog.append(f"    echo(day_count({lit(a)}, {lit(b)}, DayCount.{name}))")
        want.append(str(days))
(TMP / "v.sfr").write_text("\n".join(prog) + "\n}\n")
p = subprocess.run([BIN, "run", "v.sfr"], cwd=TMP, capture_output=True, text=True)
got = p.stdout.splitlines()
values = len(want)
if p.returncode or len(got) != len(want):
    fail("the built-ins", p.stderr or f"{len(got)} lines, not {len(want)}")
wrong = [(l.strip(), g, w) for l, g, w in zip(prog[1:], got, want) if g != w]
if wrong:
    fail(f"{len(wrong)} values differ", wrong[:4])

# ---- 3. the library
src3 = (HERE / "library.sfr").read_text()
spec = importlib.util.spec_from_file_location("library_solution", HERE / "library.py")
lib = importlib.util.module_from_spec(spec)
sys.modules["library_solution"] = lib
spec.loader.exec_module(lib)
doc = {"member": {"name": "Ada", "kind": "adult", "fees": eur("10.00")}, "today": "2026-02-10",
       "open_loans": [{"title": "Emma", "due": "2026-02-10"}],
       "wishes": [{"title": "Dune", "price": eur("9.99"), "days": 7}, {"title": "Emma", "price": eur("5.00")}, {"title": "Ulysses", "price": eur("20.06")},
                  {"title": "Momo", "price": eur("7.00"), "days": None}, {"title": "Faust", "price": eur("3.00")}], "deposit_rate": "0.1"}


def library(what, text, *a, **k):
    both(src3, "lend", lib.lend, "library: " + what, text, *a, **k)


library("good", json.dumps(doc), {"lent": [{"title": "Dune", "due": "2026-02-17"}, {"title": "Ulysses", "due": "2026-03-10"}, {"title": "Momo", "due": "2026-03-10"}],
                                  "waiting": ["Emma", "Faust"], "deposit": eur("3.71"), "next_due": "2026-02-10"})
library("a child", edit(doc, "member.kind", "child"), {"lent": [{"title": "Dune", "due": "2026-02-17"}], "waiting": ["Emma", "Ulysses", "Momo", "Faust"], "deposit": eur("1.00"), "next_due": "2026-02-10"})
library("a child over the limit", json.dumps({**doc, "member": {**doc["member"], "kind": "child"}, "open_loans": doc["open_loans"] * 3}), "RESULT")
library("nothing", json.dumps({**doc, "open_loans": [], "wishes": []}), {"lent": [], "waiting": [], "deposit": eur("0.00"), "next_due": None})
for k, v in [("member.fees", eur("10.01")), ("open_loans.0.due", "2026-02-09"), ("member.kind", "cat"), ("member.fees", eur("-1")), ("wishes.0.price", eur("0")), ("deposit_rate", "1.1"),
             ("deposit_rate", "-0.1"), ("wishes.0.days", "7"), ("wishes.0.pages", 3), ("today", DROP), ("wishes.0.price", eur("9.999"))]:
    library(f"{k} = {v}", edit(doc, k, v), "REFUSED")
s = sfr_call(src3, "lend", edit(doc, "wishes.0.days", 0))      # a rule about the result: both programs stop, and neither calls it a refusal
q = py_call(lib.lend, edit(doc, "wishes.0.days", 0))
documents += 1
if not (s.startswith("STOPPED") and "SFR-E0105" in s and q.startswith("STOPPED CheckFailed")):
    fail("library: a broken rule about the result", f"{s} / {q}")

print(f"both cards: {documents} documents through both samples and both library programs, {values} values of the built-ins, {bad} failed")
sys.exit(1 if bad else 0)
