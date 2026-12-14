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
_VAT_RATE = Decimal("0.19")


def _round(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    if units_used < 0:
        raise ValueError("units_used must be 0 or more")
    if not plan.tiers:
        raise ValueError("plan needs at least one tier")
    if plan.kind not in ("graduated", "volume"):
        raise ValueError("unknown plan kind")

    billable = max(0, units_used - plan.included_units)

    with localcontext() as ctx:
        ctx.prec = 60
        raw = Decimal(0)
        if billable > 0:
            if plan.kind == "graduated":
                prev = 0
                for tier in plan.tiers:
                    if billable <= prev:
                        break
                    upper = tier.up_to if tier.up_to > 0 else billable
                    count = min(billable, upper) - prev
                    if count > 0:
                        raw += tier.unit_price * count
                    prev = upper
            else:
                price = plan.tiers[-1].unit_price
                for tier in plan.tiers:
                    if tier.up_to == 0 or billable <= tier.up_to:
                        price = tier.unit_price
                        break
                raw = price * billable

        usage_charge = _round(raw)
        if usage_charge < plan.minimum_charge:
            top_up = _round(plan.minimum_charge - usage_charge)
        else:
            top_up = Decimal("0.00")
        net = usage_charge + top_up
        vat = _round(net * _VAT_RATE)
        gross = net + vat

    return UsageInvoice(
        billable_units=billable,
        usage_charge=usage_charge,
        top_up=top_up,
        net=net,
        vat=vat,
        gross=gross,
    )
