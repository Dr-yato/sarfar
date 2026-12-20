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
_PRECISION = 60


def _round_cents(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _validate(plan: Plan, units_used: int) -> None:
    if plan.kind not in ("graduated", "volume"):
        raise ValueError(f"unknown plan kind: {plan.kind!r}")
    if not plan.tiers:
        raise ValueError("plan has no tiers")
    if units_used < 0:
        raise ValueError("units_used must be 0 or more")
    if plan.included_units < 0:
        raise ValueError("included_units must be 0 or more")
    prev = 0
    for index, tier in enumerate(plan.tiers[:-1]):
        if tier.up_to <= prev:
            raise ValueError("tier limits must be positive and ascending")
        prev = tier.up_to


def _graduated_charge(tiers: list[Tier], billable: int) -> Decimal:
    remaining = billable
    lower = 0  # units below this tier's first unit are already priced
    total = Decimal(0)
    last = len(tiers) - 1
    for index, tier in enumerate(tiers):
        if remaining <= 0:
            break
        if index == last:
            count = remaining
        else:
            count = min(remaining, tier.up_to - lower)
        total += count * tier.unit_price
        remaining -= count
        lower = tier.up_to
    return total


def _volume_charge(tiers: list[Tier], billable: int) -> Decimal:
    if billable == 0:
        return Decimal(0)
    last = len(tiers) - 1
    for index, tier in enumerate(tiers):
        if index == last or billable <= tier.up_to:
            return billable * tier.unit_price
    return Decimal(0)  # unreachable: the last tier always matches


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    """`units_used` is the month's metered usage (0 or more). Every amount in the result is in EUR."""
    _validate(plan, units_used)

    with localcontext() as ctx:
        ctx.prec = _PRECISION

        billable = max(0, units_used - plan.included_units)

        if plan.kind == "graduated":
            raw_charge = _graduated_charge(plan.tiers, billable)
        else:
            raw_charge = _volume_charge(plan.tiers, billable)

        usage_charge = _round_cents(raw_charge)

        shortfall = plan.minimum_charge - usage_charge
        if shortfall > 0:
            top_up = _round_cents(shortfall)
        else:
            top_up = Decimal("0.00")

        net = usage_charge + top_up
        vat = _round_cents(net * _VAT_RATE)
        gross = net + vat

    return UsageInvoice(
        billable_units=billable,
        usage_charge=usage_charge,
        top_up=top_up,
        net=net,
        vat=vat,
        gross=gross,
    )
