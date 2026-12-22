import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, InvalidOperation, localcontext

CENT = Decimal("0.01")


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


def _dec(v, what: str) -> Decimal:
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a string")
    try:
        d = Decimal(v.strip())
    except (InvalidOperation, ValueError):
        raise ValueError(f"{what} is not a number")
    if not d.is_finite():
        raise ValueError(f"{what} is not finite")
    return d


def _int(v, what: str) -> int:
    if isinstance(v, bool) or not isinstance(v, int):
        raise ValueError(f"{what} must be a whole number")
    if v < 0:
        raise ValueError(f"{what} must not be negative")
    return v


def _str(v, what: str) -> str:
    if not isinstance(v, str) or not v:
        raise ValueError(f"{what} must be a non-empty string")
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a string")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{what} is not a date")


def _money(v, what: str) -> Decimal:
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{what} must be EUR")
    d = _dec(v.get("amount"), what)
    if d.as_tuple().exponent < -2:
        raise ValueError(f"{what} has more than 2 decimal places")
    return d


def _out(d: Decimal) -> dict:
    q = d.quantize(CENT, rounding=ROUND_HALF_UP)
    if q == 0:
        q = Decimal("0.00")
    return {"amount": str(q), "currency": "EUR"}


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _parse(text: str) -> AllocationRunRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except (json.JSONDecodeError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")
    run_id = _str(doc.get("run_id"), "run_id")
    pf = _date(doc.get("period_from"), "period_from")
    pt = _date(doc.get("period_to"), "period_to")
    if pf > pt:
        raise ValueError("period reversed")
    for name in ("cost_centres", "senders", "postings"):
        if not isinstance(doc.get(name), list):
            raise ValueError(f"{name} must be a list")
    ccs = []
    for c in doc["cost_centres"]:
        if not isinstance(c, dict):
            raise ValueError("cost centre must be an object")
        sm = _dec(c.get("square_metres"), "square_metres")
        if sm < 0:
            raise ValueError("square_metres negative")
        ccs.append(CostCentre(_str(c.get("code"), "code"),
                              _int(c.get("headcount"), "headcount"),
                              sm,
                              _int(c.get("pcs"), "pcs")))
    senders = []
    for s in doc["senders"]:
        if not isinstance(s, dict):
            raise ValueError("sender must be an object")
        key = s.get("key")
        if key not in ("headcount", "square_metres", "pcs"):
            raise ValueError("invalid key")
        senders.append(Sender(_str(s.get("cost_centre"), "cost_centre"), key))
    postings = []
    for p in doc["postings"]:
        if not isinstance(p, dict):
            raise ValueError("posting must be an object")
        postings.append(CostPosting(_str(p.get("cost_centre"), "cost_centre"),
                                    _date(p.get("posting_date"), "posting_date"),
                                    _money(p.get("amount"), "amount")))
    return AllocationRunRequest(run_id, pf, pt, ccs, senders, postings)


def allocate_costs(text: str) -> str:
    req = _parse(text)
    codes = [c.code for c in req.cost_centres]
    if len(set(codes)) != len(codes):
        raise ValueError("duplicate cost centre")
    idx = {c: i for i, c in enumerate(codes)}

    own = {c: Decimal("0.00") for c in codes}
    for p in req.postings:
        if p.cost_centre not in idx:
            raise ValueError("unknown cost centre in posting")
        if req.period_from <= p.posting_date <= req.period_to:
            own[p.cost_centre] += p.amount

    seen = set()
    for s in req.senders:
        if s.cost_centre not in idx:
            raise ValueError("unknown cost centre in step")
        if s.cost_centre in seen:
            raise ValueError("cost centre in more than one step")
        seen.add(s.cost_centre)

    received = {c: Decimal("0.00") for c in codes}
    passed = {c: Decimal("0.00") for c in codes}
    done: set[str] = set()
    lines: list[AllocationLine] = []

    for s in req.senders:
        amount = own[s.cost_centre] + received[s.cost_centre]
        recv = []
        for cc in req.cost_centres:
            if cc.code == s.cost_centre or cc.code in done:
                continue
            fig = Decimal(getattr(cc, s.key))
            if fig > 0:
                recv.append((cc.code, fig))
        total = sum((f for _, f in recv), Decimal(0))
        if not recv or total <= 0:
            raise ValueError("nobody to pass costs on to")
        with localcontext() as ctx:
            ctx.prec = 60
            shares = [(amount * f / total).quantize(CENT, rounding=ROUND_HALF_UP)
                      for _, f in recv]
        diff = amount - sum(shares, Decimal(0))
        if diff != 0:
            best = 0
            for i, (_, f) in enumerate(recv):
                if f > recv[best][1]:
                    best = i
            shares[best] += diff
        for (code, _), sh in zip(recv, shares):
            lines.append(AllocationLine(s.cost_centre, code, sh))
            received[code] += sh
        passed[s.cost_centre] = amount
        done.add(s.cost_centre)

    results = []
    for c in codes:
        results.append(CostCentreResult(c, own[c], received[c], passed[c],
                                        own[c] + received[c] - passed[c]))
    run = AllocationRun(req.run_id, lines, results)

    return json.dumps({
        "run_id": run.run_id,
        "allocations": [{"sender": l.sender, "receiver": l.receiver,
                         "amount": _out(l.amount)} for l in run.allocations],
        "cost_centres": [{"cost_centre": r.cost_centre,
                          "own_costs": _out(r.own_costs),
                          "received": _out(r.received),
                          "passed_on": _out(r.passed_on),
                          "final_cost": _out(r.final_cost)} for r in run.cost_centres],
    })
