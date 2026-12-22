import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation, localcontext

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage, square metres) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class CostCentre:
    code: str
    headcount: int
    square_metres: Decimal
    pcs: int                      # number of PCs


@dataclass
class Sender:
    cost_centre: str              # a service cost centre
    key: str                      # "headcount", "square_metres" or "pcs"


@dataclass
class CostPosting:
    cost_centre: str
    posting_date: date
    amount: Decimal               # EUR; negative for credits and corrections


@dataclass
class AllocationRunRequest:       # the document that comes in; `senders` are the steps, in order
    run_id: str
    period_from: date
    period_to: date
    cost_centres: list[CostCentre]
    senders: list[Sender]
    postings: list[CostPosting]


@dataclass
class AllocationLine:
    sender: str
    receiver: str
    amount: Decimal               # EUR


@dataclass
class CostCentreResult:
    cost_centre: str
    own_costs: Decimal            # EUR
    received: Decimal             # EUR
    passed_on: Decimal            # EUR
    final_cost: Decimal           # EUR


@dataclass
class AllocationRun:              # the document to return
    run_id: str
    allocations: list[AllocationLine]        # step by step; within a step in the order of the cost centre list
    cost_centres: list[CostCentreResult]     # every cost centre, in the order of the list


CENT = Decimal("0.01")
KEYS = ("headcount", "square_metres", "pcs")


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(f"{name} must be a non-empty string")
    return v


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int) or v < 0:
        raise ValueError(f"{name} must be a non-negative integer")
    return v


def _dec(v, name):
    if not isinstance(v, str):
        raise ValueError(f"{name} must be a decimal string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{name} is not a number")
    if not d.is_finite():
        raise ValueError(f"{name} is not finite")
    return d


def _date(v, name):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(f"{name} must be YYYY-MM-DD")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{name} is not a valid date")


def _money(v, name):
    if not isinstance(v, dict):
        raise ValueError(f"{name} must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{name} must be EUR")
    d = _dec(v.get("amount"), name)
    if d != d.quantize(CENT):
        raise ValueError(f"{name} has more than two decimals")
    return d


def _money_out(d: Decimal):
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP)), "currency": "EUR"}


def _no_dups(pairs):
    keys = [k for k, _ in pairs]
    if len(keys) != len(set(keys)):
        raise ValueError("duplicate key")
    return dict(pairs)


def _parse(text: str) -> AllocationRunRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (ValueError, TypeError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    for k in ("cost_centres", "senders", "postings"):
        if not isinstance(doc.get(k), list):
            raise ValueError(f"{k} must be a list")
    ccs = []
    for c in doc["cost_centres"]:
        if not isinstance(c, dict):
            raise ValueError("cost centre must be an object")
        sq = _dec(c.get("square_metres"), "square_metres")
        if sq < 0:
            raise ValueError("square_metres negative")
        ccs.append(CostCentre(_str(c.get("code"), "code"), _int(c.get("headcount"), "headcount"),
                              sq, _int(c.get("pcs"), "pcs")))
    senders = []
    for s in doc["senders"]:
        if not isinstance(s, dict):
            raise ValueError("sender must be an object")
        key = s.get("key")
        if key not in KEYS:
            raise ValueError("invalid key")
        senders.append(Sender(_str(s.get("cost_centre"), "cost_centre"), key))
    postings = []
    for p in doc["postings"]:
        if not isinstance(p, dict):
            raise ValueError("posting must be an object")
        postings.append(CostPosting(_str(p.get("cost_centre"), "cost_centre"),
                                    _date(p.get("posting_date"), "posting_date"),
                                    _money(p.get("amount"), "amount")))
    return AllocationRunRequest(_str(doc.get("run_id"), "run_id"),
                                _date(doc.get("period_from"), "period_from"),
                                _date(doc.get("period_to"), "period_to"),
                                ccs, senders, postings)


def allocate_costs(text: str) -> str:
    req = _parse(text)
    if req.period_from > req.period_to:
        raise ValueError("period reversed")
    codes = [c.code for c in req.cost_centres]
    if len(set(codes)) != len(codes):
        raise ValueError("duplicate cost centre")
    idx = {c: i for i, c in enumerate(codes)}
    n = len(codes)

    own = [Decimal("0.00")] * n
    for p in req.postings:
        if p.cost_centre not in idx:
            raise ValueError("posting names unknown cost centre")
        if req.period_from <= p.posting_date <= req.period_to:
            own[idx[p.cost_centre]] += p.amount

    seen = set()
    for s in req.senders:
        if s.cost_centre not in idx:
            raise ValueError("step names unknown cost centre")
        if s.cost_centre in seen:
            raise ValueError("cost centre appears in two steps")
        seen.add(s.cost_centre)

    received = [Decimal("0.00")] * n
    passed = [Decimal("0.00")] * n
    done = set()
    lines = []

    with localcontext() as ctx:
        ctx.prec = 60
        for s in req.senders:
            si = idx[s.cost_centre]
            amount = own[si] + received[si]
            figs = []
            for i, c in enumerate(req.cost_centres):
                if i == si or i in done:
                    continue
                f = Decimal(getattr(c, s.key))
                if f > 0:
                    figs.append((i, f))
            total = sum((f for _, f in figs), Decimal(0))
            if not figs or total <= 0:
                raise ValueError("nobody to pass costs on to")
            shares = {}
            for i, f in figs:
                shares[i] = (amount * f / total).quantize(CENT, rounding=ROUND_HALF_UP)
            maxf = max(f for _, f in figs)
            target = next(i for i, f in figs if f == maxf)
            diff = amount - sum(shares.values(), Decimal(0))
            shares[target] += diff
            for i, _ in figs:
                lines.append(AllocationLine(s.cost_centre, codes[i], shares[i]))
                received[i] += shares[i]
            passed[si] = amount
            done.add(si)

        results = []
        for i, c in enumerate(req.cost_centres):
            final = own[i] + received[i] - passed[i]
            results.append(CostCentreResult(c.code, own[i], received[i], passed[i], final))

    out = {
        "run_id": req.run_id,
        "allocations": [{"sender": l.sender, "receiver": l.receiver, "amount": _money_out(l.amount)}
                        for l in lines],
        "cost_centres": [{
            "cost_centre": r.cost_centre,
            "own_costs": _money_out(r.own_costs),
            "received": _money_out(r.received),
            "passed_on": _money_out(r.passed_on),
            "final_cost": _money_out(r.final_cost),
        } for r in results],
    }
    return json.dumps(out)
