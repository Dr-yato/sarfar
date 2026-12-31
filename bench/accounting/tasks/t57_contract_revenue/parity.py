"""Shows that the two sides of t57_contract_revenue check the same rules, and that the hidden tests see every tempting reading.

  SARFAR_BIN=... python3 -I tasks/t57_contract_revenue/parity.py"""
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
BASE = "the same contract cancelled"     # 2026-04-01 to 05-31, a change on 04-16 to 06-14, last day of service 05-20
FUZZ = 400
DECIMALS = {"refund_pct"}


def line(i, **by):
    def change(request, result):
        for key, amount in by.items():
            add(result["months"][i], key, amount)
    return change


def ask(**fields):
    return lambda request, result: request.update(fields)


def say(**by):
    return lambda request, result: [add(result, k, v) for k, v in by.items()]


def drop_all(request, result):
    result["months"] = []


def month_end(i, day):
    def change(request, result):
        result["months"][i]["month_end"] = day
    return change


CHANGE = {"effective": "2026-04-16", "added": eur("90.00"), "new_end": "2026-06-14"}
BREAK = {
 "C1": ask(changes=[{**CHANGE, "new_end": "2026-04-15"}]),
 "C2": [ask(cancellation={"last_day": "2026-05-20", "refund_pct": p}) for p in ("-0.1", "100.1")],
 "C3": ask(end="2026-03-31"),
 "C4": [ask(price=eur("0.00")), ask(price=eur("-610.00"))],
 "C5": [ask(changes=[{**CHANGE, "effective": "2026-04-01"}]), ask(changes=[CHANGE, CHANGE])],
 "C6": [ask(end="2026-04-15"), ask(changes=[CHANGE, {**CHANGE, "effective": "2026-06-15", "new_end": "2026-07-01"}])],
 "C7": [ask(cancellation={"last_day": d, "refund_pct": "40"}) for d in ("2026-04-15", "2026-06-15")],
 "C8": drop_all,
 "C9": [month_end(0, "2026-04-29"), month_end(1, "2026-06-30")],
 "C10": [line(0, revenue="-287.51"), line(0, cancellation_fee="-0.01"), line(0, deferred="-412.51")],
 "C11": say(refund="-91.68"),
 "C12": [say(total_revenue="0.01"), line(1, revenue="0.01")],
 "C13": [say(total_fees="0.01"), line(0, cancellation_fee="0.01")],
 "C14": ask(cancellation=None),
 "C15": [say(refund="0.01"), ask(price=eur("610.01"))],
 "C16": line(1, deferred="0.01"),
}

MUTANTS = {
 "a change restates the revenue from the first day (catch-up)": [
     ("        stretches.append((c.effective, c.new_end, rest))\n        earned_before.append(earned_before[-1] + done)\n",
      "        stretches.append((request.start, c.new_end, stretches[-1][2] + c.added))\n        earned_before.append(ZERO)\n"),
     ("max(i for i, s in enumerate(stretches) if s[0] <= upto)", "max([0] + [i + 1 for i, c in enumerate(request.changes) if c.effective <= upto])")],
 "each month is rounded for itself, the last takes the rest": [
     ("    stop = request", "    stop = request"),
     ("now = earned(min(month_end, stop))", "now = earned(min(month_end, stop))\n        k = max(i for i, s in enumerate(stretches) if s[0] <= min(month_end, stop))\n        f, l, a = stretches[k]\n        if f <= month_end.replace(day=1) and min(month_end, stop) < l:\n            now = before + cents(a * min(month_end, stop).day / ((l - f).days + 1))")],
 "days are counted without the last day": [("days = (min(upto, last) - first).days + 1", "days = (min(upto, last) - first).days"), ("/ ((last - first).days + 1)", "/ max((last - first).days, 1)")],
 "the first day of a change still has the old terms": [
     ("c.effective - timedelta(days=1))", "c.effective)"),
     ("stretches.append((c.effective,", "stretches.append((min(c.effective + timedelta(days=1), c.new_end),")],
 "the last day of service is not earned": [("now = earned(min(month_end, stop))", "now = earned(min(month_end, stop) if not request.cancellation or month_end < stop else max(stop - timedelta(days=1), request.start))")],
 "the refund is a share of the price": [("cents(rest * request", "cents((request.price + sum((c.added for c in request.changes), ZERO)) * request")],
 "all changes count as billed from the start": [("for c in request.changes if c.effective <= month_end)", "for c in request.changes)")],
 "a reduction is compared with the price": [
     ("if rest < 0:", "if stretches[-1][2] + c.added < 0:")],
 "a reduction of exactly the rest is refused": [("if rest < 0:", "if rest <= 0:")],
 "months without revenue are left out": [("    refund = ZERO\n", "    months = [m for m in months if m.revenue > 0] or months\n    refund = ZERO\n")],
 "the refund is rounded half to even": [("refund = cents(rest * request.cancellation.refund_pct / 100)", "refund = (rest * request.cancellation.refund_pct / 100).quantize(CENT)")],
 "the schedule runs to the agreed end after a cancellation": [("        if month_end >= stop:", "        if month_end >= stretches[-1][1]:")],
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
