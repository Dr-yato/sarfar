import json
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation
from fractions import Fraction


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
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a string")
    return v


def _date(v, what: str) -> date:
    if not isinstance(v, str):
        raise ValueError(f"{what} must be a string")
    if len(v) != 10:
        raise ValueError(f"{what} is not a valid date")
    try:
        return date.fromisoformat(v)
    except ValueError:
        raise ValueError(f"{what} is not a valid date")


def _cents(v, what: str) -> int:
    if not isinstance(v, dict):
        raise ValueError(f"{what} must be an amount object")
    if v.get("currency") != "EUR":
        raise ValueError(f"{what} must be in EUR")
    d = _dec(v.get("amount"), what)
    c = d * 100
    if c != c.to_integral_value():
        raise ValueError(f"{what} has more than two decimals")
    return int(c)


def _money(cents: int) -> dict:
    return {"amount": str(Decimal(cents).scaleb(-2).quantize(Decimal("0.01"))), "currency": "EUR"}


def _list(v, what: str) -> list:
    if not isinstance(v, list):
        raise ValueError(f"{what} must be a list")
    return v


def allocate_costs(text: str) -> str:
    try:
        doc = json.loads(text, parse_float=Decimal)
    except (ValueError, TypeError):
        raise ValueError("invalid JSON")
    if not isinstance(doc, dict):
        raise ValueError("document must be an object")

    run_id = _str(doc.get("run_id"), "run_id")
    p_from = _date(doc.get("period_from"), "period_from")
    p_to = _date(doc.get("period_to"), "period_to")
    if p_from > p_to:
        raise ValueError("period_from after period_to")

    centres: list[CostCentre] = []
    index: dict[str, int] = {}
    for c in _list(doc.get("cost_centres"), "cost_centres"):
        if not isinstance(c, dict):
            raise ValueError("cost centre must be an object")
        code = _str(c.get("code"), "code")
        if code in index:
            raise ValueError("duplicate cost centre")
        sm = _dec(c.get("square_metres"), "square_metres")
        if sm < 0:
            raise ValueError("square_metres negative")
        index[code] = len(centres)
        centres.append(CostCentre(code, _int(c.get("headcount"), "headcount"), sm,
                                  _int(c.get("pcs"), "pcs")))

    senders: list[Sender] = []
    seen = set()
    for s in _list(doc.get("senders"), "senders"):
        if not isinstance(s, dict):
            raise ValueError("sender must be an object")
        code = _str(s.get("cost_centre"), "sender cost_centre")
        key = _str(s.get("key"), "key")
        if code not in index:
            raise ValueError("unknown cost centre in step")
        if key not in ("headcount", "square_metres", "pcs"):
            raise ValueError("unknown key")
        if code in seen:
            raise ValueError("cost centre appears in two steps")
        seen.add(code)
        senders.append(Sender(code, key))

    n = len(centres)
    own = [0] * n
    for p in _list(doc.get("postings"), "postings"):
        if not isinstance(p, dict):
            raise ValueError("posting must be an object")
        code = _str(p.get("cost_centre"), "posting cost_centre")
        if code not in index:
            raise ValueError("unknown cost centre in posting")
        d = _date(p.get("posting_date"), "posting_date")
        amt = _cents(p.get("amount"), "posting amount")
        if p_from <= d <= p_to:
            own[index[code]] += amt

    received = [0] * n
    passed = [0] * n
    done = [False] * n
    lines = []

    for s in senders:
        si = index[s.cost_centre]
        total_amt = own[si] + received[si]
        recv = [i for i in range(n)
                if i != si and not done[i] and Fraction(getattr(centres[i], s.key)) > 0]
        if not recv:
            raise ValueError("nobody to allocate to")
        figs = {i: Fraction(getattr(centres[i], s.key)) for i in recv}
        tot_fig = sum(figs.values(), Fraction(0))
        shares = {}
        for i in recv:
            x = Fraction(total_amt) * figs[i] / tot_fig
            ax = abs(x)
            r = int((ax + Fraction(1, 2)).__floor__())
            shares[i] = r if x >= 0 else -r
        diff = total_amt - sum(shares.values())
        if diff:
            best = recv[0]
            for i in recv:
                if figs[i] > figs[best]:
                    best = i
            shares[best] += diff
        for i in recv:
            lines.append(AllocationLine(s.cost_centre, centres[i].code,
                                        Decimal(shares[i]).scaleb(-2)))
            received[i] += shares[i]
        passed[si] = total_amt
        done[si] = True

    out = {
        "run_id": run_id,
        "allocations": [
            {"sender": l.sender, "receiver": l.receiver,
             "amount": _money(int(l.amount * 100))} for l in lines
        ],
        "cost_centres": [
            {
                "cost_centre": centres[i].code,
                "own_costs": _money(own[i]),
                "received": _money(received[i]),
                "passed_on": _money(passed[i]),
                "final_cost": _money(own[i] + received[i] - passed[i]),
            }
            for i in range(n)
        ],
    }
    return json.dumps(out)
