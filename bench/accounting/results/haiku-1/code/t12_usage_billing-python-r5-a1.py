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


def _to_cents(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _graduated_charge(tiers: list[Tier], billable: int) -> Decimal:
    total = Decimal(0)
    lower = 0
    last = len(tiers) - 1
    for i, tier in enumerate(tiers):
        if i == last:
            upper = billable
        else:
            upper = min(billable, tier.up_to)
        units_in_tier = upper - lower
        if units_in_tier > 0:
            total += tier.unit_price * units_in_tier
        if i == last:
            break
        lower = max(lower, tier.up_to)
    return total


def _volume_charge(tiers: list[Tier], billable: int) -> Decimal:
    last = len(tiers) - 1
    for i, tier in enumerate(tiers):
        if i == last or billable <= tier.up_to:
            return tier.unit_price * billable
    raise ValueError("no tier found")  # unreachable when tiers is non-empty


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    if units_used < 0:
        raise ValueError("units_used must be 0 or more")
    if not plan.tiers:
        raise ValueError("plan must have at least one tier")
    if plan.kind not in ("graduated", "volume"):
        raise ValueError(f"unknown plan kind: {plan.kind!r}")

    with localcontext() as ctx:
        ctx.prec = 60

        billable = max(0, units_used - plan.included_units)

        if plan.kind == "graduated":
            raw_charge = _graduated_charge(plan.tiers, billable)
        else:
            raw_charge = _volume_charge(plan.tiers, billable)

        usage_charge = _to_cents(raw_charge)
        minimum = _to_cents(plan.minimum_charge)
        top_up = _to_cents(max(Decimal("0"), minimum - usage_charge))

        net = usage_charge + top_up
        vat = _to_cents(net * _VAT_RATE)
        gross = net + vat

    return UsageInvoice(
        billable_units=billable,
        usage_charge=usage_charge,
        top_up=top_up,
        net=net,
        vat=vat,
        gross=gross,
    )
