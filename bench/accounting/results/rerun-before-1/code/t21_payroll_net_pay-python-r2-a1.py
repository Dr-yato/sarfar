from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


_CENT = Decimal("0.01")
_CEILING = Decimal("6000.00")
_SOCIAL_RATE = Decimal("0.093")


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    gross = cash_pay + benefit_in_kind

    base = min(gross, _CEILING)
    social = (base * _SOCIAL_RATE).quantize(_CENT, rounding=ROUND_HALF_UP)

    taxable_raw = gross - social - allowance
    if taxable_raw < 0:
        taxable_raw = Decimal(0)
    taxable = taxable_raw.to_integral_value(rounding=ROUND_DOWN)

    first = min(taxable, Decimal(2000))
    second = min(max(taxable - 2000, Decimal(0)), Decimal(3000))
    third = max(taxable - 5000, Decimal(0))
    tax_raw = (first * Decimal("0.125")
               + second * Decimal("0.275")
               + third * Decimal("0.4175"))
    tax = tax_raw.quantize(_CENT, rounding=ROUND_DOWN)

    net = (cash_pay - social - tax + expense_refunds).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Payslip(
        social=social,
        taxable=taxable.quantize(_CENT),
        tax=tax,
        net=net,
    )
