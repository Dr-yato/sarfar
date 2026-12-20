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


_PATTERN = re.compile(r"(?<![A-Za-z0-9])INV-\d+(?!\d)", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    zero = Decimal("0.00")
    amounts = {inv.number.upper(): inv.open_amount for inv in invoices}
    order = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    names = {inv.number.upper(): inv.number for inv in invoices}
    open_set = set(amounts)

    refs: dict[int, set[str]] = {}
    for idx, p in enumerate(payments):
        found = {m.group(0).upper() for m in _PATTERN.finditer(p.reference or "")}
        refs[idx] = {f for f in found if f in amounts}

    results: dict[int, tuple[list[str], Decimal]] = {}
    total_charges = zero

    # Step 1: by reference
    for idx, p in enumerate(payments):
        r = refs[idx]
        if not r:
            continue
        if not r <= open_set:
            continue
        total = sum((amounts[k] for k in r), Decimal(0))
        diff = total - p.received
        if diff < 0 or diff > _MAX_CHARGE:
            continue
        open_set -= r
        results[idx] = (sorted(r, key=lambda k: order[k]), diff)
        total_charges += diff

    # Step 2: by amount
    for idx, p in enumerate(payments):
        if refs[idx]:
            continue
        cands = [k for k in open_set if amounts[k] == p.received]
        if len(cands) == 1:
            open_set -= {cands[0]}
            results[idx] = ([cands[0]], zero)

    lines = []
    for idx, p in enumerate(payments):
        if idx in results:
            keys, ch = results[idx]
            lines.append(LineMatch(p.id, [names[k] for k in keys], ch))
        else:
            lines.append(LineMatch(p.id, [], zero))

    still_open = [inv.number for inv in invoices if inv.number.upper() in open_set]
    return Reconciliation(lines, still_open, total_charges)
