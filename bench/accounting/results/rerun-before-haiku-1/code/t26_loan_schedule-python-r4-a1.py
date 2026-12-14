from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


CENT = Decimal("0.01")
ZERO = Decimal("0")
TWELVE_HUNDRED = Decimal("1200")  # percent-per-year to monthly fraction: rate / 100 / 12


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


def _cents(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def loan_schedule(principal: Decimal, annual_rate_pct: Decimal, instalment: Decimal,
                  extras: list[ExtraRepayment]) -> Schedule:
    """`principal` is the loan amount; it and `instalment` are in EUR and positive.
    `annual_rate_pct` is the nominal rate in percent per year (4.5 means 4.5%), 0 or more.
    Raise ValueError for a loan that must be rejected."""
    with localcontext() as ctx:
        ctx.prec = 60

        if principal <= ZERO:
            raise ValueError("loan amount must be positive")
        if instalment <= ZERO:
            raise ValueError("instalment must be positive")
        if annual_rate_pct < ZERO:
            raise ValueError("interest rate must not be negative")

        extra_by_month: dict[int, Decimal] = {}
        for extra in extras:
            if extra.month < 1:
                raise ValueError("extra repayment month must be at least 1")
            if extra.amount <= ZERO:
                raise ValueError("extra repayment amount must be positive")
            if extra.month in extra_by_month:
                raise ValueError("more than one extra repayment in the same month")
            extra_by_month[extra.month] = extra.amount

        first_interest = _cents(principal * annual_rate_pct / TWELVE_HUNDRED)
        if instalment <= first_interest:
            raise ValueError("instalment does not exceed the first month's interest; "
                             "the loan would never be repaid")

        lines: list[MonthLine] = []
        balance = principal
        total_interest = ZERO
        month = 0

        while balance > ZERO:
            month += 1
            interest = _cents(balance * annual_rate_pct / TWELVE_HUNDRED)
            extra = extra_by_month.get(month, ZERO)

            if balance + interest <= instalment:
                # Final payment: what is owed plus this month's interest.
                if extra > ZERO:
                    raise ValueError(
                        f"extra repayment in month {month} is planned after the loan is paid off")
                paid = balance + interest
                repayment = balance
                balance = ZERO
            else:
                repayment = instalment - interest
                owed_after_instalment = balance - repayment
                if extra > owed_after_instalment:
                    raise ValueError(
                        f"extra repayment in month {month} exceeds the amount still owed "
                        f"after that month's instalment")
                balance = owed_after_instalment - extra
                paid = instalment + extra
                repayment = paid - interest

            total_interest += interest
            lines.append(MonthLine(month=month, paid=paid, interest=interest,
                                   repayment=repayment, balance=balance))

        for extra_month in extra_by_month:
            if extra_month > month:
                raise ValueError(
                    f"extra repayment in month {extra_month} is planned after the loan is paid off")

        return Schedule(lines=lines, total_interest=total_interest)
