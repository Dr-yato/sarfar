from dataclasses import dataclass
from decimal import Decimal, ROUND_DOWN, ROUND_FLOOR, ROUND_HALF_UP

CENT = Decimal("0.01")
CEILING = Decimal("6000.00")
BANDS = [(Decimal("0"), Decimal("2000"), Decimal("0.125")),
         (Decimal("2000"), Decimal("5000"), Decimal("0.275")),
         (Decimal("5000"), None, Decimal("0.4175"))]


@dataclass
class Payslip:
    social: Decimal
    taxable: Decimal
    tax: Decimal
    net: Decimal


def payslip(cash_pay: Decimal, benefit_in_kind: Decimal, expense_refunds: Decimal, allowance: Decimal) -> Payslip:
    gross = cash_pay + benefit_in_kind
    social = (min(gross, CEILING) * Decimal("0.093")).quantize(CENT, rounding=ROUND_HALF_UP)
    taxable = max(gross - social - allowance, Decimal(0)).quantize(Decimal(1), rounding=ROUND_FLOOR)
    tax = Decimal(0)
    for low, high, rate in BANDS:
        if taxable > low:
            top = taxable if high is None else min(taxable, high)
            tax += (top - low) * rate
    tax = tax.quantize(CENT, rounding=ROUND_DOWN)
    net = cash_pay - social - tax + expense_refunds
    return Payslip(social, taxable.quantize(CENT), tax, net)
