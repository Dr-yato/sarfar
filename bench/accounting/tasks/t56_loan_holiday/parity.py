"""Shows that the two sides of t56_loan_holiday check the same rules, and that the hidden tests see every tempting reading.

  SARFAR_BIN=... python3 -I tasks/t56_loan_holiday/parity.py"""
import copy, dataclasses, json, os, random, re, subprocess, sys, tempfile, types, typing
from datetime import date, timedelta
from decimal import Decimal
from pathlib import Path

sys.dont_write_bytecode = True


def eur(s):
    return {"amount": s, "currency": "EUR"}


def add(holder, key, by):
    holder[key] = eur(str(Decimal(holder[key]["amount"]) + Decimal(by)))


# Values that break one rule and none before it, made from the good document whose test starts with BASE.
BASE = "an extra repayment in a holiday month"     # 1000.00 at 12%, 4 instalments of 300.00, holiday 2, extra (2, 50.00)
FUZZ = 400
DECIMALS = {"annual_rate"}


def line(i, **by):
    def change(request, result):
        for key, amount in by.items():
            add(result["lines"][i], key, amount)
    return change


def ask(**fields):
    return lambda request, result: request.update(fields)


def say(**by):
    return lambda request, result: [add(result, k, v) for k, v in by.items()]


def drop_all(request, result):
    result["lines"] = []


def number_two(request, result):
    result["lines"][1]["number"] = 5


def same_day(request, result):
    result["lines"][1]["due_date"] = result["lines"][0]["due_date"]


def first_day(request, result):
    result["lines"][0]["due_date"] = "2026-01-09"


def pay_in_holiday(request, result):       # 7.10 of interest paid in the holiday month
    line(1, payment="7.10", interest_paid="7.10")(request, result)


def lose_extra(request, result):           # the extra repayment booked as principal of the next month
    request["extra_repayments"][0]["amount"] = eur("40.00")


extra = lambda n, a: {"number": n, "amount": eur(a)}
BREAK = {
 "C1": ask(extra_repayments=[extra(0, "50.00")]),
 "C2": [ask(extra_repayments=[extra(2, "0.00")]), ask(extra_repayments=[extra(2, "-1.00")])],
 "C3": [ask(loan=eur("0.00")), ask(loan=eur("-1.00"))],
 "C4": [ask(annual_rate="-0.1"), ask(annual_rate="25.01")],
 "C5": [ask(months=1), ask(months=481)],
 "C6": ask(instalment=eur("0.00")),
 "C7": ask(holidays=[1, 2, 3, 1]),
 "C8": [ask(holidays=[4]), ask(holidays=[0])],
 "C9": ask(holidays=[2, 2]),
 "C10": ask(extra_repayments=[extra(5, "50.00")]),
 "C11": ask(extra_repayments=[extra(2, "25.00"), extra(2, "25.00")]),
 "C12": [drop_all, ask(months=3)],
 "C13": [number_two, same_day],
 "C14": first_day,
 "C15": [line(0, interest="-10.01"), line(1, interest_paid="-0.01"), line(0, principal="-290.01"), line(0, interest_set_aside="-0.01")],
 "C16": line(0, payment="0.01"),
 "C17": pay_in_holiday,
 "C18": [line(1, balance="0.01"), line(0, principal="-1.00", interest_paid="1.00")],
 "C19": line(3, principal="-0.01", payment="-0.01", balance="0.01"),
 "C20": line(3, interest_set_aside="0.01"),
 "C21": [say(total_interest="0.01"), line(0, interest="0.01")],
 "C22": line(0, interest_paid="0.01", payment="0.01"),
 "C23": say(total_paid="-0.01"),
 "C24": lose_extra,
}
# In "C12" three agreed months refuse the four lines; the holiday 2 stays in order.

LOOP = "        interest = cents(balance * request.annual_rate / 1200)\n"
MUTANTS = {
 "holiday interest is added to the loan": [
     ("        aside = owed - interest_paid\n", "        aside = owed - interest_paid\n        if n in request.holidays:\n            aside, balance = ZERO, balance + owed\n")],
 "interest is charged on the interest set aside": [(LOOP, LOOP.replace("(balance *", "((balance + aside) *"))],
 "a holiday moves the end by a month": [
     ("range(1, request.months + 1)", "range(1, request.months + len(request.holidays) + 1)"),
     ("n == request.months or", "n == request.months + len(request.holidays) or")],
 "an extra repayment pays the interest set aside first": [
     ("        balance -= extra\n", "        first = min(aside, extra)\n        aside -= first\n        balance -= extra - first\n")],
 "each due date from the one before (31, 28, 28)": [
     ("months_after(request.first_due, n - 1), interest", "months_after(lines[-1].due_date, 1) if lines else request.first_due, interest")],
 "the 10% limit counts years of the loan": [("months_after(request.first_due, n - 1).year", "(n - 1) // 12")],
 "the 10% limit is for each extra repayment": [("by_year[year] = by_year.get(year, ZERO) + amount", "by_year[n] = amount")],
 "the 10% limit is on what is left of the loan": [("if extra > 0 and extra >= balance:", "if extra > 0 and (extra >= balance or extra * 10 > balance + extra):")],
 "an extra repayment lowers this month's interest": [
     (LOOP, LOOP.replace("(balance *", "((balance - extras.get(n, ZERO)) *"))],
 "the last instalment is never above the agreed one": [("if n == request.months or request", "if request")],
 "an uncovered interest makes the repayment negative": [("min(request.instalment, owed)", "owed")],
 "an extra repayment after the end is ignored": [("    if extras:\n", "    if False:\n")],
 "an extra repayment may settle the loan": [("extra >= balance:", "extra > balance:")],
 "interest is rounded half to even": [("interest = cents(balance * request.annual_rate / 1200)", "interest = (balance * request.annual_rate / 1200).quantize(CENT)")],
}


# ---------- the engine, the same text in every task ----------
# 1. every pair of checks.md: a value that breaks the rule is refused by both sides, for that rule, and the good
#    documents of cases.json pass every rule on both sides;
# 2. random changes to good results: both sides give the same verdict, rule by rule;
# 3. the results worked out by hand in gen.py are the expected results;
# 4. every tempting wrong reading (MUTANTS) fails at least one hidden test.

HERE = Path(__file__).resolve().parent
SARFAR = os.environ.get("SARFAR_BIN", "sarfar")
META = json.loads((HERE / "meta.json").read_text())


def module(source, name):
    m = types.ModuleType(name)
    sys.modules[name] = m   # dataclasses look their module up
    exec(compile(source, name, "exec"), m.__dict__)
    return m


REF = module((HERE / "ref.py").read_text(), "ref_module")
GEN = module((HERE / "gen.py").read_text(), "gen_module")
CASES = json.loads((HERE / "cases.json").read_text())


def pairs():
    """The table of checks.md: rule id -> (SARFAR clause, Python message)."""
    out = {}
    for line in (HERE / "checks.md").read_text().splitlines():
        cells = [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", line)]
        if len(cells) == 6 and re.fullmatch(r"C\d+", cells[1]):
            out[cells[1]] = (cells[3].strip("`"), re.search(r'"(.*)"$', cells[4])[1])
    return out


PAIRS = pairs()


def clauses(source):
    return re.findall(r"^    ((?:invariant|requires|ensures) .*)$", source, re.M)


def driver():
    """sig.sfr with an entry that is handed its result: the clauses are the ones of the declaration, unchanged."""
    s = (HERE / "sig.sfr").read_text()
    head = re.search(r"^%s\((.*)\) -> (.*)$" % META["function"], s, re.M)
    kind, wrapped = head[2], re.fullmatch(r"Result\[(\w+), string\]", head[2])
    inner = wrapped[1] if wrapped else kind
    s = s.replace(head[0], f"{META['function']}({head[1]}, given: {inner}) -> {kind}")
    return s.replace("    // your code", "    return Result.Ok(value: given)" if wrapped else "    return given")


def sarfar_verdict(folder, request, result):
    (folder / "args.json").write_text(json.dumps({**request, "given": result}))
    p = subprocess.run([SARFAR, "call", "driver.sfr", META["function"], "--args-file", "args.json"], cwd=folder, capture_output=True, text=True)
    if p.returncode == 0:
        return "passes"
    for rule, (clause, _) in PAIRS.items():
        if f"`{clause}`" in p.stderr.splitlines()[0] and re.search("SFR-E0122|SFR-E0105", p.stderr):
            return rule
    return "other: " + p.stderr[:300]


def build(kind, v):
    if typing.get_origin(kind) is list:
        return [build(typing.get_args(kind)[0], x) for x in v]
    if typing.get_origin(kind) is typing.Union:
        return None if v is None else build(typing.get_args(kind)[0], v)
    if dataclasses.is_dataclass(kind):
        hints = typing.get_type_hints(kind)
        assert hints.keys() == v.keys(), (kind, v)
        return kind(**{k: build(t, v[k]) for k, t in hints.items()})
    if kind is Decimal:
        return Decimal(v["amount"] if isinstance(v, dict) else v)
    if kind is date:
        return date.fromisoformat(v)
    return kind(v)


def python_verdict(request, result):
    try:
        r = REF.read_request(json.dumps(request))
        REF.check_request(r)
        out = build(typing.get_type_hints(REF.check_result)["result"], result)
        REF.check_result(r, out)
    except (ValueError, REF.CheckFailed) as e:
        for rule, (clause, message) in PAIRS.items():
            if message == str(e) and isinstance(e, REF.CheckFailed) == clause.startswith("ensures"):
                return rule
        return f"other: {e}"
    return "passes"


def places(v, at=()):
    """Every scalar of a document, as a path; an amount counts as one scalar."""
    if isinstance(v, dict) and set(v) != {"amount", "currency"}:
        return [p for k, x in v.items() for p in places(x, at + (k,))]
    if isinstance(v, list):
        return [at] * bool(v) + [p for i, x in enumerate(v) for p in places(x, at + (i,))]
    return [at]


def shaken(rng, doc):
    doc = copy.deepcopy(doc)
    at = rng.choice(places(doc))
    holder = doc
    for k in at[:-1]:
        holder = holder[k]
    v = holder[at[-1]]
    if isinstance(v, list):
        i = rng.randrange(len(v))
        if rng.random() < 0.5:
            del v[i]
        else:
            v.insert(rng.randrange(len(v) + 1), v[i])
    elif isinstance(v, dict):
        old = Decimal(v["amount"])
        v["amount"] = str(rng.choice([old + Decimal("0.01"), old - Decimal("0.01"), -old, Decimal("0.00"), old + 5, old - 100]))
    elif isinstance(v, bool):
        holder[at[-1]] = not v
    elif isinstance(v, int):
        holder[at[-1]] = v + rng.choice([-1, 1])
    elif isinstance(v, str) and re.fullmatch(r"\d{4}-\d\d-\d\d", v):
        holder[at[-1]] = (date.fromisoformat(v) + timedelta(days=rng.choice([-31, -1] if v[0] == "9" else [-31, -1, 1, 31]))).isoformat()
    elif isinstance(v, str) and re.fullmatch(r"-?[\d.]+", v) and at[-1] in DECIMALS:
        holder[at[-1]] = str(Decimal(v) + rng.choice([-1, 1]))
    return doc


def outcome(code, case):
    text = case["text"] if "text" in case else json.dumps(case["input"])
    try:
        got = json.loads(getattr(code, META["function"])(text))
    except ValueError:
        got = "ERROR"
    except code.CheckFailed:
        return "caught by a check"
    except Exception as e:
        return f"crashed: {e!r}"
    return "right" if got == case["expected"] else "refused" if got == "ERROR" else "wrong"


def main():
    faults = 0
    sarfar, python = clauses((HERE / "sig.sfr").read_text()), re.findall(r'raise (?:ValueError|CheckFailed)\("(.*)"\)', (HERE / "sig.py").read_text())
    assert sarfar == [c for c, _ in PAIRS.values()] and python == [m for _, m in PAIRS.values()], "checks.md is not the declarations"
    good = [c for c in CASES["public"] + CASES["hidden"] if c["expected"] != "ERROR" and "input" in c]
    base = next(c for c in good if c["why"].startswith(BASE))
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        (folder / "driver.sfr").write_text(driver())
        for c in good:
            both = sarfar_verdict(folder, c["input"], c["expected"]), python_verdict(c["input"], c["expected"])
            if both != ("passes", "passes"):
                faults += 1
                print("GOOD DOCUMENT REFUSED", c["why"], both)
        print(f"{len(good)} good documents pass every rule on both sides")
        for rule in PAIRS:
            for change in BREAK[rule] if isinstance(BREAK[rule], list) else [BREAK[rule]]:
                request, result = copy.deepcopy(base["input"]), copy.deepcopy(base["expected"])
                change(request, result)
                both = sarfar_verdict(folder, request, result), python_verdict(request, result)
                if both != (rule, rule):
                    faults += 1
                    print("PAIR DIFFERS", rule, both)
        print(f"{len(PAIRS)} pairs: a value that breaks the rule is refused for that rule on both sides")
        rng, seen = random.Random(56), {}
        for _ in range(FUZZ):
            c = rng.choice(good)
            request, result = c["input"], shaken(rng, c["expected"])
            if rng.random() < 0.35:
                request, result = shaken(rng, c["input"]), c["expected"]
            both = sarfar_verdict(folder, request, result), python_verdict(request, result)
            kind = "refused while reading" if both[0].startswith("other") else both[0]
            seen[kind] = seen.get(kind, 0) + 1
            if both[0] != both[1] and not all(b.startswith("other") for b in both):
                faults += 1
                print("RANDOM VALUE DIFFERS", c["why"][:60], both)
        print(f"{FUZZ} random changes, the same verdict on both sides:", dict(sorted(seen.items())))
    number = lambda s: Decimal(s) if isinstance(s, str) and re.fullmatch(r"-?\d+(\.\d+)?", s) else s
    flat = lambda v: [flat(x) for x in v] if isinstance(v, (list, tuple)) else number(v)
    for why, by_hand in GEN.HAND.items():
        found = [c for c in CASES["public"] + CASES["hidden"] if c["why"].startswith(why)]
        assert len(found) == 1, why
        if flat(GEN.hand_view(found[0]["expected"])) != flat(by_hand):
            faults += 1
            print("NOT WHAT THE HAND SAYS", why, GEN.hand_view(found[0]["expected"]))
    print(f"{len(GEN.HAND)} results worked out by hand agree")
    source = (HERE / "ref.py").read_text()
    for name, edits in MUTANTS.items():
        changed = source
        for old, new in edits:
            assert changed.count(old) == 1, (name, old, changed.count(old))
            changed = changed.replace(old, new)
        code = module(changed, "mutant")
        public, hidden = ([outcome(code, c) for c in CASES[k]] for k in ("public", "hidden"))
        counts = {k: hidden.count(k) for k in dict.fromkeys(hidden) if k != "right"}
        if not counts:
            faults += 1
        print(f"  {'' if counts else 'NOT CAUGHT BY ANY TEST: '}{name}: {counts}; public examples: {'all right' if set(public) == {'right'} else public}")
    print("FAULTS:" if faults else "no faults", faults or "")
    sys.exit(bool(faults))


if __name__ == "__main__":
    main()
