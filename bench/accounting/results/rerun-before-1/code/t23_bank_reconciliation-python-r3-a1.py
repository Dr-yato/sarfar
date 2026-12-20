import re
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class StatementLine:
    id: int
    received: Decimal    # EUR, always positive
    reference: str       # the payer's text, words separated by single spaces; may be ""


@dataclass
class OpenInvoice:
    number: str          # e.g. "INV-1043"
    open_amount: Decimal # EUR, always positive


@dataclass
class LineMatch:
    id: int
    invoices: list[str]  # the invoices this line settles; empty when it stays unmatched
    charges: Decimal     # bank charges booked for this line (0 when none)


@dataclass
class Reconciliation:
    lines: list[LineMatch]   # one per statement line, in statement order
    still_open: list[str]    # invoices left open, in the order of the open-items list
    charges: Decimal         # total bank charges


_TOKEN = re.compile(r"(?<![A-Za-z0-9])INV-(\d+)(?!\d)", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def _tokens(reference: str) -> set[str]:
    return {"INV-" + m.group(1) for m in _TOKEN.finditer(reference or "")}


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    amounts = {inv.number.upper(): inv.open_amount for inv in invoices}
    canon = {inv.number.upper(): inv.number for inv in invoices}
    order = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    open_set = set(amounts)

    results: dict[int, tuple[list[str], Decimal]] = {}
    toks = [_tokens(p.reference) for p in payments]

    # Step 1: by reference
    for idx, p in enumerate(payments):
        t = toks[idx]
        if not t:
            continue
        results[idx] = ([], Decimal(0))
        if not all(x in open_set for x in t):
            continue
        total = sum((amounts[x] for x in t), Decimal(0))
        diff = total - p.received
        if diff < 0 or diff > _MAX_CHARGE:
            continue
        keys = sorted(t, key=lambda x: order[x])
        results[idx] = ([canon[k] for k in keys], diff)
        open_set -= t

    # Step 2: by amount
    for idx, p in enumerate(payments):
        if toks[idx]:
            continue
        cands = [k for k in open_set if amounts[k] == p.received]
        if len(cands) == 1:
            results[idx] = ([canon[cands[0]]], Decimal(0))
            open_set.discard(cands[0])
        else:
            results[idx] = ([], Decimal(0))

    lines = []
    total_charges = Decimal(0)
    for idx, p in enumerate(payments):
        invs, ch = results[idx]
        lines.append(LineMatch(id=p.id, invoices=invs, charges=ch))
        total_charges += ch

    still_open = [inv.number for inv in invoices if inv.number.upper() in open_set]
    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
