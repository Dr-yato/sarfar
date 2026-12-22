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


def _pairs(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key")
        d[k] = v
    return d


def _dec(v, what: str) -> Decimal:
    if isinstance(v, bool):
        raise ValueError(what)
    if isinstance(v, str):
        try:
            d = Decimal(v.strip())
        except (InvalidOperation, ValueError):
            raise ValueError(what)
    elif isinstance(v, int):
        d = Decimal(v)
    elif isinstance(v, Decimal):
        d = v
    else:
        raise ValueError(what)
    if not d.is_finite():
        raise ValueError(what)
    return d


def _int(v, what: str) -> int:
    if isinstance(v, bool) or not isinstance(v, int) or v < 0:
        raise ValueError(what)
    return v


def _str(v, what: str) -> str:
    if not isinstance(v, str) or not v:
        raise ValueError(what)
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str) or len(v) != 10:
        raise ValueError(what)
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(what)


def _money(v, what: str) -> Decimal:
    if not isinstance(v, dict) or v.get("currency") != "EUR":
        raise ValueError(what)
    d = _dec(v.get("amount"), what)
    if d != d.quantize(CENT):
        raise ValueError(what)
    return d


def _out(d: Decimal) -> dict:
    q = d.quantize(CENT)
    if q == 0:
        q = Decimal("0.00")
    return {"amount": str(q), "currency": "EUR"}


def _parse(text: str) -> AllocationRunRequest:
    try:
        doc = json.loads(text, parse_float=Decimal, object_pairs_hook=_pairs)
    except (ValueError, RecursionError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("not an object")
    run_id = _str(doc.get("run_id"), "run_id")
    pf = _date(doc.get("period_from"), "period_from")
    pt = _date(doc.get("period_to"), "period_to")
    if pf > pt:
        raise ValueError("period")
    ccs_raw = doc.get("cost_centres")
    snd_raw = doc.get("senders")
    pst_raw = doc.get("postings")
    if not isinstance(ccs_raw, list) or not isinstance(snd_raw, list) or not isinstance(pst_raw, list):
        raise ValueError("lists")
    ccs = []
    for c in ccs_raw:
        if not isinstance(c, dict):
            raise ValueError("cost centre")
        sm = _dec(c.get("square_metres"), "square_metres")
        if sm < 0:
            raise ValueError("square_metres")
        ccs.append(CostCentre(_str(c.get("code"), "code"), _int(c.get("headcount"), "headcount"),
                              sm, _int(c.get("pcs"), "pcs")))
    if len({c.code for c in ccs}) != len(ccs):
        raise ValueError("duplicate cost centre")
    snds = []
    for s in snd_raw:
        if not isinstance(s, dict):
            raise ValueError("sender")
        key = s.get("key")
        if key not in KEYS:
            raise ValueError("key")
        snds.append(Sender(_str(s.get("cost_centre"), "sender"), key))
    psts = []
    for p in pst_raw:
        if not isinstance(p, dict):
            raise ValueError("posting")
        psts.append(CostPosting(_str(p.get("cost_centre"), "posting cc"),
                                _date(p.get("posting_date"), "posting_date"),
                                _money(p.get("amount"), "amount")))
    return AllocationRunRequest(run_id, pf, pt, ccs, snds, psts)


def allocate_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `AllocationRunRequest`. Return one JSON document with the
    fields of `AllocationRun`. Raise ValueError to reject the run."""
    req = _parse(text)
    codes = [c.code for c in req.cost_centres]
    known = set(codes)
    for p in req.postings:
        if p.cost_centre not in known:
            raise ValueError("unknown cost centre in posting")
    seen = set()
    for s in req.senders:
        if s.cost_centre not in known or s.cost_centre in seen:
            raise ValueError("bad step")
        seen.add(s.cost_centre)

    own = {c: Decimal("0.00") for c in codes}
    for p in req.postings:
        if req.period_from <= p.posting_date <= req.period_to:
            own[p.cost_centre] += p.amount
    received = {c: Decimal("0.00") for c in codes}
    passed = {c: Decimal("0.00") for c in codes}
    by_code = {c.code: c for c in req.cost_centres}
    done: set[str] = set()
    lines: list[AllocationLine] = []

    with localcontext() as ctx:
        ctx.prec = 60
        for step in req.senders:
            s = step.cost_centre
            amount = own[s] + received[s]
            recv = []
            for code in codes:
                if code == s or code in done:
                    continue
                fig = Decimal(getattr(by_code[code], step.key))
                if fig > 0:
                    recv.append((code, fig))
            total = sum((f for _, f in recv), Decimal(0))
            if not recv or total <= 0:
                raise ValueError("nobody to pass costs on to")
            shares = [(amount * f / total).quantize(CENT, rounding=ROUND_HALF_UP) for _, f in recv]
            diff = amount - sum(shares, Decimal(0))
            best = 0
            for i, (_, f) in enumerate(recv):
                if f > recv[best][1]:
                    best = i
            shares[best] += diff
            for (code, _), sh in zip(recv, shares):
                lines.append(AllocationLine(s, code, sh))
                received[code] += sh
            passed[s] = amount
            done.add(s)

    results = []
    for c in codes:
        final = own[c] + received[c] - passed[c]
        results.append(CostCentreResult(c, own[c], received[c], passed[c], final))

    run = AllocationRun(req.run_id, lines, results)
    return json.dumps({
        "run_id": run.run_id,
        "allocations": [{"sender": l.sender, "receiver": l.receiver, "amount": _out(l.amount)}
                        for l in run.allocations],
        "cost_centres": [{
            "cost_centre": r.cost_centre,
            "own_costs": _out(r.own_costs),
            "received": _out(r.received),
            "passed_on": _out(r.passed_on),
            "final_cost": _out(r.final_cost),
        } for r in run.cost_centres],
    })
