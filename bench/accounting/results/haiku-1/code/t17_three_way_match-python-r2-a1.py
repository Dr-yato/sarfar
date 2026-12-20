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


def _price_within_tolerance(po_price: Decimal, inv_price: Decimal, quantity: int,
                            tol_pct: Decimal, tol_abs: Decimal) -> bool:
    # A price at or below the PO price is always fine.
    if inv_price <= po_price:
        return True
    # inv_price <= po_price * (1 + pct/100), written without division for exactness.
    if inv_price * 100 > po_price * (100 + tol_pct):
        return False
    # Extra cost of the line: price difference times invoiced quantity.
    if (inv_price - po_price) * quantity > tol_abs:
        return False
    return True


def match_invoice(po_lines: list[PoLine], invoice_lines: list[InvoiceLine], tolerance_pct: Decimal, tolerance_abs: Decimal) -> MatchResult:
    """`tolerance_pct` is the price limit in percent (2 means 2%). `tolerance_abs` is the limit
    for the extra cost of a line. All amounts are net amounts in EUR."""
    with localcontext() as ctx:
        ctx.prec = 60
        tol_pct = Decimal(str(tolerance_pct))
        tol_abs = Decimal(str(tolerance_abs))

        po_by_no: dict[int, PoLine] = {line.line_no: line for line in po_lines}
        # Open quantity per PO line, consumed as invoice lines are processed top to bottom.
        remaining: dict[int, int] = {
            line.line_no: max(0, line.received - line.invoiced) for line in po_lines
        }

        results: list[LineResult] = []
        total = Decimal(0)
        all_ok = True

        for inv in invoice_lines:
            if inv.po_line not in po_by_no:
                raise ValueError(f"invoice line refers to unknown PO line {inv.po_line}")
            po = po_by_no[inv.po_line]

            open_now = remaining[inv.po_line]
            qty_problem = inv.quantity > open_now
            approved_qty = min(inv.quantity, open_now)
            # Every line takes its quantity out of the open quantity, held or not.
            remaining[inv.po_line] = open_now - approved_qty

            price_problem = not _price_within_tolerance(
                po.price, inv.price, inv.quantity, tol_pct, tol_abs
            )

            if qty_problem and price_problem:
                status = "BOTH"
            elif price_problem:
                status = "PRICE"
            elif qty_problem:
                status = "QUANTITY"
            else:
                status = "OK"

            if status == "OK":
                amount = inv.quantity * inv.price
            elif status == "QUANTITY":
                amount = approved_qty * inv.price
            else:
                amount = Decimal(0)

            if status != "OK":
                all_ok = False

            total += amount
            results.append(LineResult(status=status, approved=amount))

        if all_ok:
            decision = "PAY"
        elif total == 0:
            decision = "HOLD"
        else:
            decision = "PARTIAL"

        return MatchResult(lines=results, decision=decision, approved=total)
