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


CENT = Decimal("0.01")
VAT_RATE = Decimal("0.19")


def _round(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    billable = max(0, units_used - plan.included_units)

    with localcontext() as ctx:
        ctx.prec = 60
        raw = Decimal(0)
        if billable > 0:
            n = len(plan.tiers)
            if plan.kind == "graduated":
                prev = 0
                for i, t in enumerate(plan.tiers):
                    last = i == n - 1
                    unbounded = t.up_to == 0 or last
                    upper = billable if unbounded else min(billable, t.up_to)
                    units = upper - prev
                    if units > 0:
                        raw += t.unit_price * units
                    prev = max(prev, upper)
                    if prev >= billable:
                        break
            elif plan.kind == "volume":
                price = plan.tiers[-1].unit_price
                for t in plan.tiers:
                    if t.up_to == 0 or billable <= t.up_to:
                        price = t.unit_price
                        break
                raw = price * billable
            else:
                raise ValueError("unknown plan kind: %r" % (plan.kind,))

        usage = _round(raw)
        minimum = _round(plan.minimum_charge) if plan.minimum_charge != _round(plan.minimum_charge) else plan.minimum_charge
        top_up = minimum - usage if usage < minimum else Decimal("0.00")
        top_up = _round(top_up)
        net = usage + top_up
        vat = _round(net * VAT_RATE)
        gross = net + vat

    return UsageInvoice(
        billable_units=billable,
        usage_charge=usage,
        top_up=top_up,
        net=net,
        vat=vat,
        gross=gross,
    )
