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


def _round_cent(x: Decimal) -> Decimal:
    return x.quantize(_CENT, rounding=ROUND_HALF_UP)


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
    for e in extras:
        if not isinstance(e.month, int) or e.month < 1:
            raise ValueError("extra repayment month must be a positive integer")
        if e.amount <= 0:
            raise ValueError("extra repayment must be positive")
        if e.month in extra_by_month:
            raise ValueError("at most one extra repayment per month")
        extra_by_month[e.month] = e.amount

    with localcontext() as ctx:
        ctx.prec = 50

        monthly = annual_rate_pct / Decimal(100) / Decimal(12)

        first_interest = _round_cent(principal * monthly)
        if instalment <= first_interest:
            raise ValueError("instalment does not cover the first month's interest")

        lines: list[MonthLine] = []
        balance = principal
        total_interest = Decimal("0.00")
        month = 0

        while balance > 0:
            month += 1
            interest = _round_cent(balance * monthly)

            if balance + interest <= instalment:
                # final payment: what is still owed plus this month's interest
                paid = balance + interest
                repayment = balance
                balance = Decimal("0.00")
            else:
                paid = instalment
                repayment = instalment - interest
                balance -= repayment

            extra = extra_by_month.get(month)
            if extra is not None:
                # an extra repayment may not exceed what is still owed after the instalment
                # (this also rejects extras in a month where the loan is already paid off)
                if extra > balance:
                    raise ValueError(
                        f"extra repayment in month {month} exceeds the amount still owed")
                paid += extra
                repayment += extra
                balance -= extra

            total_interest += interest
            lines.append(MonthLine(month=month, paid=paid, interest=interest,
                                   repayment=repayment, balance=balance))

        if any(m > month for m in extra_by_month):
            raise ValueError("extra repayment planned after the loan is paid off")

        return Schedule(lines=lines, total_interest=total_interest)
