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


def _to_cents(amount: Decimal) -> Decimal:
    """Round commercially (half away from zero) to the cent."""
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def _graduated_charge(tiers: list[Tier], billable: int) -> Decimal:
    total = Decimal(0)
    remaining = billable
    tier_start = 0  # number of billable units covered by earlier tiers
    last_index = len(tiers) - 1
    for index, tier in enumerate(tiers):
        if remaining <= 0:
            break
        if index == last_index:
            in_tier = remaining
        else:
            in_tier = min(remaining, tier.up_to - tier_start)
        if in_tier > 0:
            total += Decimal(in_tier) * tier.unit_price
            remaining -= in_tier
        tier_start = tier.up_to
    return total


def _volume_charge(tiers: list[Tier], billable: int) -> Decimal:
    if billable <= 0:
        return Decimal(0)
    last_index = len(tiers) - 1
    chosen = tiers[last_index]
    for index, tier in enumerate(tiers):
        if index == last_index or billable <= tier.up_to:
            chosen = tier
            break
    return Decimal(billable) * chosen.unit_price


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    with localcontext() as ctx:
        ctx.prec = 60

        billable = max(0, units_used - plan.included_units)

        if plan.kind == "graduated":
            exact_charge = _graduated_charge(plan.tiers, billable)
        elif plan.kind == "volume":
            exact_charge = _volume_charge(plan.tiers, billable)
        else:
            raise ValueError(f"unknown plan kind: {plan.kind!r}")

        usage_charge = _to_cents(exact_charge)

        minimum = _to_cents(Decimal(plan.minimum_charge))
        if usage_charge < minimum:
            top_up = minimum - usage_charge
        else:
            top_up = Decimal(0)
        top_up = _to_cents(top_up)

        net = usage_charge + top_up
        vat = _to_cents(net * VAT_RATE)
        gross = net + vat

        return UsageInvoice(
            billable_units=billable,
            usage_charge=usage_charge,
            top_up=top_up,
            net=net,
            vat=vat,
            gross=gross,
        )
