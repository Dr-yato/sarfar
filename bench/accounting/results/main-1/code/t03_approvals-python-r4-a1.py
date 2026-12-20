from decimal import Decimal, ROUND_HALF_UP, localcontext


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if amount is None or not isinstance(amount, Decimal) or not amount.is_finite():
        raise ValueError("invalid amount")
    if amount <= 0:
        raise ValueError("amount must be positive")

    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError("no rate for currency")
        rate = rates[currency]
        if not isinstance(rate, Decimal):
            rate = Decimal(str(rate))
        if not rate.is_finite() or rate <= 0:
            raise ValueError("invalid rate")

    with localcontext() as ctx:
        ctx.prec = 60
        eur = (amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
