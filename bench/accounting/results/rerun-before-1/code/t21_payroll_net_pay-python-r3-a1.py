from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


_CENT = Decimal("0.01")
_ONE = Decimal("1")
_SOCIAL_RATE = Decimal("0.093")
_CEILING = Decimal("6000.00")


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind

    base = min(gross, _CEILING)
    social = (base * _SOCIAL_RATE).quantize(_CENT, rounding=ROUND_HALF_UP)

    taxable = gross - social - allowance
    if taxable < 0:
        taxable = Decimal(0)
    taxable = taxable.quantize(_ONE, rounding=ROUND_DOWN)

    b1 = Decimal(2000)
    b2 = Decimal(5000)
    tax_raw = Decimal(0)
    tax_raw += min(taxable, b1) * Decimal("0.125")
    tax_raw += max(Decimal(0), min(taxable, b2) - b1) * Decimal("0.275")
    tax_raw += max(Decimal(0), taxable - b2) * Decimal("0.4175")
    tax = tax_raw.quantize(_CENT, rounding=ROUND_DOWN)

    net = (cash_pay - social - tax + expense_refunds).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
