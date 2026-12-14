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


_PATTERN = re.compile(r"(?<![A-Za-z0-9])INV-(\d+)(?!\d)", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def _tokens(reference: str) -> set[str]:
    return {"INV-" + m.group(1) for m in _PATTERN.finditer(reference or "")}


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    order = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    amount = {inv.number.upper(): inv.open_amount for inv in invoices}
    open_set = set(order)

    results: dict[int, tuple[list[str], Decimal]] = {}
    idx_tokens = []
    for pos, p in enumerate(payments):
        idx_tokens.append(_tokens(p.reference))
        results[pos] = ([], Decimal("0"))

    # Step 1: by reference
    for pos, p in enumerate(payments):
        toks = idx_tokens[pos]
        if not toks:
            continue
        if not all(t in open_set for t in toks):
            continue
        total = sum((amount[t] for t in toks), Decimal("0"))
        diff = total - p.received
        if diff < 0 or diff > _MAX_CHARGE:
            continue
        for t in toks:
            open_set.discard(t)
        names = [invoices[i].number for i in sorted(order[t] for t in toks)]
        results[pos] = (names, diff)

    # Step 2: by amount
    for pos, p in enumerate(payments):
        if idx_tokens[pos]:
            continue
        cands = [inv for inv in invoices
                 if inv.number.upper() in open_set and inv.open_amount == p.received]
        if len(cands) == 1:
            open_set.discard(cands[0].number.upper())
            results[pos] = ([cands[0].number], Decimal("0"))

    lines = [LineMatch(id=p.id, invoices=results[i][0], charges=results[i][1])
             for i, p in enumerate(payments)]
    still_open = [inv.number for inv in invoices if inv.number.upper() in open_set]
    total_charges = sum((m.charges for m in lines), Decimal("0"))
    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
