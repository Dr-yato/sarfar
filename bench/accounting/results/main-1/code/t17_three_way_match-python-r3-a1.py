from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


def _money(d: Decimal) -> Decimal:
    return d.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    po = {p.line_no: p for p in po_lines}
    remaining = {p.line_no: max(0, p.received - p.invoiced) for p in po_lines}

    results: list[LineResult] = []
    total = Decimal("0.00")
    all_ok = True

    for inv in invoice_lines:
        if inv.po_line not in po:
            raise ValueError(f"unknown PO line {inv.po_line}")
        p = po[inv.po_line]
        open_qty = remaining[inv.po_line]

        diff = inv.price - p.price
        price_bad = False
        if diff > 0:
            if diff * 100 > p.price * tolerance_pct:
                price_bad = True
            if diff * inv.quantity > tolerance_abs:
                price_bad = True

        qty_bad = inv.quantity > open_qty

        # consume open quantity regardless of price status
        remaining[inv.po_line] = max(0, open_qty - inv.quantity)

        if price_bad and qty_bad:
            status = "BOTH"
        elif price_bad:
            status = "PRICE"
        elif qty_bad:
            status = "QUANTITY"
        else:
            status = "OK"

        if status == "OK":
            approved = _money(inv.price * inv.quantity)
        elif status == "QUANTITY":
            approved = _money(inv.price * open_qty)
        else:
            approved = Decimal("0.00")

        if status != "OK":
            all_ok = False
        total += approved
        results.append(LineResult(status, approved))

    if all_ok:
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(results, decision, total)
