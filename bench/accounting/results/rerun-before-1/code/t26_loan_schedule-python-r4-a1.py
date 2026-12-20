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


def _interest(balance: Decimal, rate_pct: Decimal) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        raw = balance * rate_pct / Decimal(1200)
        return raw.quantize(_CENT, rounding=ROUND_HALF_UP)


def loan_schedule(principal: Decimal, annual_rate_pct: Decimal, instalment: Decimal,
                  extras: list[ExtraRepayment]) -> Schedule:
    """`principal` is the loan amount; it and `instalment` are in EUR and positive.
    `annual_rate_pct` is the nominal rate in percent per year (4.5 means 4.5%), 0 or more.
    Raise ValueError for a loan that must be rejected."""
    if principal <= 0 or instalment <= 0 or annual_rate_pct < 0:
        raise ValueError("invalid loan parameters")

    extra_by_month: dict[int, Decimal] = {}
    for e in extras:
        if e.month < 1:
            raise ValueError("invalid extra repayment month")
        if e.amount <= 0:
            raise ValueError("extra repayment must be positive")
        if e.month in extra_by_month:
            raise ValueError("more than one extra repayment in a month")
        extra_by_month[e.month] = e.amount

    balance = principal
    lines: list[MonthLine] = []
    total_interest = Decimal("0.00")
    month = 0
    while balance > 0:
        month += 1
        interest = _interest(balance, annual_rate_pct)
        if month == 1 and instalment <= interest:
            raise ValueError("instalment does not cover the interest")
        if balance + interest <= instalment:
            pay = balance + interest
        else:
            pay = instalment
        owed = balance + interest - pay
        extra = extra_by_month.get(month, Decimal(0))
        if extra > owed:
            raise ValueError("extra repayment exceeds amount still owed")
        paid = pay + extra
        owed -= extra
        lines.append(MonthLine(month=month, paid=paid, interest=interest,
                               repayment=paid - interest, balance=owed))
        total_interest += interest
        balance = owed

    if any(m > month for m in extra_by_month):
        raise ValueError("extra repayment planned after the loan is paid off")

    return Schedule(lines=lines, total_interest=total_interest)
