"""Do the contracts of sig.sfr and the checks of sig.py agree? Every rule with a value that passes and one that
fails, then every reference result and 400 disturbed ones, through both sides; the same rule must be the first broken one.

  python3 -I parity.py          # needs cases.json, ref.py, gen.py; SARFAR_BIN"""
import copy, dataclasses, importlib.util, json, os, random, re, subprocess, sys, tempfile, typing
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path


def eur(s):
    return {"amount": s, "currency": "EUR"}


REQUEST = {"order": {"order_number": "B-1", "freight": eur("10.00"), "prepayment": eur("50.00"), "lines": [
               {"line": 1, "article": "Pump", "quantity": 10, "unit_price": eur("20.00"), "discount_pct": "10"},
               {"line": 2, "article": "Hose", "quantity": 5, "unit_price": eur("4.00"), "discount_pct": "0"}]},
           "credit_limit": eur("500.00"), "open_balance": eur("100.00"),
           "shipments": [{"shipment_number": "S1", "shipped_on": "2026-03-02", "lines": [{"line": 1, "quantity": 4}]},
                         {"shipment_number": "S2", "shipped_on": "2026-03-05", "lines": [{"line": 1, "quantity": 6}, {"line": 2, "quantity": 5}]}]}
RESULT_DOC = {"invoices": [
                  {"shipment_number": "S1", "shipped_on": "2026-03-02", "goods": eur("72.00"), "freight": eur("10.00"),
                   "prepayment_used": eur("50.00"), "to_pay": eur("32.00")},
                  {"shipment_number": "S2", "shipped_on": "2026-03-05", "goods": eur("128.00"), "freight": eur("0.00"),
                   "prepayment_used": eur("0.00"), "to_pay": eur("128.00")}],
              "held": [], "prepayment_left": eur("0.00"), "balance_after": eur("260.00")}


def put(where, *path):
    """put("q", path..., value) changes the request, put("r", ...) the result."""
    *path, value = path

    def change(request, result):
        at = request if where == "q" else result
        for k in path[:-1]:
            at = at[k]
        at[path[-1]] = value
    return change


def both(*changes):
    def change(request, result):
        for c in changes:
            c(request, result)
    return change


L1, S1, S2, I1, I2 = ("order", "lines", 0), ("shipments", 0), ("shipments", 1), ("invoices", 0), ("invoices", 1)
SAME = both()
# for each rule, in the order of checks.md: a change that still passes, a change that breaks it first
RULES = [
    (put("q", *L1, "quantity", 11), put("q", *L1, "quantity", 0)),
    (put("q", *L1, "unit_price", eur("20.01")), put("q", *L1, "unit_price", eur("-0.01"))),
    (put("q", *L1, "discount_pct", "0"), put("q", *L1, "discount_pct", "100.5")),
    (put("q", "order", "freight", eur("10.01")), put("q", "order", "freight", eur("-0.01"))),
    (SAME, put("q", "order", "prepayment", eur("-50.00"))),
    (put("q", *S1, "lines", 0, "quantity", 1), put("q", *S1, "lines", 0, "quantity", 0)),
    (SAME, put("q", *S1, "lines", [])),
    (put("q", "credit_limit", eur("260.00")), put("q", "credit_limit", eur("-0.01"))),
    (both(put("q", "open_balance", eur("0.00")), put("r", "balance_after", eur("160.00"))), put("q", "open_balance", eur("-0.01"))),
    (SAME, put("q", "order", "lines", 1, "line", 1)),
    (SAME, put("q", *S2, "shipment_number", "S1")),
    (put("q", *S2, "lines", [{"line": 2, "quantity": 1}]), put("q", *S2, "lines", 1, "line", 7)),
    (SAME, put("r", "held", ["S2"])),
    (SAME, put("r", *I2, "shipment_number", "S1")),
    (put("r", *I2, "shipped_on", "2026-03-02"), put("r", *I2, "shipped_on", "2026-03-01")),
    (both(put("r", *I2, "goods", eur("0.00")), put("r", *I2, "to_pay", eur("0.00")), put("r", "balance_after", eur("132.00"))),
     both(put("r", *I2, "goods", eur("-0.01")), put("r", *I2, "to_pay", eur("-0.01")))),
    (SAME, put("r", *I1, "to_pay", eur("31.99"))),
    (SAME, both(put("r", *I2, "goods", eur("128.01")), put("r", *I2, "to_pay", eur("128.01")))),
    (SAME, both(put("r", *I2, "freight", eur("0.01")), put("r", *I2, "to_pay", eur("128.01")))),
    (SAME, put("r", "prepayment_left", eur("-0.01"))),
    (both(put("q", "order", "prepayment", eur("50.01")), put("r", "prepayment_left", eur("0.01"))), put("r", "prepayment_left", eur("0.01"))),
    (SAME, put("r", "balance_after", eur("260.01"))),
    (put("q", "credit_limit", eur("260.00")), put("q", "credit_limit", eur("259.99"))),
]
DECIMALS = {"discount_pct"}                       # fields that hold a decimal as a string
WORDS = {"shipment_number": ["S-1", "S-2"]}       # other values for a disturbed text


# ---------- the comparison (the same text in t51 to t55) ----------

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
SARFAR = os.environ.get("SARFAR_BIN", "sarfar")
META = json.loads((HERE / "meta.json").read_text())
FN = META["function"]


def load(name):
    spec = importlib.util.spec_from_file_location(f"{HERE.name}_{name}", HERE / f"{name}.py")
    m = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = m
    spec.loader.exec_module(m)
    return m


REF, GEN = load("ref"), load("gen")
SIG_SFR, SIG_PY = (HERE / "sig.sfr").read_text(), (HERE / "sig.py").read_text()
CLAUSES = re.findall(r"^    ((?:invariant|requires|ensures) .*)$", SIG_SFR, re.M)
CHECKS = re.findall(r"^ +if not (.*):\n +raise (ValueError|CheckFailed)\(\"(.*)\"\)$", SIG_PY, re.M)
RESULT_TYPE = re.search(rf"^{FN}\(.*\) -> (?:Result\[(\w+), string\]|(\w+))$", SIG_SFR, re.M)
RESULT = RESULT_TYPE.group(1) or RESULT_TYPE.group(2)
PAIR = {message: clause for clause, (_, _, message) in zip(CLAUSES, CHECKS)}   # both files list the rules in the same order


def build(tp, v):
    """A value of a dataclass field's type from JSON, without any check of the ticket."""
    args = typing.get_args(tp)
    if type(None) in args:
        return None if v is None else build(args[0], v)
    if typing.get_origin(tp) is list:
        return [build(args[0], x) for x in v]
    if dataclasses.is_dataclass(tp):
        return tp(**{f: build(t, v[f]) for f, t in typing.get_type_hints(tp).items()})
    if tp is Decimal:
        return Decimal(v["amount"] if isinstance(v, dict) else v)
    return date.fromisoformat(v) if tp is date else v


def python_side(request, result):
    try:
        r = REF.read_request(json.dumps(request))
        REF.check_request(r)
        REF.check_result(r, build(getattr(REF, RESULT), result))
    except (ValueError, REF.CheckFailed) as e:
        return PAIR.get(str(e), f"not a rule: {e}")
    return "accepted"


def sarfar_side(request, result, folder):
    (folder / "request.json").write_text(json.dumps(request))
    (folder / "result.json").write_text(json.dumps(result))
    p = subprocess.run([SARFAR, "call", "probe.sfr", FN, "--args-file", "request.json", "--allow-read"],
                       cwd=folder, capture_output=True, text=True, timeout=20)
    if p.returncode == 0:
        return "accepted"
    m = re.search(r"`((?:invariant|requires|ensures) .*?)`", p.stderr)
    kind = {5: ("invariant", "requires"), 1: ("ensures",)}.get(p.returncode, ())
    return m.group(1) if m and m.group(1).startswith(kind) else f"exit {p.returncode}: {p.stderr[:600]}"


def leaves(v, path=()):
    if isinstance(v, dict) and set(v) == {"amount", "currency"} or not isinstance(v, (dict, list)):
        yield path
    elif isinstance(v, list):
        yield path
        for i, x in enumerate(v):
            yield from leaves(x, path + (i,))
    else:
        for k, x in v.items():
            yield from leaves(x, path + (k,))


def disturb(rng, doc):
    """A copy with one value changed to another of the same kind; None when there is nothing to change."""
    doc = copy.deepcopy(doc)
    path = rng.choice([p for p in leaves(doc) if p])
    at = doc
    for k in path[:-1]:
        at = at[k]
    v = at[path[-1]]
    if isinstance(v, bool):
        new = not v
    elif isinstance(v, int):
        new = v + rng.choice([-v, -1, 1, 5])
    elif isinstance(v, dict):
        d = Decimal(v["amount"])
        new = {"amount": str(rng.choice([-d, d + Decimal("0.01"), d - Decimal("0.01"), d + 100, d - 100, d * 0])), "currency": "EUR"}
    elif isinstance(v, list):
        if not v:
            return None
        new = rng.choice([v[1:], v[:-1], v + v[:1], v[::-1]])
    elif isinstance(v, str) and re.fullmatch(r"\d{4}-\d\d-\d\d", v):
        new = (date.fromisoformat(v) + timedelta(days=rng.choice([-400, -31, -1, 1, 31, 400]))).isoformat()
    elif isinstance(v, str) and re.fullmatch(r"-?\d+(\.\d+)?", v) and path[-1] in DECIMALS:
        new = str(Decimal(v) + rng.choice([-200, -1, 1, 200]))
    elif isinstance(v, str):
        same = [w for w in WORDS.get(path[-1], []) if w != v] or ["another"]
        new = rng.choice(same)
    else:
        return None
    at[path[-1]] = new
    return doc


def main():
    assert len(CLAUSES) == len(CHECKS) == len(RULES) == len(PAIR), (len(CLAUSES), len(CHECKS), len(RULES), len(PAIR))
    table = (HERE / "checks.md").read_text().replace("\\|", "|")
    faults = 0

    def compare(what, request, result, expected=None):
        nonlocal faults
        a, b = python_side(request, result), sarfar_side(request, result, folder)
        if a != b or (expected and a != expected):
            faults += 1
            print(f"DIFFERENT {what}\n  Python: {a}\n  SARFAR: {b}\n  expected: {expected}")
        return a

    with tempfile.TemporaryDirectory() as t:
        folder = Path(t)
        planted = f'    planted: {RESULT} := {RESULT}.from_json(read_file("result.json").expect("file")).expect("planted")\n'
        planted += "    return Result.Ok(value: planted)\n" if META.get("rejects") else "    return planted\n"
        (folder / "probe.sfr").write_text(SIG_SFR.replace("    // your code\n", planted))
        compare("the base values", REQUEST, RESULT_DOC, "accepted")
        for clause, (condition, _, message), (good, bad) in zip(CLAUSES, CHECKS, RULES):
            assert clause in table and message in table and condition in table, f"checks.md lacks {clause}"
            for change, expected in ((good, "accepted"), (bad, clause)):
                request, result = copy.deepcopy(REQUEST), copy.deepcopy(RESULT_DOC)
                change(request, result)
                compare(clause, request, result, expected)
        print(f"{len(RULES)} rules, each with a value that passes and one that fails")
        cases = [c for g in ("public", "hidden") for c in json.loads((HERE / "cases.json").read_text())[g]
                 if "input" in c and c["expected"] != "ERROR"]
        for c in cases:
            compare(c["why"], c["input"], c["expected"], "accepted")
        rng, seen, n = random.Random(51), {}, 0
        while n < 400:
            c = rng.choice(cases)
            request, result = c["input"], c["expected"]
            if rng.random() < 0.3:
                request = disturb(rng, request)
            else:
                result = disturb(rng, result)
            if request is None or result is None:
                continue
            n += 1
            a = compare("a disturbed case: " + c["why"], request, result)
            seen[a] = seen.get(a, 0) + 1
        print(f"{len(cases)} reference results and {n} disturbed ones; {seen.get('accepted', 0)} of these were accepted by both, "
              f"the rest broke {len(seen) - ('accepted' in seen)} different rules")
    print("the two sides agree" if not faults else f"{faults} DIFFERENCES")
    sys.exit(1 if faults else 0)


if __name__ == "__main__":
    main()
