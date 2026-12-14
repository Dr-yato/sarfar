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


_INV_RE = re.compile(r"(?<![A-Za-z0-9])INV-\d+(?!\d)", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    amounts = {inv.number.upper(): inv.open_amount for inv in invoices}
    order = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    names = {inv.number.upper(): inv.number for inv in invoices}
    open_set = set(amounts)

    refs: dict[int, set[str]] = {}
    for idx, p in enumerate(payments):
        refs[idx] = {m.group(0).upper() for m in _INV_RE.finditer(p.reference or "")}

    results: dict[int, tuple[list[str], Decimal]] = {
        i: ([], Decimal("0.00")) for i in range(len(payments))
    }

    # Step 1: by reference
    for idx, p in enumerate(payments):
        found = refs[idx]
        if not found:
            continue
        if not all(n in open_set for n in found):
            continue
        total = sum((amounts[n] for n in found), Decimal(0))
        diff = total - p.received
        if diff < 0 or diff > _MAX_CHARGE:
            continue
        for n in found:
            open_set.discard(n)
        settled = sorted(found, key=lambda n: order[n])
        results[idx] = ([names[n] for n in settled], diff)

    # Step 2: by amount
    for idx, p in enumerate(payments):
        if refs[idx]:
            continue
        cands = [n for n in open_set if amounts[n] == p.received]
        if len(cands) == 1:
            open_set.discard(cands[0])
            results[idx] = ([names[cands[0]]], Decimal("0.00"))

    lines = [
        LineMatch(id=p.id, invoices=results[i][0], charges=results[i][1])
        for i, p in enumerate(payments)
    ]
    still_open = [inv.number for inv in invoices if inv.number.upper() in open_set]
    total_charges = sum((m.charges for m in lines), Decimal("0.00"))
    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
