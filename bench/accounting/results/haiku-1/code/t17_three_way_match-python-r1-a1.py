from dataclasses import dataclass
from decimal import Decimal, localcontext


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


_ZERO = Decimal("0.00")


def _price_problem(po_price: Decimal, inv_price: Decimal, quantity: int,
                   tolerance_pct: Decimal, tolerance_abs: Decimal) -> bool:
    """True if the invoiced price exceeds the PO price beyond either tolerance limit.
    A price at or below the PO price is always accepted; limits are inclusive."""
    with localcontext() as ctx:
        ctx.prec = 60
        diff = inv_price - po_price
        if diff <= 0:
            return False
        # diff / po_price <= pct / 100  <=>  diff * 100 <= po_price * pct
        over_pct = diff * Decimal(100) > po_price * tolerance_pct
        # extra cost of the line: diff * quantity <= tolerance_abs
        over_abs = diff * Decimal(quantity) > tolerance_abs
        return over_pct or over_abs


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    po_by_no: dict[int, PoLine] = {}
    for po in po_lines:
        po_by_no[po.line_no] = po

    # Open quantity per PO line, consumed as the invoice is read from top to bottom.
    remaining: dict[int, int] = {po.line_no: po.received - po.invoiced for po in po_lines}

    results: list[LineResult] = []
    total = _ZERO

    for inv in invoice_lines:
        if inv.po_line not in po_by_no:
            raise ValueError(f"invoice line refers to unknown PO line {inv.po_line}")
        po = po_by_no[inv.po_line]

        open_qty = max(remaining[inv.po_line], 0)
        qty_bad = inv.quantity > open_qty
        approved_qty = min(inv.quantity, open_qty)

        # Every line consumes its quantity from the open quantity, whether or not it is price-held.
        remaining[inv.po_line] = max(open_qty - inv.quantity, 0)

        price_bad = _price_problem(po.price, inv.price, inv.quantity, tolerance_pct, tolerance_abs)

        if price_bad and qty_bad:
            status = "BOTH"
        elif price_bad:
            status = "PRICE"
        elif qty_bad:
            status = "QUANTITY"
        else:
            status = "OK"

        if price_bad:
            approved = _ZERO
        elif qty_bad:
            approved = inv.price * approved_qty
        else:
            approved = inv.price * inv.quantity

        results.append(LineResult(status=status, approved=approved))
        total += approved

    if all(r.status == "OK" for r in results):
        decision = "PAY"
    elif total == _ZERO:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(lines=results, decision=decision, approved=total)
