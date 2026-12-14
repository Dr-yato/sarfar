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

    if instalment <= _interest(principal, annual_rate_pct):
        raise ValueError("instalment does not exceed first month's interest")

    lines: list[MonthLine] = []
    total_interest = Decimal("0.00")
    balance = principal
    month = 0
    while balance > 0:
        month += 1
        interest = _interest(balance, annual_rate_pct)
        extra = extra_by_month.get(month, Decimal(0))
        if balance + interest <= instalment:
            if extra > 0:
                raise ValueError("extra repayment exceeds what is owed")
            paid = balance + interest
            repayment = balance
            new_balance = Decimal("0.00")
        else:
            after = balance - (instalment - interest)
            if extra > after:
                raise ValueError("extra repayment exceeds what is owed")
            paid = instalment + extra
            repayment = paid - interest
            new_balance = after - extra
        total_interest += interest
        lines.append(MonthLine(month, paid, interest, repayment, new_balance))
        balance = new_balance

    for m in extra_by_month:
        if m > month:
            raise ValueError("extra repayment planned after loan is paid off")

    return Schedule(lines, total_interest)
