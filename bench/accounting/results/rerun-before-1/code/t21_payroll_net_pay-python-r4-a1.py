from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN

CENT = Decimal("0.01")
SOCIAL_RATE = Decimal("0.093")
SOCIAL_CEILING = Decimal("6000.00")


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind

    base = min(gross, SOCIAL_CEILING)
    social = (base * SOCIAL_RATE).quantize(CENT, rounding=ROUND_HALF_UP)

    taxable = gross - social - allowance
    if taxable < 0:
        taxable = Decimal(0)
    taxable = taxable.quantize(Decimal("1"), rounding=ROUND_DOWN)

    tax = Decimal(0)
    b1 = min(taxable, Decimal(2000))
    tax += b1 * Decimal("0.125")
    if taxable > 2000:
        b2 = min(taxable, Decimal(5000)) - Decimal(2000)
        tax += b2 * Decimal("0.275")
    if taxable > 5000:
        tax += (taxable - Decimal(5000)) * Decimal("0.4175")
    tax = tax.quantize(CENT, rounding=ROUND_DOWN)

    net = cash_pay - social - tax + expense_refunds

    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
