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
BAND_1_TOP = Decimal("2000")
BAND_2_TOP = Decimal("5000")
RATE_1 = Decimal("0.125")
RATE_2 = Decimal("0.2750")
RATE_3 = Decimal("0.4175")
ZERO = Decimal("0")


def _income_tax(taxable: Decimal) -> Decimal:
    """Progressive income tax on whole-euro monthly taxable pay, rounded down to the cent."""
    band1 = min(taxable, BAND_1_TOP)
    band2 = max(ZERO, min(taxable, BAND_2_TOP) - BAND_1_TOP)
    band3 = max(ZERO, taxable - BAND_2_TOP)
    raw = band1 * RATE_1 + band2 * RATE_2 + band3 * RATE_3
    return raw.quantize(CENT, rounding=ROUND_DOWN)


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind

    social = (min(gross, SOCIAL_CEILING) * SOCIAL_RATE).quantize(CENT, rounding=ROUND_HALF_UP)

    taxable_raw = gross - social - allowance
    if taxable_raw < ZERO:
        taxable_raw = ZERO
    taxable = taxable_raw.quantize(WHOLE, rounding=ROUND_DOWN)

    tax = _income_tax(taxable)

    net = (cash_pay - social - tax + expense_refunds).quantize(CENT, rounding=ROUND_HALF_UP)

    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
