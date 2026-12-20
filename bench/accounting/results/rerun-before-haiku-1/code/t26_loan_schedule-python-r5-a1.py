from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from decimal import Decimal


@dataclass
class ExtraRepayment:
    month: int        # paid together with this month's instalment; at most one per month
    amount: Decimal   # EUR, positive


@dataclass
class MonthLine:
    month: int           # 1, 2, 3, ...
    paid: Decimal        # the instalment plus any extra repayment
    interest: Decimal
    repayment: Decimal   # everything paid that is not interest
    balance: Decimal     # still owed after this month's payment


@dataclass
class Schedule:
    lines: list[MonthLine]
    total_interest: Decimal


def loan_schedule(principal: Decimal, annual_rate_pct: Decimal, instalment: Decimal,
                  extras: list[ExtraRepayment]) -> Schedule:
    """`principal` is the loan amount; it and `instalment` are in EUR and positive.
    `annual_rate_pct` is the nominal rate in percent per year (4.5 means 4.5%), 0 or more.
    Raise ValueError for a loan that must be rejected."""
    if principal <= 0:
        raise ValueError("loan amount must be positive")
    if instalment <= 0:
        raise ValueError("instalment must be positive")
    if annual_rate_pct < 0:
        raise ValueError("interest rate must not be negative")

    extra_by_month: dict[int, Decimal] = {}
    for extra in extras:
        if extra.month < 1:
            raise ValueError("extra repayment month must be at least 1")
        if extra.amount <= 0:
            raise ValueError("extra repayment amount must be positive")
        if extra.month in extra_by_month:
            raise ValueError(f"more than one extra repayment in month {extra.month}")
        extra_by_month[extra.month] = extra.amount

    cent = Decimal("0.01")

    def interest_for(balance: Decimal) -> Decimal:
        # One month is one twelfth of a year; interest rounded commercially to the cent.
        return (balance * annual_rate_pct / Decimal(1200)).quantize(cent, rounding=ROUND_HALF_UP)

    # The first month has the highest interest, so if the instalment covers it,
    # it covers every later month too.
    if instalment <= interest_for(principal):
        raise ValueError("instalment does not exceed the first month's interest; loan would never be repaid")

    lines: list[MonthLine] = []
    total_interest = Decimal(0)
    balance = principal
    month = 0

    while balance > 0:
        month += 1
        interest = interest_for(balance)

        # Regular payment: the fixed instalment, or the final smaller payment.
        if balance + interest <= instalment:
            regular = balance + interest
        else:
            regular = instalment
        repayment = regular - interest
        balance_after_instalment = balance - repayment

        extra = extra_by_month.pop(month, Decimal(0))
        if extra > balance_after_instalment:
            raise ValueError(
                f"extra repayment in month {month} exceeds the amount still owed after the instalment"
            )

        balance = balance_after_instalment - extra
        lines.append(MonthLine(
            month=month,
            paid=regular + extra,
            interest=interest,
            repayment=repayment + extra,
            balance=balance,
        ))
        total_interest += interest

    if extra_by_month:
        raise ValueError("extra repayment planned for a month in which the loan is already paid off")

    return Schedule(lines=lines, total_interest=total_interest)
