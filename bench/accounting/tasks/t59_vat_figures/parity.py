"""Shows that the two sides of t59_vat_figures check the same rules, and that the hidden tests see every tempting reading.

  SARFAR_BIN=... python3 -I tasks/t59_vat_figures/parity.py"""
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
BASE = "six months to the day"     # S-1 over 5,000.00 at 7%; S-0500 relieved, S-0501 waiting; base 4,900 and tax 343.00
FUZZ = 400
DECIMALS = {"rate"}


def ask(**fields):
    return lambda request, result: request.update(fields)


def say(**by):
    return lambda request, result: [add(result, k, v) for k, v in by.items()]


def lists(**fields):
    return lambda request, result: result.update(fields)


def document(**fields):
    return lambda request, result: request["documents"][0].update(fields)


def debt(i, **fields):
    return lambda request, result: request["bad_debts"][i].update(fields)


def rate_line(i, **by):
    return lambda request, result: [add(result["rates"][i], k, v) for k, v in by.items()]


def document_twice(request, result):
    request["documents"].append(request["documents"][0])


def debt_twice(request, result):
    request["bad_debts"][1]["invoice"] = "S-0500"


def swap_rates(request, result):
    result["rates"].reverse()


def drop_rate(request, result):
    del result["rates"][0]


correction = lambda day, a: {"period_end": day, "amount": eur(a)}
BREAK = {
 "C1": [document(net=eur("-0.01")), document(vat=eur("-0.01"))],
 "C2": [debt(0, unpaid=eur("0.00")), debt(1, unpaid=eur("-5.00"))],
 "C3": debt(0, written_off="2025-09-29"),
 "C4": ask(period_end="2025-12-31"),
 "C5": [ask(rates=[]), ask(rates=["19", "7", "100.5"]), ask(rates=["19", "7", "-1"])],
 "C6": ask(rates=["19", "7", "19.0"]),
 "C7": document_twice,
 "C8": debt_twice,
 "C9": [document(rate="16"), debt(1, rate="5"), ask(rates=["19"])],
 "C10": [ask(corrections=[correction("2026-01-01", "1.00")]), ask(corrections=[correction("2025-12-31", "1.00"), correction("2026-03-31", "1.00")])],
 "C11": ask(correction_limit=eur("-0.01")),
 "C12": [swap_rates, drop_rate],
 "C13": [rate_line(1, base="0.01"), rate_line(0, base="-0.50")],
 "C14": [rate_line(0, tax="0.01"), rate_line(1, tax="-343.01"), rate_line(1, base="-9800.00")],
 "C15": [say(output_tax="0.01"), rate_line(1, tax="0.01")],
 "C16": [say(corrections="0.01"), ask(corrections=[correction("2025-12-31", "1.00")])],
 "C17": [say(payable="0.01"), say(input_tax="0.01")],
 "C18": [lists(reported=[]), lists(left_out=["S-1"]), lists(reported=["S-1", "S-1"]), lists(reported=["S-2"])],
 "C19": [lists(debts_waiting=[]), lists(debts_relieved=["S-0501", "S-0500"], debts_waiting=[])],
}

MUTANTS = {
 "our invoices go by the day on them": [("        return d.supplied\n", "        return d.dated\n")],
 "suppliers' invoices go by the supply": [("return max(d.supplied, d.dated)", "return d.supplied")],
 "suppliers' invoices go by the receipt": [("return max(d.supplied, d.dated)", "return d.dated")],
 "credit notes go by the supply": [("        return max(d.supplied, d.dated)\n    return d.dated", "        return max(d.supplied, d.dated)\n    return d.supplied")],
 "documents of earlier periods are caught up": [("if not request.period_start <= deciding_day(d) <= request.period_end:", "if not deciding_day(d) <= request.period_end:")],
 "each document is cut to whole euros": [
     ("base[d.rate] += d.net", "base[d.rate] += d.net // 1"), ("base[d.rate] -= d.net", "base[d.rate] -= d.net // 1")],
 "a negative base is rounded down": [("quantize(Decimal(1), rounding=ROUND_DOWN)", "quantize(Decimal(1), rounding='ROUND_FLOOR')")],
 "the tax on sales is the printed VAT": [("cents(whole_base * rate / 100) + ZERO", "sum(((d.vat if d.kind is DocumentKind.SALES_INVOICE else -d.vat) for d in request.documents if d.number in reported and d.rate == rate and d.kind.value.startswith('Sales')), ZERO)")],
 "the input tax is worked out from the net": [("input_tax += d.vat", "input_tax += cents(d.net * d.rate / 100)")],
 "the bad debt is relieved with its VAT": [("cents(b.unpaid * 100 / (100 + b.rate))", "b.unpaid")],
 "the bad debts are rounded together": [
     ("cents(b.unpaid * 100 / (100 + b.rate))", "b.unpaid * 100 / (100 + b.rate)"),
     ("base[rate].quantize(Decimal(1)", "cents(base[rate]).quantize(Decimal(1)")],
 "six months count from the write-off": [("six_months_after(b.due)", "six_months_after(b.written_off)")],
 "any write-off before the end is relieved": [(" and six_months_after(b.due) <= request.period_end", "")],
 "only write-offs of this period are relieved": [("if b.written_off <= request.period_end", "if request.period_start <= b.written_off <= request.period_end")],
 "six months are 183 days": [("six_months_after(b.due) <= request.period_end", "(request.period_end - b.due).days >= 183")],
 "the limit is for each correction": [("if abs(corrections) > request.correction_limit:", "if any(abs(c.amount) > request.correction_limit for c in request.corrections):")],
 "the limit is for owed corrections alone": [("if abs(corrections) >", "if corrections >")],
 "corrections are taken off": [("output_tax - input_tax + corrections,", "output_tax - input_tax - corrections,")],
 "the tax is rounded half to even": [("cents(whole_base * rate / 100)", "(whole_base * rate / 100).quantize(CENT)")],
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
