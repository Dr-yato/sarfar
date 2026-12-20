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
WHOLE = Decimal("1")

BAND1_LIMIT = Decimal("2000")
BAND2_LIMIT = Decimal("5000")
RATE1 = Decimal("0.125")
RATE2 = Decimal("0.275")
RATE3 = Decimal("0.4175")


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind

    # Social contribution: 9.3% of gross up to the monthly ceiling, rounded to the cent.
    capped = min(gross, SOCIAL_CEILING)
    social = (capped * SOCIAL_RATE).quantize(CENT, rounding=ROUND_HALF_UP)

    # Taxable pay: gross less social and allowance, floored at zero, whole euros (cents dropped).
    raw_taxable = max(Decimal("0"), gross - social - allowance)
    taxable = raw_taxable.quantize(WHOLE, rounding=ROUND_DOWN)

    # Progressive income tax on the whole-euro taxable pay, rounded down to the cent.
    band1 = min(taxable, BAND1_LIMIT) * RATE1
    band2 = max(Decimal("0"), min(taxable, BAND2_LIMIT) - BAND1_LIMIT) * RATE2
    band3 = max(Decimal("0"), taxable - BAND2_LIMIT) * RATE3
    tax = (band1 + band2 + band3).quantize(CENT, rounding=ROUND_DOWN)

    # Net pay: cash pay less social and tax, plus expense refunds. Benefit in kind is not paid out.
    net = (cash_pay - social - tax + expense_refunds).quantize(CENT, rounding=ROUND_HALF_UP)

    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
