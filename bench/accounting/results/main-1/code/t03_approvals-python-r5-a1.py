from decimal import Decimal, ROUND_HALF_UP, localcontext


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    amount = Decimal(amount)
    if not amount.is_finite() or amount <= 0:
        raise ValueError("amount must be positive")

    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError("missing rate for currency")
        r = rates[currency]
        rate = r if isinstance(r, Decimal) else Decimal(str(r))
        if not rate.is_finite() or rate <= 0:
            raise ValueError("invalid rate")

    with localcontext() as ctx:
        ctx.prec = 100
        eur = (amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
