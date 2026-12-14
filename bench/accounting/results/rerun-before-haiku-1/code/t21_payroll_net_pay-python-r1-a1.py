from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_HALF_UP, localcontext


@dataclass
class Payslip:
    social: Decimal    # employee social contribution
    taxable: Decimal   # taxable pay, in whole euros
    tax: Decimal       # income tax
    net: Decimal       # what we transfer to the employee


_CENT = Decimal("0.01")
_EURO = Decimal("1")
_SOCIAL_RATE = Decimal("0.093")
_SOCIAL_CEILING = Decimal("6000.00")
_ALLOWANCE_ZERO = Decimal("0")
_BAND1_LIMIT = Decimal("2000")
_BAND2_LIMIT = Decimal("5000")
_RATE1 = Decimal("0.125")
_RATE2 = Decimal("0.275")
_RATE3 = Decimal("0.4175")


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    """All amounts are in EUR and never negative (0 when there is none). `allowance` is the
    monthly tax-free allowance from the employee's tax card."""
    with localcontext() as ctx:
        ctx.prec = 50

        # Gross pay: cash pay plus taxable benefit in kind (expense refunds are not pay).
        gross = cash_pay + benefit_in_kind

        # Social contribution: 9.3% of gross up to the monthly ceiling, rounded to the cent.
        social_base = min(gross, _SOCIAL_CEILING)
        social = (social_base * _SOCIAL_RATE).quantize(_CENT, rounding=ROUND_HALF_UP)

        # Taxable pay: gross less social less allowance, not below zero, whole euros.
        raw_taxable = gross - social - allowance
        taxable = max(_ALLOWANCE_ZERO, raw_taxable).quantize(_EURO, rounding=ROUND_DOWN)

        # Progressive income tax on taxable pay, summed by band, rounded down to the cent.
        band1 = min(taxable, _BAND1_LIMIT)
        band2 = max(_ALLOWANCE_ZERO, min(taxable, _BAND2_LIMIT) - _BAND1_LIMIT)
        band3 = max(_ALLOWANCE_ZERO, taxable - _BAND2_LIMIT)
        raw_tax = band1 * _RATE1 + band2 * _RATE2 + band3 * _RATE3
        tax = raw_tax.quantize(_CENT, rounding=ROUND_DOWN)

        # Net pay: cash pay less social and tax, plus expense refunds (paid out with salary).
        net = (cash_pay - social - tax + expense_refunds).quantize(_CENT, rounding=ROUND_HALF_UP)

    return Payslip(social=social, taxable=taxable, tax=tax, net=net)
