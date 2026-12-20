from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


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


_CENT = Decimal("0.01")


def _month_interest(balance: Decimal, annual_rate_pct: Decimal) -> Decimal:
    # balance * rate% / 12 months = balance * annual_rate_pct / 1200
    return (balance * annual_rate_pct / Decimal(1200)).quantize(_CENT, rounding=ROUND_HALF_UP)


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

    with localcontext() as ctx:
        ctx.prec = 60

        first_interest = _month_interest(principal, annual_rate_pct)
        if instalment <= first_interest:
            raise ValueError("instalment does not exceed the first month's interest; loan would never be repaid")

        extra_by_month: dict[int, Decimal] = {}
        for e in extras:
            if e.month < 1:
                raise ValueError("extra repayment month must be at least 1")
            if e.amount <= 0:
                raise ValueError("extra repayment amount must be positive")
            if e.month in extra_by_month:
                raise ValueError(f"more than one extra repayment planned for month {e.month}")
            extra_by_month[e.month] = e.amount

        lines: list[MonthLine] = []
        total_interest = Decimal(0)
        balance = principal
        month = 0

        while balance > 0:
            month += 1
            interest = _month_interest(balance, annual_rate_pct)
            owed = balance + interest
            instalment_paid = min(instalment, owed)
            after_instalment = owed - instalment_paid

            extra = extra_by_month.pop(month, Decimal(0))
            if extra > after_instalment:
                raise ValueError(
                    f"extra repayment in month {month} exceeds the amount still owed after that month's instalment"
                )

            paid = instalment_paid + extra
            balance = after_instalment - extra
            repayment = paid - interest
            total_interest += interest
            lines.append(MonthLine(month=month, paid=paid, interest=interest,
                                   repayment=repayment, balance=balance))

        if extra_by_month:
            raise ValueError("extra repayment planned for a month in which the loan is already paid off")

    return Schedule(lines=lines, total_interest=total_interest)
