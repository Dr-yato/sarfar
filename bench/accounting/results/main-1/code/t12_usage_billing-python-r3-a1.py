from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Tier:
    up_to: int             # last billable unit of this tier; 0 on the last tier, which has no upper limit
    unit_price: Decimal    # EUR per unit, up to four decimal places


@dataclass
class Plan:
    kind: str              # "graduated" or "volume"
    included_units: int    # free units per month
    tiers: list[Tier]      # in ascending order; at least one
    minimum_charge: Decimal   # EUR per month, net


@dataclass
class UsageInvoice:
    billable_units: int
    usage_charge: Decimal
    top_up: Decimal
    net: Decimal
    vat: Decimal
    gross: Decimal


_CENT = Decimal("0.01")


def _round(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    if units_used < 0:
        raise ValueError("units_used must be >= 0")
    if plan.kind not in ("graduated", "volume"):
        raise ValueError("unknown plan kind")
    if not plan.tiers:
        raise ValueError("plan needs at least one tier")

    billable = max(0, units_used - plan.included_units)

    with localcontext() as ctx:
        ctx.prec = 60
        raw = Decimal(0)
        if billable > 0:
            if plan.kind == "graduated":
                prev = 0
                for t in plan.tiers:
                    upper = billable if t.up_to == 0 else min(billable, t.up_to)
                    n = upper - prev
                    if n > 0:
                        raw += t.unit_price * n
                        prev = upper
                    if prev >= billable:
                        break
            else:
                price = plan.tiers[-1].unit_price
                for t in plan.tiers:
                    if t.up_to == 0 or billable <= t.up_to:
                        price = t.unit_price
                        break
                raw = price * billable

        usage_charge = _round(raw)
        minimum = _round(plan.minimum_charge)
        top_up = minimum - usage_charge if usage_charge < minimum else Decimal("0.00")
        top_up = _round(top_up)
        net = usage_charge + top_up
        vat = _round(net * Decimal("0.19"))
        gross = net + vat

    return UsageInvoice(
        billable_units=billable,
        usage_charge=usage_charge,
        top_up=top_up,
        net=net,
        vat=vat,
        gross=gross,
    )
