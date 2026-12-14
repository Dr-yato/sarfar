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


def _as_decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    if isinstance(value, float):
        return Decimal(str(value))
    return Decimal(value)


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    with localcontext() as ctx:
        ctx.prec = 100

        pct = _as_decimal(tolerance_pct)
        abs_limit = _as_decimal(tolerance_abs)
        zero = Decimal("0")

        open_qty: dict[int, int] = {}
        po_prices: dict[int, Decimal] = {}
        for line in po_lines:
            if line.line_no in open_qty:
                raise ValueError(f"duplicate PO line {line.line_no}")
            open_qty[line.line_no] = line.received - line.invoiced
            po_prices[line.line_no] = _as_decimal(line.price)

        results: list[LineResult] = []
        total = zero
        all_ok = True

        for inv in invoice_lines:
            if inv.po_line not in open_qty:
                raise ValueError(f"unknown PO line {inv.po_line}")

            remaining = open_qty[inv.po_line]
            available = max(remaining, 0)
            po_price = po_prices[inv.po_line]
            price = _as_decimal(inv.price)
            qty = inv.quantity

            # Price check: both limits must hold. A price at or below the PO price is always fine.
            diff = price - po_price
            price_problem = False
            if diff > 0:
                # diff / po_price * 100 <= pct  rewritten without division
                if diff * 100 > po_price * pct or diff * qty > abs_limit:
                    price_problem = True

            # Quantity check against what is still open on this PO line.
            quantity_problem = qty > available

            # Every line consumes its quantity from the open quantity, whatever its status.
            open_qty[inv.po_line] = max(0, remaining - qty)

            if price_problem and quantity_problem:
                status = "BOTH"
                approved = zero
            elif price_problem:
                status = "PRICE"
                approved = zero
            elif quantity_problem:
                status = "QUANTITY"
                approved = price * available
            else:
                status = "OK"
                approved = price * qty

            if status != "OK":
                all_ok = False

            total += approved
            results.append(LineResult(status=status, approved=approved))

        if not results:
            decision = "HOLD"
        elif all_ok:
            decision = "PAY"
        elif total == zero:
            decision = "HOLD"
        else:
            decision = "PARTIAL"

        return MatchResult(lines=results, decision=decision, approved=total)
