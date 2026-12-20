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


def _as_decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    pct = _as_decimal(tolerance_pct)
    absolute = _as_decimal(tolerance_abs)

    by_no: dict[int, PoLine] = {}
    for po in po_lines:
        by_no[po.line_no] = po

    # Open quantity per PO line, consumed in invoice order.
    open_qty: dict[int, int] = {po.line_no: po.received - po.invoiced for po in po_lines}

    results: list[LineResult] = []
    for inv in invoice_lines:
        po = by_no.get(inv.po_line)
        if po is None:
            raise ValueError(f"invoice line refers to unknown PO line {inv.po_line}")

        available = max(open_qty[inv.po_line], 0)
        qty_problem = inv.quantity > available
        # Every line consumes its quantity, whether or not it is held for price.
        open_qty[inv.po_line] -= inv.quantity

        # Price check: (invoice price - PO price) * 100 <= PO price * pct avoids division
        # and also handles a zero PO price correctly. Prices below the PO price are always fine.
        extra_unit = inv.price - po.price
        price_problem = extra_unit > 0 and (
            extra_unit * 100 > po.price * pct
            or extra_unit * inv.quantity > absolute
        )

        if price_problem and qty_problem:
            status = "BOTH"
        elif price_problem:
            status = "PRICE"
        elif qty_problem:
            status = "QUANTITY"
        else:
            status = "OK"

        if status == "OK":
            approved = inv.price * inv.quantity
        elif status == "QUANTITY":
            approved = inv.price * available
        else:
            # A price problem means nothing is approved until Purchasing clears it.
            approved = Decimal("0")

        results.append(LineResult(status=status, approved=approved))

    total = sum((r.approved for r in results), Decimal("0"))

    if results and all(r.status == "OK" for r in results):
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(lines=results, decision=decision, approved=total)
