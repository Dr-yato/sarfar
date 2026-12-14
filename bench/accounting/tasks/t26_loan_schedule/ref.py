from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class ExtraRepayment:
    month: int
    amount: Decimal


@dataclass
class MonthLine:
    month: int
    paid: Decimal
    interest: Decimal
    repayment: Decimal
    balance: Decimal


@dataclass
class Schedule:
    lines: list[MonthLine]
    total_interest: Decimal


def loan_schedule(principal: Decimal, annual_rate_pct: Decimal, instalment: Decimal,
                  extras: list[ExtraRepayment]) -> Schedule:
    extra_in = {e.month: e.amount for e in extras}
    balance = principal
    lines = []
    total = Decimal("0.00")
    month = 0
    while balance > 0:
        month += 1
        # Multiply first and divide once, so that an exact half cent stays exact.
        interest = (balance * annual_rate_pct / 1200).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        if month == 1 and instalment <= interest:
            raise ValueError("the instalment does not repay the loan")
        paid = min(instalment, balance + interest)
        balance -= paid - interest
        extra = extra_in.pop(month, Decimal("0.00"))
        if extra > balance:
            raise ValueError(f"the extra repayment in month {month} is more than is still owed")
        paid += extra
        balance -= extra
        total += interest
        lines.append(MonthLine(month, paid, interest, paid - interest, balance))
    if extra_in:
        raise ValueError("an extra repayment is planned after the loan is paid off")
    return Schedule(lines, total)
