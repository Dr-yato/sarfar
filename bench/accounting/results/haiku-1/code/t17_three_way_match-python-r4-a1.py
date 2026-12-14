from dataclasses import dataclass
from decimal import Decimal


@dataclass
class PoLine:
    line_no: int
    price: Decimal    # PO unit price
    received: int     # quantity received so far
    invoiced: int     # quantity already invoiced on earlier invoices (never more than received)


@dataclass
class InvoiceLine:
    po_line: int      # the `line_no` of the PO line this invoice line bills
    quantity: int     # invoiced quantity, always positive
    price: Decimal    # invoiced unit price


@dataclass
class LineResult:
    status: str       # "OK", "PRICE", "QUANTITY" or "BOTH"
    approved: Decimal


@dataclass
class MatchResult:
    lines: list[LineResult]   # one per invoice line, in the order of the invoice
    decision: str             # "PAY", "HOLD" or "PARTIAL"
    approved: Decimal


def _price_within_tolerance(po_price: Decimal, invoiced_price: Decimal, quantity: int,
                            tolerance_pct: Decimal, tolerance_abs: Decimal) -> bool:
    if invoiced_price <= po_price:
        return True
    diff = invoiced_price - po_price
    # diff / po_price * 100 <= tolerance_pct, written without division to stay exact
    if diff * 100 > po_price * tolerance_pct:
        return False
    # extra cost of the line must not exceed the absolute limit
    if diff * quantity > tolerance_abs:
        return False
    return True


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    by_no: dict[int, PoLine] = {}
    for pl in po_lines:
        if pl.line_no in by_no:
            raise ValueError(f"duplicate PO line {pl.line_no}")
        by_no[pl.line_no] = pl

    # Open quantity per PO line; every invoice line draws from it in invoice order.
    remaining: dict[int, int] = {pl.line_no: pl.received - pl.invoiced for pl in po_lines}

    results: list[LineResult] = []
    for il in invoice_lines:
        po = by_no.get(il.po_line)
        if po is None:
            raise ValueError(f"invoice line refers to unknown PO line {il.po_line}")

        open_before = remaining[il.po_line]
        qty_ok = il.quantity <= open_before
        price_ok = _price_within_tolerance(po.price, il.price, il.quantity,
                                           tolerance_pct, tolerance_abs)

        # The line takes its full quantity out of the open quantity, held or not.
        remaining[il.po_line] = open_before - il.quantity

        if price_ok and qty_ok:
            status = "OK"
            approved = il.quantity * il.price
        elif price_ok and not qty_ok:
            status = "QUANTITY"
            approved = max(open_before, 0) * il.price
        elif not price_ok and qty_ok:
            status = "PRICE"
            approved = Decimal(0)
        else:
            status = "BOTH"
            approved = Decimal(0)

        results.append(LineResult(status=status, approved=approved))

    total = sum((r.approved for r in results), Decimal(0))
    if all(r.status == "OK" for r in results):
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(lines=results, decision=decision, approved=total)
