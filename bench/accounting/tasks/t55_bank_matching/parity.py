"""Do the contracts of sig.sfr and the checks of sig.py agree? Every rule with a value that passes and one that
fails, then every reference result and 400 disturbed ones, through both sides; the same rule must be the first broken one.

  python3 -I parity.py          # needs cases.json, ref.py, gen.py; SARFAR_BIN"""
import copy, dataclasses, importlib.util, json, os, random, re, subprocess, sys, tempfile, typing
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path


def eur(s):
    return {"amount": s, "currency": "EUR"}


def pay(number, paid, off="0.00"):
    return {"number": number, "paid": eur(paid), "written_off": eur(off)}


REQUEST = {"opening_balance": eur("100.00"), "closing_balance": eur("690.00"), "tolerance_amount": eur("5.00"), "tolerance_pct": "2",
           "lines": [{"line_id": "L1", "customer_id": "C", "amount": eur("596.00"), "references": ["A", "B"]},
                     {"line_id": "L2", "customer_id": None, "amount": eur("-26.00"), "references": []},
                     {"line_id": "L3", "customer_id": None, "amount": eur("20.00"), "references": ["A"]}],
           "invoices": [{"number": "A", "customer_id": "C", "due_on": "2026-03-01", "original": eur("300.00"), "open": eur("300.00")},
                        {"number": "B", "customer_id": "C", "due_on": "2026-03-05", "original": eur("400.00"), "open": eur("300.00")}]}
RESULT_DOC = {"lines": [{"line_id": "L1", "payments": [pay("A", "300.00"), pay("B", "296.00", "4.00")], "unapplied": eur("0.00")},
                        {"line_id": "L2", "payments": [], "unapplied": eur("-26.00")},
                        {"line_id": "L3", "payments": [], "unapplied": eur("20.00")}],
              "invoices": [{"number": "A", "open": eur("0.00")}, {"number": "B", "open": eur("0.00")}],
              "total_written_off": eur("4.00"), "total_unapplied": eur("20.00")}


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


L1, L2, L3, A, B = ("lines", 0), ("lines", 1), ("lines", 2), ("invoices", 0), ("invoices", 1)
PB = (*L1, "payments", 1)
SAME = both()
# B 4.00 short: left open instead of written off, which the rules allow too
LEFT_OPEN = both(put("r", *PB, pay("B", "296.00")), put("r", *B, "open", eur("4.00")), put("r", "total_written_off", eur("0.00")))
# for each rule, in the order of checks.md: a change that still passes, a change that breaks it first
RULES = [
    (SAME, put("q", *L2, "amount", eur("0.00"))),
    (put("q", *L1, "references", []), put("q", *L1, "references", ["A", "B", "A"])),
    (put("q", *B, "original", eur("300.00")), put("q", *B, "original", eur("299.99"))),
    (put("q", "tolerance_amount", eur("4.00")), put("q", "tolerance_amount", eur("-0.01"))),
    (put("q", "tolerance_pct", "100"), put("q", "tolerance_pct", "100.1")),
    (SAME, put("q", *L3, "line_id", "L1")),
    (SAME, put("q", *B, "number", "A")),
    (both(put("q", "opening_balance", eur("0.00")), put("q", "closing_balance", eur("590.00"))), put("q", "closing_balance", eur("690.01"))),
    (SAME, put("r", "lines", [RESULT_DOC["lines"][i] for i in (0, 2, 1)])),
    (SAME, put("r", "invoices", RESULT_DOC["invoices"][::-1])),
    (put("r", *L1, "payments", [pay("B", "296.00", "4.00"), pay("A", "300.00")]), put("r", *L1, "payments", [pay("A", "300.00"), pay("B", "0.00", "4.00")])),
    (SAME, put("r", *PB, "number", "X")),
    (SAME, put("r", *L3, "unapplied", eur("-0.01"))),
    (SAME, put("r", *L3, "unapplied", eur("19.99"))),
    (LEFT_OPEN, put("r", *B, "open", eur("-0.01"))),
    (LEFT_OPEN, put("r", *B, "open", eur("4.00"))),
    (put("q", "tolerance_amount", eur("4.00")), put("q", "tolerance_amount", eur("3.99"))),
    (LEFT_OPEN, put("r", "total_written_off", eur("0.00"))),
    (SAME, put("r", "total_unapplied", eur("-6.00"))),
]
DECIMALS = {"tolerance_pct"}                      # fields that hold a decimal as a string
WORDS = {"number": ["R-1", "R-2", "R-3", "R-703"], "customer_id": ["C-1", "C-2", "C-3"], "line_id": ["L1", "L2", "B03"]}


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
