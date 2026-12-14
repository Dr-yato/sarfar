from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


SOCIAL_RATE = Decimal("0.093")
SOCIAL_CEILING = Decimal("6000.00")
CENT = Decimal("0.01")
BAND1_LIMIT = Decimal("2000")
BAND2_LIMIT = Decimal("5000")
RATE1 = Decimal("0.125")
RATE2 = Decimal("0.275")
RATE3 = Decimal("0.4175")


def _social_contribution(gross: Decimal) -> Decimal:
    capped = min(gross, SOCIAL_CEILING)
    return (capped * SOCIAL_RATE).quantize(CENT, rounding=ROUND_HALF_UP)


def _taxable_pay(gross: Decimal, social: Decimal, allowance: Decimal) -> Decimal:
    raw = gross - social - allowance
    if raw < 0:
        raw = Decimal("0")
    # Tax tables work in whole euros: drop the cents (value is non-negative).
    return raw.quantize(Decimal("1"), rounding=ROUND_DOWN)


def _income_tax(taxable: Decimal) -> Decimal:
    band1 = min(taxable, BAND1_LIMIT) * RATE1
    band2 = max(min(taxable, BAND2_LIMIT) - BAND1_LIMIT, Decimal("0")) * RATE2
    band3 = max(taxable - BAND2_LIMIT, Decimal("0")) * RATE3
    return (band1 + band2 + band3).quantize(CENT, rounding=ROUND_DOWN)


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind
    social = _social_contribution(gross)
    taxable = _taxable_pay(gross, social, allowance)
    tax = _income_tax(taxable)
    # Benefit in kind is not paid out; expense refunds are paid out with salary.
    net = cash_pay - social - tax + expense_refunds
    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
