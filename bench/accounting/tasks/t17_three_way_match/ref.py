from dataclasses import dataclass
from decimal import Decimal


@dataclass
class PoLine:
    line_no: int
    price: Decimal
    received: int
    invoiced: int


@dataclass
class InvoiceLine:
    po_line: int
    quantity: int
    price: Decimal


@dataclass
class LineResult:
    status: str
    approved: Decimal


@dataclass
class MatchResult:
    lines: list[LineResult]
    decision: str
    approved: Decimal


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    po_price = {p.line_no: p.price for p in po_lines}
    open_qty = {p.line_no: p.received - p.invoiced for p in po_lines}
    zero = Decimal("0.00")
    lines = []
    total = zero
    for l in invoice_lines:
        over = l.price - po_price[l.po_line]
        # Both limits, compared exactly: over / po_price <= pct / 100 and over * quantity <= abs.
        price_ok = over <= 0 or (over * 100 <= po_price[l.po_line] * tolerance_pct and over * l.quantity <= tolerance_abs)
        available = open_qty[l.po_line]
        matched = min(l.quantity, available)
        open_qty[l.po_line] = available - matched
        qty_ok = l.quantity <= available
        if price_ok and qty_ok:
            status, approved = "OK", l.price * l.quantity
        elif price_ok:
            status, approved = "QUANTITY", l.price * matched
        elif qty_ok:
            status, approved = "PRICE", zero
        else:
            status, approved = "BOTH", zero
        lines.append(LineResult(status, approved))
        total += approved
    if all(l.status == "OK" for l in lines):
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"
    return MatchResult(lines, decision, total)
