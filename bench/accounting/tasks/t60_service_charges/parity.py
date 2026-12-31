"""Shows that the two sides of t60_service_charges check the same rules, and that the hidden tests see every tempting reading.

  SARFAR_BIN=... python3 -I tasks/t60_service_charges/parity.py"""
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
BASE = "a cap for half a year"     # 2026; flats A and B; T-1 pays 1,000.00; T-2 from July, 504.11 less 136.11 = 368.00; owner 632.00
FUZZ = 400
DECIMALS = {"area"}


def ask(**fields):
    return lambda request, result: request.update(fields)


def say(**by):
    return lambda request, result: [add(result, k, v) for k, v in by.items()]


def of(what, i, **fields):
    return lambda request, result: request[what][i].update(fields)


def also(what, **fields):
    """The first record once more, with other fields."""
    return lambda request, result: request[what].append({**request[what][0], **fields})


def statement(i, **by):
    return lambda request, result: [add(result["statements"][i], k, v) for k, v in by.items()]


def put(i, **fields):
    return lambda request, result: result["statements"][i].update(fields)


def share(i, amount, **by):
    def change(request, result):
        result["statements"][i]["shares"][0] = eur(amount)
        statement(i, **by)(request, result)
    return change


def drop_statement(request, result):
    del result["statements"][1]


def swap_statements(request, result):
    result["statements"].reverse()


BREAK = {
 "C1": of("costs", 0, amount=eur("-0.01")),
 "C2": [of("flats", 0, area="0"), of("flats", 0, area="-1")],
 "C3": of("tenancies", 1, moved_out="2026-06-30"),
 "C4": of("tenancies", 0, persons=0),
 "C5": of("tenancies", 0, advances=eur("-0.01")),
 "C6": of("caps", 0, yearly=eur("-0.01")),
 "C7": [ask(year=1999), ask(year=2101)],
 "C8": [ask(flats=[]), ask(costs=[]), ask(tenancies=[])],
 "C9": also("flats"),
 "C10": also("tenancies"),
 "C11": also("caps"),
 "C12": of("tenancies", 0, flat="C"),
 "C13": of("caps", 0, tenancy="T-3"),
 "C14": [of("tenancies", 0, moved_in="2027-01-01"), of("tenancies", 0, moved_out="2025-12-31")],
 "C15": [of("tenancies", 1, flat="A"), also("tenancies", number="T-3", moved_in="2026-12-31")],
 "C16": [drop_statement, swap_statements],
 "C17": statement(0, advances="0.01"),
 "C18": [put(0, days=0), put(0, days=366)],
 "C19": [put(0, shares=[]), put(0, shares=[eur("500.00"), eur("500.00")])],
 "C20": [share(0, "-0.01"), statement(1, over_cap="-136.12")],
 "C21": [of("caps", 0, yearly=eur("367.99")), statement(0, over_cap="0.01"), statement(1, over_cap="368.01")],
 "C22": [statement(0, charged="0.01"), share(1, "504.12")],
 "C23": statement(1, balance="0.01"),
 "C24": [say(total_costs="0.01"), of("costs", 0, amount=eur("2000.01"))],
 "C25": say(owner_share="0.01"),
}

MUTANTS = {
 "empty flats are shared among the tenants": [("all_area = sum(area.values()) * year_days", "all_area = sum(area[t.flat] * days[t.number] for t in request.tenancies)")],
 "the area of let flats alone, for the whole year": [("all_area = sum(area.values()) * year_days", "all_area = sum(area[f] for f in {t.flat for t in request.tenancies}) * year_days")],
 "water by persons without the days": [("part, all_parts = t.persons * days[t.number], all_persons", "part, all_parts = t.persons, sum(x.persons for x in request.tenancies)")],
 "water of the empty days is the owner's": [("part, all_parts = t.persons * days[t.number], all_persons", "part, all_parts = t.persons * days[t.number], sum(x.persons for x in request.tenancies) * year_days")],
 "the day of moving out does not count": [("- max(t.moved_in, first)).days + 1", "- max(t.moved_in, first)).days + (1 if t.moved_out > last else 0)")],
 "every year has 365 days": [("year_days = days_of_year(request.year)", "year_days = 365")],
 "a part of the year has the full cap": [("cap = cents(caps[t.number] * days[t.number] / year_days)", "cap = caps[t.number]")],
 "the cap is reduced by months": [("cap = cents(caps[t.number] * days[t.number] / year_days)", "cap = cents(caps[t.number] * (min(t.moved_out, last).month - max(t.moved_in, first).month + 1) / 12)")],
 "the cap is for all costs": [("zip(shares, request.costs) if c.capped)", "zip(shares, request.costs))")],
 "the cap is for each capped cost": [("over_cap = max(capped - cap, ZERO)", "over_cap = sum((max(s - cap, ZERO) for s, c in zip(shares, request.costs) if c.capped), ZERO)")],
 "what a cap takes off goes to the tenants without one": [
     ("    total = sum((c.amount for c in request.costs), ZERO)\n",
      "    total = sum((c.amount for c in request.costs), ZERO)\n    others = [s for s in statements if s.tenancy not in caps]\n    for s in others:\n        more = cents(sum(x.over_cap for x in statements) / len(others))\n        s.shares[0] += more\n        s.charged += more\n        s.balance += more\n")],
 "the last tenant takes the cents": [
     ("    total = sum((c.amount for c in request.costs), ZERO)\n",
      "    total = sum((c.amount for c in request.costs), ZERO)\n    gap = total - sum(s.charged for s in statements)\n    if 0 < abs(gap) < Decimal('0.05'):\n        s = statements[-1]\n        s.shares[0] += gap\n        s.charged += gap\n        s.balance += gap\n")],
 "the owner's share is never below zero": [("total - sum((s.charged for s in statements), ZERO))", "max(total - sum((s.charged for s in statements), ZERO), ZERO))")],
 "shares are rounded half to even": [("shares.append(cents(c.amount * part / all_parts))", "shares.append((c.amount * part / all_parts).quantize(CENT))")],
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
