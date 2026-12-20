from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
VAT_RATE = Decimal("0.19")


@dataclass
class Tier:
    up_to: int
    unit_price: Decimal


@dataclass
class Plan:
    kind: str
    included_units: int
    tiers: list[Tier]
    minimum_charge: Decimal


@dataclass
class UsageInvoice:
    billable_units: int
    usage_charge: Decimal
    top_up: Decimal
    net: Decimal
    vat: Decimal
    gross: Decimal


def cents(d: Decimal) -> Decimal:
    return d.quantize(CENT, rounding=ROUND_HALF_UP)


def usage_invoice(plan: Plan, units_used: int) -> UsageInvoice:
    billable = max(0, units_used - plan.included_units)
    exact = Decimal(0)
    if plan.kind == "volume":
        for t in plan.tiers:
            if t.up_to == 0 or billable <= t.up_to:
                exact = t.unit_price * billable
                break
    else:
        start = 0
        for t in plan.tiers:
            end = billable if t.up_to == 0 else min(billable, t.up_to)
            if end > start:
                exact += t.unit_price * (end - start)
                start = end
    usage = cents(exact)
    top_up = max(Decimal("0.00"), plan.minimum_charge - usage)
    net = usage + top_up
    vat = cents(net * VAT_RATE)
    return UsageInvoice(billable, usage, top_up, net, vat, net + vat)
