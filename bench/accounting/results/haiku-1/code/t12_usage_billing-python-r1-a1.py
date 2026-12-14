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
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def _graduated_charge(tiers: list[Tier], billable: int) -> Decimal:
    total = Decimal(0)
    prev = 0
    last_index = len(tiers) - 1
    for i, tier in enumerate(tiers):
        is_last = i == last_index
        upper = billable if is_last else min(billable, tier.up_to)
        in_tier = max(0, upper - prev)
        total += in_tier * tier.unit_price
        if not is_last:
            prev = tier.up_to
    return total


def _volume_charge(tiers: list[Tier], billable: int) -> Decimal:
    last_index = len(tiers) - 1
    price = tiers[-1].unit_price
    for i, tier in enumerate(tiers):
        if i == last_index or billable <= tier.up_to:
            price = tier.unit_price
            break
    return billable * price


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    if units_used < 0:
        raise ValueError("units_used must be 0 or more")
    if not plan.tiers:
        raise ValueError("plan must have at least one tier")
    if plan.kind not in ("graduated", "volume"):
        raise ValueError(f"unknown plan kind: {plan.kind!r}")

    billable = max(0, units_used - plan.included_units)

    with localcontext() as ctx:
        ctx.prec = 60
        if plan.kind == "graduated":
            raw_charge = _graduated_charge(plan.tiers, billable)
        else:
            raw_charge = _volume_charge(plan.tiers, billable)

        usage_charge = _to_cents(raw_charge)
        top_up = _to_cents(max(Decimal(0), plan.minimum_charge - usage_charge))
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
