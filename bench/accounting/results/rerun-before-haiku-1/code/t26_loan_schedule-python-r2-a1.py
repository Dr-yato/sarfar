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
_ZERO = Decimal("0")
_TWELVE_HUNDRED = Decimal("1200")  # percent per year -> fraction per month: pct / 100 / 12


def _interest_for(balance: Decimal, annual_rate_pct: Decimal) -> Decimal:
    """Monthly interest on `balance`, rounded commercially (half up) to the cent."""
    raw = balance * annual_rate_pct / _TWELVE_HUNDRED
    return raw.quantize(_CENT, rounding=ROUND_HALF_UP)


def loan_schedule(principal: Decimal, annual_rate_pct: Decimal, instalment: Decimal,
                  extras: list[ExtraRepayment]) -> Schedule:
    """`principal` is the loan amount; it and `instalment` are in EUR and positive.
    `annual_rate_pct` is the nominal rate in percent per year (4.5 means 4.5%), 0 or more.
    Raise ValueError for a loan that must be rejected."""
    if principal <= _ZERO:
        raise ValueError("loan amount must be positive")
    if instalment <= _ZERO:
        raise ValueError("instalment must be positive")
    if annual_rate_pct < _ZERO:
        raise ValueError("interest rate must not be negative")

    with localcontext() as ctx:
        ctx.prec = 50

        extra_by_month: dict[int, Decimal] = {}
        for e in extras:
            if not isinstance(e.month, int) or e.month < 1:
                raise ValueError("extra repayment month must be a positive integer")
            if e.amount <= _ZERO:
                raise ValueError("extra repayment must be positive")
            if e.month in extra_by_month:
                raise ValueError("at most one extra repayment per month")
            extra_by_month[e.month] = e.amount

        first_interest = _interest_for(principal, annual_rate_pct)
        if instalment <= first_interest:
            raise ValueError("instalment does not cover the first month's interest")

        lines: list[MonthLine] = []
        total_interest = _ZERO
        balance = principal
        month = 0

        # Each month the interest is at most the first month's interest, which is below
        # the instalment, so the balance falls every month and the loop terminates.
        while balance > _ZERO:
            month += 1
            interest = _interest_for(balance, annual_rate_pct)

            if balance + interest <= instalment:
                # last instalment: what is owed plus this month's interest
                regular = balance + interest
            else:
                regular = instalment

            balance -= regular - interest
            paid = regular

            extra = extra_by_month.pop(month, None)
            if extra is not None:
                if extra > balance:
                    raise ValueError(
                        f"extra repayment in month {month} exceeds the amount still owed"
                    )
                balance -= extra
                paid += extra

            total_interest += interest
            lines.append(MonthLine(
                month=month,
                paid=paid,
                interest=interest,
                repayment=paid - interest,
                balance=balance,
            ))

        if extra_by_month:
            raise ValueError("extra repayment planned for a month in which the loan is already paid off")

        return Schedule(lines=lines, total_interest=total_interest)
