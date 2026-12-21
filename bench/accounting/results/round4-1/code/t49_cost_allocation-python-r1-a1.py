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


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key " + str(k))
        d[k] = v
    return d


def _str(v, name):
    if not isinstance(v, str) or not v:
        raise ValueError(name + " must be a non-empty string")
    return v


def _int(v, name):
    if isinstance(v, bool) or not isinstance(v, int) or v < 0:
        raise ValueError(name + " must be a non-negative integer")
    return v


def _dec(v, name):
    if not isinstance(v, str):
        raise ValueError(name + " must be a decimal string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(name + " is not a number")
    if not d.is_finite():
        raise ValueError(name + " is not finite")
    return d


def _date(v, name):
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(name + " must be YYYY-MM-DD")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(name + " is not a valid date")


def _money(v, name):
    if not isinstance(v, dict):
        raise ValueError(name + " must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(name + " must be EUR")
    d = _dec(v.get("amount"), name)
    if d.as_tuple().exponent < -2:
        raise ValueError(name + " has more than 2 decimal places")
    return d


def _fmt(d: Decimal) -> dict:
    q = d.quantize(CENT) + 0
    if q == 0:
        q = Decimal("0.00")
    return {"amount": str(q), "currency": "EUR"}


def _parse(text: str) -> AllocationRunRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_no_dups)
    except (ValueError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    run_id = _str(doc.get("run_id"), "run_id")
    pf = _date(doc.get("period_from"), "period_from")
    pt = _date(doc.get("period_to"), "period_to")
    if pf > pt:
        raise ValueError("period reversed")
    ccs_raw = doc.get("cost_centres")
    sen_raw = doc.get("senders")
    post_raw = doc.get("postings")
    if not isinstance(ccs_raw, list) or not isinstance(sen_raw, list) or not isinstance(post_raw, list):
        raise ValueError("cost_centres, senders and postings must be lists")
    ccs = []
    for c in ccs_raw:
        if not isinstance(c, dict):
            raise ValueError("bad cost centre")
        sm = _dec(c.get("square_metres"), "square_metres")
        if sm < 0:
            raise ValueError("negative square metres")
        ccs.append(CostCentre(_str(c.get("code"), "code"), _int(c.get("headcount"), "headcount"),
                              sm, _int(c.get("pcs"), "pcs")))
    senders = []
    for s in sen_raw:
        if not isinstance(s, dict):
            raise ValueError("bad sender")
        key = s.get("key")
        if key not in KEYS:
            raise ValueError("bad key")
        senders.append(Sender(_str(s.get("cost_centre"), "cost_centre"), key))
    posts = []
    for p in post_raw:
        if not isinstance(p, dict):
            raise ValueError("bad posting")
        posts.append(CostPosting(_str(p.get("cost_centre"), "cost_centre"),
                                 _date(p.get("posting_date"), "posting_date"),
                                 _money(p.get("amount"), "amount")))
    return AllocationRunRequest(run_id, pf, pt, ccs, senders, posts)


def allocate_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `AllocationRunRequest`. Return one JSON document with the
    fields of `AllocationRun`. Raise ValueError to reject the run."""
    req = _parse(text)
    codes = [c.code for c in req.cost_centres]
    if len(set(codes)) != len(codes):
        raise ValueError("duplicate cost centre")
    idx = {c: i for i, c in enumerate(codes)}
    n = len(codes)

    own = [Decimal(0)] * n
    for p in req.postings:
        if p.cost_centre not in idx:
            raise ValueError("unknown cost centre in posting")
        if req.period_from <= p.posting_date <= req.period_to:
            own[idx[p.cost_centre]] += p.amount

    seen = set()
    for s in req.senders:
        if s.cost_centre not in idx:
            raise ValueError("unknown cost centre in step")
        if s.cost_centre in seen:
            raise ValueError("cost centre in more than one step")
        seen.add(s.cost_centre)

    received = [Decimal(0)] * n
    passed = [Decimal(0)] * n
    done = set()
    lines: list[AllocationLine] = []

    with localcontext() as ctx:
        ctx.prec = 60
        for s in req.senders:
            si = idx[s.cost_centre]
            amount = own[si] + received[si]
            done.add(si)
            figs = []
            for i in range(n):
                if i in done:
                    continue
                f = Decimal(getattr(req.cost_centres[i], s.key))
                if f > 0:
                    figs.append((i, f))
            total = sum((f for _, f in figs), Decimal(0))
            if not figs or total <= 0:
                raise ValueError("nobody to allocate to")
            shares = []
            for i, f in figs:
                shares.append((amount * f / total).quantize(CENT, rounding=ROUND_HALF_UP))
            diff = amount - sum(shares, Decimal(0))
            best = 0
            for k, (i, f) in enumerate(figs):
                if f > figs[best][1]:
                    best = k
            shares[best] += diff
            for (i, f), sh in zip(figs, shares):
                received[i] += sh
                lines.append(AllocationLine(s.cost_centre, codes[i], sh))
            passed[si] = amount

    results = []
    for i in range(n):
        results.append(CostCentreResult(codes[i], own[i], received[i], passed[i],
                                        own[i] + received[i] - passed[i]))

    out = {
        "run_id": req.run_id,
        "allocations": [{"sender": l.sender, "receiver": l.receiver, "amount": _fmt(l.amount)} for l in lines],
        "cost_centres": [
            {
                "cost_centre": r.cost_centre,
                "own_costs": _fmt(r.own_costs),
                "received": _fmt(r.received),
                "passed_on": _fmt(r.passed_on),
                "final_cost": _fmt(r.final_cost),
            }
            for r in results
        ],
    }
    return json.dumps(out)
