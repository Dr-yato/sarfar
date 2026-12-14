from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


CENT = Decimal("0.01")
WHOLE = Decimal("1")
SOCIAL_RATE = Decimal("0.093")
SOCIAL_CEILING = Decimal("6000.00")
BAND1_LIMIT = Decimal("2000")
BAND2_LIMIT = Decimal("5000")
RATE1 = Decimal("0.125")
RATE2 = Decimal("0.275")
RATE3 = Decimal("0.4175")


def _social_contribution(gross: Decimal) -> Decimal:
    base = min(gross, SOCIAL_CEILING)
    return (base * SOCIAL_RATE).quantize(CENT, rounding=ROUND_HALF_UP)


def _taxable_pay(gross: Decimal, social: Decimal, allowance: Decimal) -> Decimal:
    raw = gross - social - allowance
    if raw < 0:
        raw = Decimal("0")
    return raw.quantize(WHOLE, rounding=ROUND_DOWN)


def _income_tax(taxable: Decimal) -> Decimal:
    band1 = min(taxable, BAND1_LIMIT)
    band2 = max(Decimal("0"), min(taxable, BAND2_LIMIT) - BAND1_LIMIT)
    band3 = max(Decimal("0"), taxable - BAND2_LIMIT)
    total = band1 * RATE1 + band2 * RATE2 + band3 * RATE3
    return total.quantize(CENT, rounding=ROUND_DOWN)


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind
    social = _social_contribution(gross)
    taxable = _taxable_pay(gross, social, allowance)
    tax = _income_tax(taxable)
    net = cash_pay - social - tax + expense_refunds
    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
