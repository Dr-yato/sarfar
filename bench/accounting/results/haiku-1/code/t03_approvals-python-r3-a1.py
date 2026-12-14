from decimal import Decimal, ROUND_HALF_UP, localcontext


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    if amount <= 0:
        raise ValueError("amount must be positive")

    if currency == "EUR":
        rate = Decimal(1)
    else:
        if currency not in rates:
            raise ValueError(f"no exchange rate for currency {currency!r}")
        rate = rates[currency]
        if rate <= 0:
            raise ValueError(f"exchange rate for {currency!r} must be positive")

    with localcontext() as ctx:
        ctx.prec = 60
        eur = (amount * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    if eur < Decimal("500.00"):
        return ["manager"]
    if eur <= Decimal("5000.00"):
        return ["manager", "finance"]
    return ["manager", "finance", "cfo"]
