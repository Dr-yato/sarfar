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


def _money(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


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

        # exact price checks
        pct_ok = inv.price * 100 <= p.price * (100 + tolerance_pct)
        extra = (inv.price - p.price) * inv.quantity
        abs_ok = extra <= tolerance_abs
        price_problem = not (pct_ok and abs_ok)

        qty_problem = inv.quantity > open_qty
        approved_qty = min(inv.quantity, open_qty)
        remaining[inv.po_line] = open_qty - approved_qty

        if price_problem and qty_problem:
            status, amount = "BOTH", Decimal("0.00")
        elif price_problem:
            status, amount = "PRICE", Decimal("0.00")
        elif qty_problem:
            status, amount = "QUANTITY", _money(inv.price * approved_qty)
        else:
            status, amount = "OK", _money(inv.price * inv.quantity)

        if status != "OK":
            all_ok = False
        total += amount
        results.append(LineResult(status, amount))

    if all_ok:
        decision = "PAY"
    elif total == 0:
        decision = "HOLD"
    else:
        decision = "PARTIAL"

    return MatchResult(results, decision, total)
