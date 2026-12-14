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


_CENT = Decimal("0.01")


def _money(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    pos = {p.line_no: p for p in po_lines}
    remaining = {p.line_no: p.received - p.invoiced for p in po_lines}

    results: list[LineResult] = []
    total = Decimal("0.00")
    all_ok = True

    for inv in invoice_lines:
        po = pos.get(inv.po_line)
        if po is None:
            raise ValueError(f"unknown PO line {inv.po_line}")

        diff = inv.price - po.price
        price_problem = False
        if diff > 0:
            if diff * 100 > po.price * tolerance_pct:
                price_problem = True
            if diff * inv.quantity > tolerance_abs:
                price_problem = True

        open_qty = max(remaining[inv.po_line], 0)
        qty_problem = inv.quantity > open_qty
        remaining[inv.po_line] = open_qty - min(inv.quantity, open_qty)

        if price_problem and qty_problem:
            status = "BOTH"
            approved = Decimal("0.00")
        elif price_problem:
            status = "PRICE"
            approved = Decimal("0.00")
        elif qty_problem:
            status = "QUANTITY"
            approved = _money(inv.price * open_qty)
        else:
            status = "OK"
            approved = _money(inv.price * inv.quantity)

        if status != "OK":
            all_ok = False
        total += approved
        results.append(LineResult(status, approved))

    total = _money(total)
    if all_ok:
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(results, decision, total)
