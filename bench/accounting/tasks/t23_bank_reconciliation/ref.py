from dataclasses import dataclass
from decimal import Decimal

TOLERANCE = Decimal("15.00")


@dataclass
class StatementLine:
    id: int
    received: Decimal
    reference: str


@dataclass
class OpenInvoice:
    number: str
    open_amount: Decimal


@dataclass
class LineMatch:
    id: int
    invoices: list[str]
    charges: Decimal


@dataclass
class Reconciliation:
    lines: list[LineMatch]
    still_open: list[str]
    charges: Decimal


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    open_ = {i.number.upper(): i for i in invoices}
    result = {l.id: LineMatch(l.id, [], Decimal("0.00")) for l in payments}
    by_amount = []
    for l in payments:
        named = [w.upper() for w in l.reference.split() if w.upper().startswith("INV-")]
        if not named:
            by_amount.append(l)
            continue
        if not all(n in open_ for n in named):
            continue
        targets = [i for i in invoices if i.number.upper() in named]
        short = sum((i.open_amount for i in targets), Decimal(0)) - l.received
        if Decimal(0) <= short <= TOLERANCE:
            result[l.id] = LineMatch(l.id, [i.number for i in targets], short)
            for i in targets:
                del open_[i.number.upper()]
    for l in by_amount:
        cands = [i for i in open_.values() if i.open_amount == l.received]
        if len(cands) == 1:
            result[l.id] = LineMatch(l.id, [cands[0].number], Decimal("0.00"))
            del open_[cands[0].number.upper()]
    out = [result[l.id] for l in payments]
    return Reconciliation(out, [i.number for i in invoices if i.number.upper() in open_],
                          sum((m.charges for m in out), Decimal("0.00")))
